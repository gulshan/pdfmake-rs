//! Inline text: runs, line breaking, alignment and line emission.

use std::rc::Rc;

use crate::model::{Alignment, ContentNode, ContentObject, DecorationStyle, NodeKind};
use crate::PdfMakeError;

use super::engine::LayoutEngine;
use super::font_cache::CachedFont;
use super::page::{NamedDestination, OutlineEntry, PageItem, PageRef, PositionedSpan};
use super::references::PAGE_NUMBER_PLACEHOLDER;
use super::shaping;
use super::style::ResolvedStyle;

/// Slack when comparing a line's summed inline widths with the available width (float
/// rounding against widths measured in one piece, such as an `auto` column).
pub(super) const LINE_WIDTH_EPSILON: f32 = 1e-3;

/// A pdfmake inline: one UAX #14 segment (a word with its trailing spaces) of a text run.
#[derive(Clone)]
pub(super) struct InlineWord {
    pub(super) run: usize,
    /// Byte range in the run's text.
    pub(super) range: std::ops::Range<usize>,
    pub(super) width: f32,
    /// Width of trailing spaces (`trailingCut`).
    pub(super) trailing: f32,
    /// Width of leading spaces (`leadingCut`).
    pub(super) leading: f32,
    /// No break opportunity before the next inline (`noNewLine`).
    pub(super) glue: bool,
}

pub(super) enum InlineItem {
    Word(InlineWord),
    /// A `\n` in the given run.
    Break(usize),
}

pub(super) struct InlineLine {
    /// Index of the line's first item (where a reflow starts).
    pub(super) start: usize,
    /// Indices of [`InlineItem::Word`]s.
    pub(super) words: Vec<usize>,
    /// Ended by `\n` or the end of the text (not justified).
    pub(super) last_in_paragraph: bool,
    /// Run whose line height an empty line takes.
    pub(super) blank_run: usize,
}

impl<'a> LayoutEngine<'a> {
    pub(super) fn layout_text_node(
        &mut self,
        node: &'a ContentNode,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.layout_text(s, style),
            ContentNode::Number(n) => self.layout_text(&n.to_string(), style),
            ContentNode::Array(items) => {
                // Collect inline rich-text spans and lay them out on shared lines
                let mut inline_runs: Vec<(String, ResolvedStyle)> = Vec::new();
                for item in items {
                    self.collect_inline_runs(item, style, &mut inline_runs);
                }
                self.layout_inline_runs(&inline_runs, style, false)
            }
            ContentNode::Object(_) => self.layout_node(node, style),
        }
    }

    pub(super) fn collect_inline_runs(
        &self,
        node: &ContentNode,
        parent_style: &ResolvedStyle,
        out: &mut Vec<(String, ResolvedStyle)>,
    ) {
        match node {
            ContentNode::Text(s) => out.push((s.clone(), parent_style.clone())),
            ContentNode::Number(n) => out.push((n.to_string(), parent_style.clone())),
            ContentNode::Array(items) => {
                for item in items {
                    self.collect_inline_runs(item, parent_style, out);
                }
            }
            ContentNode::Object(obj) => {
                let mut s = parent_style.clone();
                s.apply_object(obj, self.named_styles);
                self.collect_object_runs(obj, &s, out);
            }
        }
    }

    /// The runs of a text object, styled with its resolved `style`.
    pub(super) fn collect_object_runs(
        &self,
        obj: &ContentObject,
        style: &ResolvedStyle,
        out: &mut Vec<(String, ResolvedStyle)>,
    ) {
        match obj.kind {
            NodeKind::Text(ref text) => self.collect_inline_runs(text, style, out),
            NodeKind::PageReference(_) => {
                out.push((PAGE_NUMBER_PLACEHOLDER.to_string(), style.clone()))
            }
            _ => {}
        }
    }

    /// pdfmake inlines of `runs` (UAX #14 segments with their widths and leading/trailing
    /// space cuts, `noNewLine` glue across runs) and `\n` breaks.
    pub(super) fn inline_items(
        &self,
        runs: &[(String, ResolvedStyle)],
        fonts: &[Rc<CachedFont<'a>>],
    ) -> Vec<InlineItem> {
        let width_of =
            |text: &str, run: usize| self.shaped_run(text, &runs[run].1, &fonts[run]).width;
        let mut items: Vec<InlineItem> = Vec::new();
        for (ri, (text, style)) in runs.iter().enumerate() {
            let mut base = 0;
            for (pi, piece) in text.split('\n').enumerate() {
                if pi > 0 {
                    items.push(InlineItem::Break(ri));
                }
                // pdfmake `splitWords`: `noWrap` text is one inline, `break-all` text one
                // inline per character, other text one per UAX #14 segment.
                let ranges: Vec<std::ops::Range<usize>> = if style.no_wrap {
                    std::iter::once(0..piece.len())
                        .filter(|r| !r.is_empty())
                        .collect()
                } else if style.break_all {
                    piece
                        .char_indices()
                        .map(|(i, c)| i..i + c.len_utf8())
                        .collect()
                } else {
                    shaping::segment_ranges(piece).collect()
                };
                for r in ranges {
                    let seg = &piece[r.clone()];
                    let core = seg.trim_end_matches([' ', '\t', '\r']);
                    let rest = seg.trim_start_matches([' ', '\t']);
                    items.push(InlineItem::Word(InlineWord {
                        run: ri,
                        range: base + r.start..base + r.end,
                        width: width_of(seg, ri),
                        trailing: if core.len() < seg.len() && !style.preserve_trailing_spaces {
                            width_of(&seg[core.len()..], ri)
                        } else {
                            0.0
                        },
                        leading: if rest.len() < seg.len() && !style.preserve_leading_spaces {
                            width_of(&seg[..seg.len() - rest.len()], ri)
                        } else {
                            0.0
                        },
                        glue: false,
                    }));
                }
                base += piece.len() + 1;
            }
        }
        // pdfmake `leadingIndent`: the first inline of the text starts further right.
        if let Some((_, first)) = runs.first() {
            if first.leading_indent != 0.0 {
                if let Some(InlineItem::Word(w)) = items.first_mut() {
                    w.leading -= first.leading_indent;
                }
            }
        }
        // pdfmake `noNewLine`: no break opportunity between the last word of a run and the
        // first word of the next one.
        for i in 1..items.len() {
            if let (InlineItem::Word(a), InlineItem::Word(b)) = (&items[i - 1], &items[i]) {
                if a.run != b.run {
                    let before = &runs[a.run].0[a.range.clone()];
                    let after = &runs[b.run].0[b.range.clone()];
                    let glue = !shaping::can_break_between(before, after);
                    if let InlineItem::Word(a) = &mut items[i - 1] {
                        a.glue = glue;
                    }
                }
            }
        }
        items
    }

    /// Lays out styled text runs the way pdfmake's `LineBreaker` does: the text is split into
    /// inlines (UAX #14 segments: a word with its trailing spaces, per run), lines are filled
    /// greedily, trailing spaces of a line's last inline and leading spaces of its first one do
    /// not count (`trailingCut` / `leadingCut`), inlines joined across runs without a break
    /// opportunity stay together (`noNewLine`), and justified lines spread the free width
    /// between inlines. `blank_if_empty`: an empty text still takes one line.
    pub(super) fn layout_inline_runs(
        &mut self,
        runs: &[(String, ResolvedStyle)],
        para_style: &ResolvedStyle,
        blank_if_empty: bool,
    ) -> Result<(), PdfMakeError> {
        if runs.is_empty() {
            return Ok(());
        }
        let sized;
        let runs = match sized_runs(runs) {
            Some(r) => {
                sized = r;
                &sized[..]
            }
            None => runs,
        };
        let fonts = runs
            .iter()
            .map(|(_, s)| self.font_for(s))
            .collect::<Result<Vec<_>, _>>()?;
        let metrics = runs
            .iter()
            .map(|(_, s)| self.measure_run("", s).map(|(_, h, a)| (h, a)))
            .collect::<Result<Vec<_>, _>>()?;

        // 1. Inlines and forced line ends.
        let mut items = self.inline_items(runs, &fonts);

        // pdfmake reflows the rest of the text after moving to a snaking column.
        let mut start = 0;
        'reflow: loop {
            // 2. Line breaking.
            let max_width = self.area_width;
            let mut lines: Vec<InlineLine> = Vec::new();
            let mut cur: Vec<usize> = Vec::new();
            let (mut cur_w, mut leading_cut, mut force_continue) = (0.0f32, 0.0f32, false);
            let mut last_trailing = 0.0f32;
            let mut i = start;
            let mut line_start = start;
            while i < items.len() {
                match &items[i] {
                    InlineItem::Break(run) => {
                        lines.push(InlineLine {
                            start: line_start,
                            words: std::mem::take(&mut cur),
                            last_in_paragraph: true,
                            blank_run: *run,
                        });
                        line_start = i + 1;
                        cur_w = 0.0;
                        force_continue = false;
                    }
                    InlineItem::Word(w) => {
                        let fits = cur.is_empty() || force_continue || {
                            let (mut iw, mut cut) = (w.width, w.trailing);
                            if w.glue {
                                for next in &items[i + 1..] {
                                    let InlineItem::Word(n) = next else { break };
                                    iw += n.width;
                                    cut += n.trailing;
                                    if !n.glue {
                                        break;
                                    }
                                }
                            }
                            cur_w + iw - leading_cut - cut <= max_width + LINE_WIDTH_EPSILON
                        };
                        if !fits {
                            lines.push(InlineLine {
                                start: line_start,
                                words: std::mem::take(&mut cur),
                                last_in_paragraph: false,
                                blank_run: w.run,
                            });
                            line_start = i;
                            cur_w = 0.0;
                            // The inline starts the next line.
                            continue;
                        }
                        // pdfmake hard wrap against the width left on the line (all of it on an
                        // empty line; an inline glued to the previous one may get less).
                        let used = if cur.is_empty() {
                            0.0
                        } else {
                            cur_w - leading_cut - last_trailing
                        };
                        let hard = self.hard_wrap(runs, &fonts, &mut items, i, max_width - used);
                        let InlineItem::Word(w) = &items[i] else {
                            unreachable!("hard_wrap keeps the word")
                        };
                        if cur.is_empty() {
                            leading_cut = w.leading;
                        }
                        cur.push(i);
                        cur_w += w.width;
                        last_trailing = w.trailing;
                        // pdfmake: `isForceContinue = inline.noNewLine && !isHardWrap`.
                        force_continue = w.glue && !hard;
                    }
                }
                i += 1;
            }
            if !cur.is_empty() {
                lines.push(InlineLine {
                    start: line_start,
                    words: cur,
                    last_in_paragraph: true,
                    blank_run: 0,
                });
            } else if lines.is_empty() && blank_if_empty && start == 0 {
                lines.push(InlineLine {
                    start: 0,
                    words: Vec::new(),
                    last_in_paragraph: true,
                    blank_run: 0,
                });
            }

            // 3. Placement.
            let word = |i: usize| match &items[i] {
                InlineItem::Word(w) => w,
                InlineItem::Break(_) => unreachable!("lines only hold words"),
            };
            for line in &lines {
                if line.words.is_empty() {
                    let (h, asc) = metrics[line.blank_run];
                    let area = (self.area_left, self.area_width);
                    self.ensure_space(h)?;
                    if (self.area_left, self.area_width) != area {
                        start = line.start;
                        continue 'reflow;
                    }
                    let top = self.cursor_y;
                    self.emit_markers(top, asc)?;
                    self.cursor_y += h;
                    continue;
                }
                let words: Vec<&InlineWord> = line.words.iter().map(|&i| word(i)).collect();
                let (line_h, asc) = words.iter().fold((0.0f32, 0.0f32), |(h, a), w| {
                    let (wh, wa) = metrics[w.run];
                    (h.max(wh), a.max(wa))
                });
                let lead = words[0].leading;
                let last = words.len() - 1;
                let line_w =
                    words.iter().map(|w| w.width).sum::<f32>() - lead - words[last].trailing;
                // pdfmake `alignLine`: justification widens the gaps between inlines, except after
                // an inline glued to the next one and after a whitespace-only first inline.
                let first_blank = lead > 0.0
                    && runs[words[0].run].0[words[0].range.clone()]
                        .trim()
                        .is_empty();
                let gap_after: Vec<bool> = (0..words.len())
                    .map(|i| i < last && !words[i].glue && !(i == 0 && first_blank))
                    .collect();
                let gaps = gap_after.iter().filter(|g| **g).count();
                let extra = if para_style.alignment == Alignment::Justify
                    && !line.last_in_paragraph
                    && gaps > 0
                {
                    ((self.area_width - line_w) / gaps as f32).max(0.0)
                } else {
                    0.0
                };
                let gap = |i: usize| if gap_after[i] { extra } else { 0.0 };
                let x0 = match para_style.alignment {
                    Alignment::Left | Alignment::Justify => self.area_left,
                    Alignment::Center => {
                        self.area_left + ((self.area_width - line_w) * 0.5).max(0.0)
                    }
                    Alignment::Right => self.area_left + (self.area_width - line_w).max(0.0),
                } - lead;

                let area = (self.area_left, self.area_width);
                self.ensure_space(line_h)?;
                if (self.area_left, self.area_width) != area {
                    start = line.start;
                    continue 'reflow;
                }
                let line_top = self.cursor_y;
                self.emit_markers(line_top, asc)?;
                let y_baseline = self.cursor_y + asc;

                // One span per group of consecutive inlines from the same run.
                let mut x = x0;
                let mut k = 0;
                while k < words.len() {
                    let run = words[k].run;
                    let mut end = k + 1;
                    while end < words.len() && words[end].run == run {
                        end += 1;
                    }
                    let (text, style) = &runs[run];
                    let font = &fonts[run];
                    let (run_height, run_ascender) = metrics[run];
                    let shift = style.baseline_shift();
                    if k == 0 {
                        // pdfmake: the node's first line is its `id` destination (and outline
                        // entry), at the top of the line's first inline.
                        let y = y_baseline + shift - run_ascender;
                        if let Some(name) = self.pending_destination.take() {
                            self.push_item(PageItem::Destination(NamedDestination {
                                name: name.to_string(),
                                x,
                                y,
                            }));
                        }
                        if let Some(src) = self.pending_outline.take() {
                            self.push_item(PageItem::Outline(OutlineEntry {
                                id: src.props.id.clone().filter(|id| !id.is_empty()),
                                parent_id: src.props.outline_parent_id.clone(),
                                title: src
                                    .props
                                    .outline_text
                                    .clone()
                                    .unwrap_or_else(|| object_text(src).unwrap_or_default()),
                                expanded: src.props.outline_expanded == Some(true),
                                x,
                                y,
                            }));
                        }
                    }
                    let span_end = end - 1 == last && !style.preserve_trailing_spaces;
                    let mut span_text = &text[words[k].range.start..words[end - 1].range.end];
                    if span_end {
                        span_text = span_text.trim_end_matches([' ', '\t', '\r']);
                    }
                    let (glyphs, width) = if shaping::has_rtl(span_text) {
                        let run = self.shape_for_style(span_text, style)?;
                        (run.glyphs, run.width)
                    } else {
                        let mut glyphs = Vec::new();
                        let mut width = 0.0f32;
                        for (j, w) in words[k..end].iter().enumerate() {
                            let mut seg = &text[w.range.clone()];
                            if span_end && k + j == last {
                                seg = seg.trim_end_matches([' ', '\t', '\r']);
                            }
                            let shaped = self.shaped_run(seg, style, font);
                            let start = glyphs.len();
                            glyphs.extend_from_slice(&shaped.glyphs);
                            width += shaped.width;
                            let extra = gap(k + j);
                            if extra > 0.0 {
                                // Justification: widen the gap after this inline.
                                if let Some(g) = glyphs[start..].last_mut() {
                                    g.x_advance += extra;
                                }
                                width += extra;
                            }
                        }
                        (glyphs, width)
                    };
                    self.push_item(PageItem::Text(PositionedSpan {
                        x,
                        y_baseline,
                        width,
                        height: line_h,
                        ascender: asc,
                        run_height,
                        run_ascender,
                        text: span_text.to_string(),
                        shaped: glyphs,
                        font_name: style.font.clone(),
                        font_style: style.font_style(),
                        font_size: style.font_size,
                        color: style.color,
                        background: style.background.clone(),
                        decoration: style.decoration,
                        decoration_style: style.decoration_style.unwrap_or(DecorationStyle::Solid),
                        decoration_color: style.decoration_color.unwrap_or(style.color),
                        decoration_thickness: style.decoration_thickness,
                        opacity: style.opacity,
                        baseline_shift: shift,
                        page_ref: style.page_ref.as_ref().map(|target| {
                            Box::new(PageRef {
                                target: target.clone(),
                                style: style.clone(),
                            })
                        }),
                    }));
                    let advance = (k..end).map(|i| words[i].width + gap(i)).sum::<f32>();
                    if let Some(ref targets) = style.links {
                        // pdfkit: from the top of the inline, as tall as the font's line height
                        // without the `lineHeight` factor, and as wide as the inline text including
                        // a trailing space (also at the end of a line).
                        let font_height = run_height / style.line_height.max(f32::EPSILON);
                        self.push_link(
                            [x, y_baseline + shift - run_ascender, advance, font_height],
                            targets.clone(),
                        );
                    }
                    x += advance;
                    k = end;
                }
                self.cursor_y += line_h;
            }
            break;
        }
        Ok(())
    }

    /// pdfmake 0.3 hard wrap: an inline wider than the (empty) line is split after the most
    /// characters that fit, unless it is `noWrap`. Both parts keep the inline's space cuts and
    /// the second keeps its `noNewLine` glue, as pdfmake's `cloneInline` does.
    pub(super) fn hard_wrap(
        &self,
        runs: &[(String, ResolvedStyle)],
        fonts: &[Rc<CachedFont<'a>>],
        items: &mut Vec<InlineItem>,
        i: usize,
        max_width: f32,
    ) -> bool {
        let InlineItem::Word(w) = &items[i] else {
            return false;
        };
        let (text, style) = &runs[w.run];
        if style.no_wrap || w.width <= max_width + LINE_WIDTH_EPSILON {
            return false;
        }
        let seg = &text[w.range.clone()];
        let starts: Vec<usize> = seg.char_indices().map(|(b, _)| b).collect();
        if starts.len() < 2 {
            return false;
        }
        let end_of = |n: usize| starts.get(n).copied().unwrap_or(seg.len());
        let width_of = |t: &str| self.shaped_run(t, style, &fonts[w.run]).width;
        let (mut lo, mut hi, mut fit) = (1, starts.len(), 1);
        while lo <= hi {
            let mid = (lo + hi) / 2;
            if width_of(&seg[..end_of(mid)]) <= max_width + LINE_WIDTH_EPSILON {
                fit = mid;
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
        if fit >= starts.len() {
            return false;
        }
        let split = w.range.start + end_of(fit);
        let mut first = w.clone();
        let mut second = w.clone();
        first.range = w.range.start..split;
        first.width = width_of(&text[first.range.clone()]);
        first.glue = false;
        second.range = split..w.range.end;
        second.width = width_of(&text[second.range.clone()]);
        items[i] = InlineItem::Word(first);
        items.insert(i + 1, InlineItem::Word(second));
        true
    }

    pub(super) fn layout_text(
        &mut self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        self.layout_inline_runs(&[(text.to_string(), style.clone())], style, true)
    }
}

/// `runs` with `sup` / `sub` font sizes applied (`None`: no run needs it).
pub(super) fn sized_runs(runs: &[(String, ResolvedStyle)]) -> Option<Vec<(String, ResolvedStyle)>> {
    runs.iter().any(|(_, s)| s.sup || s.sub).then(|| {
        runs.iter()
            .map(|(t, s)| (t.clone(), s.for_run().into_owned()))
            .collect()
    })
}

pub(super) fn flatten_text(node: &ContentNode) -> Option<String> {
    match node {
        ContentNode::Text(s) => Some(s.clone()),
        ContentNode::Number(n) => Some(n.to_string()),
        ContentNode::Array(items) => {
            let parts: Vec<String> = items.iter().filter_map(flatten_text).collect();
            (!parts.is_empty()).then(|| parts.concat())
        }
        ContentNode::Object(obj) => object_text(obj),
    }
}

/// The plain text of a text object.
pub(super) fn object_text(obj: &ContentObject) -> Option<String> {
    match obj.kind {
        NodeKind::Text(ref text) => flatten_text(text),
        NodeKind::PageReference(_) => Some(PAGE_NUMBER_PLACEHOLDER.to_string()),
        _ => None,
    }
}
