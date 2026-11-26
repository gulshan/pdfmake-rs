pub mod shaping;

use std::collections::HashMap;

use crate::fonts::{FontMetrics, FontRegistry, FontStyle};
use crate::layout::shaping::{shape_text, wrap_text_uax14, ShapedGlyph};
use crate::model::{
    Alignment, Color, ContentInput, ContentNode, ContentObject, Dimension, DocumentDefinition,
    PageBreak, PageMargins, PageOrientation, PageSize, Style, StyleRef, UnbreakableOverflowPolicy,
};
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// Resolved style properties for a text run or block.
#[derive(Debug, Clone)]
pub struct ResolvedStyle {
    pub font: String,
    pub font_size: f32,
    pub bold: bool,
    pub italics: bool,
    pub color: Color,
    pub background: Option<Color>,
    pub alignment: Alignment,
    pub line_height: f32,
    pub character_spacing: f32,
    pub decoration: Option<String>,
    pub margin: PageMargins,
}

impl ResolvedStyle {
    pub fn font_style(&self) -> FontStyle {
        FontStyle::from_flags(self.bold, self.italics)
    }

    fn apply_style(&mut self, style: &Style) {
        if let Some(ref font) = style.font {
            self.font = font.clone();
        }
        if let Some(size) = style.font_size {
            self.font_size = size;
        }
        if let Some(bold) = style.bold {
            self.bold = bold;
        }
        if let Some(italics) = style.italics {
            self.italics = italics;
        }
        if let Some(ref color_str) = style.color {
            if let Some(c) = Color::parse(color_str) {
                self.color = c;
            }
        }
        if let Some(ref bg_str) = style.background {
            self.background = Color::parse(bg_str);
        }
        if let Some(alignment) = style.alignment {
            self.alignment = alignment;
        }
        if let Some(lh) = style.line_height {
            self.line_height = lh;
        }
        if let Some(cs) = style.character_spacing {
            self.character_spacing = cs;
        }
        if let Some(ref dec) = style.decoration {
            self.decoration = Some(dec.clone());
        }
        if let Some(ref m) = style.margin {
            self.margin = m.resolve();
        }
    }

    fn apply_object(&mut self, obj: &ContentObject, named_styles: Option<&HashMap<String, Style>>) {
        if let (Some(style_ref), Some(styles)) = (&obj.style, named_styles) {
            match style_ref {
                StyleRef::Single(name) => {
                    if let Some(s) = styles.get(name) {
                        self.apply_style(s);
                    }
                }
                StyleRef::Multiple(names) => {
                    for name in names {
                        if let Some(s) = styles.get(name) {
                            self.apply_style(s);
                        }
                    }
                }
            }
        }
        if let Some(ref font) = obj.font {
            self.font = font.clone();
        }
        if let Some(size) = obj.font_size {
            self.font_size = size;
        }
        if let Some(bold) = obj.bold {
            self.bold = bold;
        }
        if let Some(italics) = obj.italics {
            self.italics = italics;
        }
        if let Some(ref color_str) = obj.color {
            if let Some(c) = Color::parse(color_str) {
                self.color = c;
            }
        }
        if let Some(ref bg_str) = obj.background {
            self.background = Color::parse(bg_str);
        }
        if let Some(alignment) = obj.alignment {
            self.alignment = alignment;
        }
        if let Some(lh) = obj.line_height {
            self.line_height = lh;
        }
        if let Some(cs) = obj.character_spacing {
            self.character_spacing = cs;
        }
        if let Some(ref dec) = obj.decoration {
            self.decoration = Some(dec.clone());
        }
        if let Some(ref m) = obj.margin {
            self.margin = m.resolve();
        }
    }
}

/// A positioned, shaped text span on a page (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedSpan {
    pub x: f32,
    pub y_baseline: f32,
    pub width: f32,
    pub height: f32,
    pub ascender: f32,
    pub text: String,
    pub shaped: Vec<ShapedGlyph>,
    pub font_name: String,
    pub font_style: FontStyle,
    pub font_size: f32,
    pub color: Color,
    pub background: Option<Color>,
    pub decoration: Option<String>,
}

/// A laid-out page ready for PDF rendering.
#[derive(Debug, Clone)]
pub struct LaidOutPage {
    pub size: PageSize,
    pub spans: Vec<PositionedSpan>,
}

/// Complete laid-out document.
#[derive(Debug, Clone)]
pub struct LayoutResult {
    pub pages: Vec<LaidOutPage>,
}

/// Performs layout of a `DocumentDefinition` (including `sections`, `columns`, `ul`/`ol`,
/// `unbreakable`, and `rustybuzz`/`unicode-linebreak`/`unicode-bidi` text shaping).
pub fn layout_document(
    doc: &DocumentDefinition,
    fonts: &FontRegistry,
    vfs: &VirtualFileSystem,
) -> Result<LayoutResult, PdfMakeError> {
    let default_orientation = doc.page_orientation.unwrap_or(PageOrientation::Portrait);
    let default_page_size = doc
        .page_size
        .as_ref()
        .map(|s| s.resolve(default_orientation))
        .unwrap_or_else(|| PageSize::a4().oriented(default_orientation));
    let default_margins = doc
        .page_margins
        .as_ref()
        .map(|m| m.resolve())
        .unwrap_or_default();

    let default_font = fonts.default_family_name().unwrap_or("Roboto").to_string();
    let mut base_style = ResolvedStyle {
        font: default_font,
        font_size: 12.0,
        bold: false,
        italics: false,
        color: Color::BLACK,
        background: None,
        alignment: Alignment::Left,
        line_height: 1.0,
        character_spacing: 0.0,
        decoration: None,
        margin: PageMargins {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        },
    };
    if let Some(ref ds) = doc.default_style {
        base_style.apply_style(ds);
    }

    let overflow_policy = doc.unbreakable_overflow.unwrap_or_default();

    let mut engine = LayoutEngine {
        page_size: default_page_size,
        margins: default_margins,
        area_left: default_margins.left,
        area_width: (default_page_size.width - default_margins.left - default_margins.right)
            .max(1.0),
        pages: Vec::new(),
        current_page: 0,
        cursor_y: default_margins.top,
        fonts,
        vfs,
        named_styles: doc.styles.as_ref(),
        overflow_policy,
    };

    if let Some(ref sections) = doc.sections {
        if !sections.is_empty() {
            for (idx, section) in sections.iter().enumerate() {
                let sec_orient = section
                    .page_orientation
                    .or(doc.page_orientation)
                    .unwrap_or(PageOrientation::Portrait);
                let sec_size = section
                    .page_size
                    .as_ref()
                    .or(doc.page_size.as_ref())
                    .map(|s| s.resolve(sec_orient))
                    .unwrap_or_else(|| PageSize::a4().oriented(sec_orient));
                let sec_margins = section
                    .page_margins
                    .as_ref()
                    .or(doc.page_margins.as_ref())
                    .map(|m| m.resolve())
                    .unwrap_or_default();

                engine.page_size = sec_size;
                engine.margins = sec_margins;
                engine.area_left = sec_margins.left;
                engine.area_width =
                    (sec_size.width - sec_margins.left - sec_margins.right).max(1.0);

                if idx == 0 {
                    engine.pages.push(LaidOutPage {
                        size: sec_size,
                        spans: Vec::new(),
                    });
                    engine.current_page = 0;
                    engine.cursor_y = sec_margins.top;
                } else {
                    engine.new_page();
                }

                engine.layout_content_input(&section.content, &base_style)?;
            }
            return Ok(LayoutResult {
                pages: engine.pages,
            });
        }
    }

    engine.pages.push(LaidOutPage {
        size: default_page_size,
        spans: Vec::new(),
    });
    engine.layout_content_input(&doc.content, &base_style)?;

    Ok(LayoutResult {
        pages: engine.pages,
    })
}

struct LayoutEngine<'a> {
    page_size: PageSize,
    margins: PageMargins,
    area_left: f32,
    area_width: f32,
    pages: Vec<LaidOutPage>,
    current_page: usize,
    cursor_y: f32,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    named_styles: Option<&'a HashMap<String, Style>>,
    overflow_policy: UnbreakableOverflowPolicy,
}

impl<'a> LayoutEngine<'a> {
    fn layout_content_input(
        &mut self,
        input: &ContentInput,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        for node in input.as_slice() {
            self.layout_node(node, style)?;
        }
        Ok(())
    }

    fn new_page(&mut self) {
        if self.current_page + 1 < self.pages.len() {
            self.current_page += 1;
        } else {
            self.pages.push(LaidOutPage {
                size: self.page_size,
                spans: Vec::new(),
            });
            self.current_page = self.pages.len() - 1;
        }
        self.cursor_y = self.margins.top;
    }

    fn max_y(&self) -> f32 {
        self.page_size.height - self.margins.bottom
    }

    fn layout_node(
        &mut self,
        node: &ContentNode,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.layout_text(s, parent_style),
            ContentNode::Number(n) => self.layout_text(&n.to_string(), parent_style),
            ContentNode::Array(items) => {
                for item in items {
                    self.layout_node(item, parent_style)?;
                }
                Ok(())
            }
            ContentNode::Object(obj) => {
                if obj.unbreakable == Some(true) {
                    return self.layout_unbreakable(obj, parent_style);
                }
                self.layout_object_inner(obj, parent_style)
            }
        }
    }

    fn layout_unbreakable(
        &mut self,
        obj: &ContentObject,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let snap_pages_len = self.pages.len();
        let snap_current_page = self.current_page;
        let snap_spans_len = self.pages[snap_current_page].spans.len();
        let snap_cursor_y = self.cursor_y;

        self.layout_object_inner(obj, parent_style)?;

        // Check if laying out the block caused a page break
        if self.current_page > snap_current_page {
            // Rollback
            self.pages.truncate(snap_pages_len);
            self.current_page = snap_current_page;
            self.pages[snap_current_page].spans.truncate(snap_spans_len);
            self.cursor_y = snap_cursor_y;

            // Start on a fresh page and try again
            self.new_page();
            let fresh_page = self.current_page;
            self.layout_object_inner(obj, parent_style)?;

            if self.current_page > fresh_page
                && self.overflow_policy == UnbreakableOverflowPolicy::Error
            {
                return Err(PdfMakeError::InvalidDocument(
                    "unbreakable block exceeds single page height".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn layout_object_inner(
        &mut self,
        obj: &ContentObject,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if obj.page_break == Some(PageBreak::Before) {
            self.new_page();
        }

        let mut style = parent_style.clone();
        style.margin = PageMargins {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        };
        style.apply_object(obj, self.named_styles);

        self.cursor_y += style.margin.top;

        let saved_left = self.area_left;
        let saved_width = self.area_width;
        self.area_left += style.margin.left;
        self.area_width = (self.area_width - style.margin.left - style.margin.right).max(1.0);

        if let Some(ref text_node) = obj.text {
            self.layout_text_node(text_node, &style)?;
        } else if let Some(ref stack) = obj.stack {
            for child in stack {
                self.layout_node(child, &style)?;
            }
        } else if let Some(ref cols) = obj.columns {
            self.layout_columns(cols, obj.column_gap.unwrap_or(0.0), &style)?;
        } else if let Some(ref items) = obj.ul {
            self.layout_unordered_list(items, obj.list_type.as_deref(), obj.marker_color.as_deref(), &style)?;
        } else if let Some(ref items) = obj.ol {
            self.layout_ordered_list(
                items,
                obj.list_type.as_deref(),
                obj.start.unwrap_or(1),
                obj.reversed.unwrap_or(false),
                obj.marker_color.as_deref(),
                &style,
            )?;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        self.cursor_y += style.margin.bottom;

        if obj.page_break == Some(PageBreak::After) {
            self.new_page();
        }
        Ok(())
    }

    fn layout_columns(
        &mut self,
        cols: &[ContentNode],
        gap: f32,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if cols.is_empty() {
            return Ok(());
        }

        let total_gaps = gap * (cols.len().saturating_sub(1) as f32);
        let avail = (self.area_width - total_gaps).max(1.0);
        let widths = self.resolve_column_widths(cols, avail, style)?;

        let start_page = self.current_page;
        let start_y = self.cursor_y;
        let saved_left = self.area_left;
        let saved_width = self.area_width;

        let mut max_page = start_page;
        let mut max_y = start_y;
        let mut col_x = saved_left;

        for (col_node, col_w) in cols.iter().zip(widths.iter().copied()) {
            self.current_page = start_page;
            self.cursor_y = start_y;
            self.area_left = col_x;
            self.area_width = col_w.max(1.0);

            self.layout_node(col_node, style)?;

            if self.current_page > max_page
                || (self.current_page == max_page && self.cursor_y > max_y)
            {
                max_page = self.current_page;
                max_y = self.cursor_y;
            }
            col_x += col_w + gap;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        self.current_page = max_page;
        self.cursor_y = max_y;
        Ok(())
    }

    fn resolve_column_widths(
        &self,
        cols: &[ContentNode],
        avail: f32,
        style: &ResolvedStyle,
    ) -> Result<Vec<f32>, PdfMakeError> {
        let mut resolved = vec![None; cols.len()];
        let mut star_count = 0usize;
        let mut used = 0.0f32;

        for (i, col) in cols.iter().enumerate() {
            let width_spec = match col {
                ContentNode::Object(obj) => obj.width.as_ref(),
                _ => None,
            };
            match width_spec {
                Some(Dimension::Fixed(w)) => {
                    resolved[i] = Some(*w);
                    used += *w;
                }
                Some(Dimension::Keyword(k)) if k == "auto" => {
                    let intrinsic = self.estimate_intrinsic_width(col, style)?;
                    resolved[i] = Some(intrinsic);
                    used += intrinsic;
                }
                Some(Dimension::Keyword(k)) if k.ends_with('%') => {
                    let pct = k.trim_end_matches('%').parse::<f32>().unwrap_or(0.0);
                    let w = avail * (pct / 100.0);
                    resolved[i] = Some(w);
                    used += w;
                }
                _ => {
                    star_count += 1;
                }
            }
        }

        let star_w = if star_count > 0 {
            ((avail - used).max(0.0)) / (star_count as f32)
        } else {
            0.0
        };

        Ok(resolved
            .into_iter()
            .map(|w| w.unwrap_or(star_w))
            .collect())
    }

    fn estimate_intrinsic_width(
        &self,
        node: &ContentNode,
        style: &ResolvedStyle,
    ) -> Result<f32, PdfMakeError> {
        match node {
            ContentNode::Text(s) => Ok(self.measure_run(s, style)?.0),
            ContentNode::Number(n) => Ok(self.measure_run(&n.to_string(), style)?.0),
            ContentNode::Object(obj) => {
                let mut s = style.clone();
                s.apply_object(obj, self.named_styles);
                if let Some(ref t) = obj.text {
                    self.estimate_intrinsic_width(t, &s)
                } else {
                    Ok(0.0)
                }
            }
            ContentNode::Array(items) => {
                let mut max_w = 0.0f32;
                for item in items {
                    max_w = max_w.max(self.estimate_intrinsic_width(item, style)?);
                }
                Ok(max_w)
            }
        }
    }

    fn layout_unordered_list(
        &mut self,
        items: &[ContentNode],
        list_type: Option<&str>,
        marker_color: Option<&str>,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let bullet = match list_type.unwrap_or("disc") {
            "none" => "",
            "circle" => "o",
            "square" => "-",
            _ => "*",
        };
        let mut marker_style = style.clone();
        if let Some(mc) = marker_color.and_then(Color::parse) {
            marker_style.color = mc;
        }
        self.layout_list_items(items, |_| bullet.to_string(), &marker_style, style)
    }

    fn layout_ordered_list(
        &mut self,
        items: &[ContentNode],
        list_type: Option<&str>,
        start: i32,
        reversed: bool,
        marker_color: Option<&str>,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let mut marker_style = style.clone();
        if let Some(mc) = marker_color.and_then(Color::parse) {
            marker_style.color = mc;
        }
        let kind = list_type.unwrap_or("decimal");
        let len = items.len() as i32;
        self.layout_list_items(
            items,
            |idx| {
                let n = if reversed {
                    start + len - 1 - (idx as i32)
                } else {
                    start + (idx as i32)
                };
                match kind {
                    "none" => String::new(),
                    "lower-alpha" => format!("{}.", alpha_label(n, false)),
                    "upper-alpha" => format!("{}.", alpha_label(n, true)),
                    "lower-roman" => format!("{}.", roman_label(n, false)),
                    "upper-roman" => format!("{}.", roman_label(n, true)),
                    _ => format!("{n}."),
                }
            },
            &marker_style,
            style,
        )
    }

    fn layout_list_items<F>(
        &mut self,
        items: &[ContentNode],
        marker_fn: F,
        marker_style: &ResolvedStyle,
        body_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError>
    where
        F: Fn(usize) -> String,
    {
        let indent = 18.0f32;
        let saved_left = self.area_left;
        let saved_width = self.area_width;

        for (idx, item) in items.iter().enumerate() {
            let marker = marker_fn(idx);
            if !marker.is_empty() {
                let (_, line_h, ascender) = self.measure_run(&marker, marker_style)?;
                if self.cursor_y + line_h > self.max_y() {
                    self.new_page();
                }
                let run = self.shape_for_style(&marker, marker_style)?;
                self.pages[self.current_page].spans.push(PositionedSpan {
                    x: saved_left,
                    y_baseline: self.cursor_y + ascender,
                    width: run.width,
                    height: line_h,
                    ascender,
                    text: marker,
                    shaped: run.glyphs,
                    font_name: marker_style.font.clone(),
                    font_style: marker_style.font_style(),
                    font_size: marker_style.font_size,
                    color: marker_style.color,
                    background: None,
                    decoration: None,
                });
            }

            self.area_left = saved_left + indent;
            self.area_width = (saved_width - indent).max(1.0);
            self.layout_node(item, body_style)?;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        Ok(())
    }

    fn layout_text_node(
        &mut self,
        node: &ContentNode,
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
                self.layout_inline_runs(&inline_runs, style)
            }
            ContentNode::Object(_) => self.layout_node(node, style),
        }
    }

    fn collect_inline_runs(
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
                if let Some(ref text_node) = obj.text {
                    self.collect_inline_runs(text_node, &s, out);
                }
            }
        }
    }

    fn layout_inline_runs(
        &mut self,
        runs: &[(String, ResolvedStyle)],
        para_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if runs.is_empty() {
            return Ok(());
        }
        // Simple inline flow: place spans sequentially on the current line, wrapping when exceeding area_width
        let mut line_spans: Vec<(String, ResolvedStyle, f32, f32, f32)> = Vec::new();
        let mut line_w = 0.0f32;

        for (text, style) in runs {
            for (p_idx, para) in text.split('\n').enumerate() {
                if p_idx > 0 {
                    self.flush_inline_line(&line_spans, line_w, para_style)?;
                    line_spans.clear();
                    line_w = 0.0;
                }
                if para.is_empty() {
                    continue;
                }
                let avail = (self.area_width - line_w).max(1.0);
                let (full_w, line_h, asc) = self.measure_run(para, style)?;
                if line_w + full_w <= self.area_width {
                    line_spans.push((para.to_string(), style.clone(), full_w, line_h, asc));
                    line_w += full_w;
                } else {
                    let wrapped = wrap_text_uax14(para, avail, |s| Ok(self.measure_run(s, style)?.0))?;
                    for (w_idx, w_line) in wrapped.into_iter().enumerate() {
                        if w_idx > 0 {
                            self.flush_inline_line(&line_spans, line_w, para_style)?;
                            line_spans.clear();
                            line_w = 0.0;
                        }
                        if !w_line.is_empty() {
                            let (seg_w, seg_h, seg_asc) = self.measure_run(&w_line, style)?;
                            line_spans.push((w_line, style.clone(), seg_w, seg_h, seg_asc));
                            line_w += seg_w;
                        }
                    }
                }
            }
        }

        if !line_spans.is_empty() {
            self.flush_inline_line(&line_spans, line_w, para_style)?;
        }
        Ok(())
    }

    fn flush_inline_line(
        &mut self,
        spans: &[(String, ResolvedStyle, f32, f32, f32)],
        total_w: f32,
        para_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if spans.is_empty() {
            return Ok(());
        }
        let max_h = spans.iter().map(|s| s.3).fold(0.0f32, f32::max);
        let max_asc = spans.iter().map(|s| s.4).fold(0.0f32, f32::max);

        if self.cursor_y + max_h > self.max_y() {
            self.new_page();
        }

        let mut x = match para_style.alignment {
            Alignment::Left | Alignment::Justify => self.area_left,
            Alignment::Center => self.area_left + ((self.area_width - total_w) * 0.5).max(0.0),
            Alignment::Right => self.area_left + (self.area_width - total_w).max(0.0),
        };
        let y_baseline = self.cursor_y + max_asc;

        for (text, style, w, h, asc) in spans {
            let shaped = self.shape_for_style(text, style)?;
            self.pages[self.current_page].spans.push(PositionedSpan {
                x,
                y_baseline,
                width: *w,
                height: *h,
                ascender: *asc,
                text: text.clone(),
                shaped: shaped.glyphs,
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color: style.color,
                background: style.background,
                decoration: style.decoration.clone(),
            });
            x += *w;
        }
        self.cursor_y += max_h;
        Ok(())
    }

    fn shape_for_style(
        &self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<shaping::ShapedRun, PdfMakeError> {
        let font_style = style.font_style();
        if let Ok((_, bytes)) = self.fonts.resolve_font(&style.font, font_style, self.vfs) {
            shape_text(text, Some(bytes), style.font_size, style.character_spacing)
        } else if self.fonts.get(&style.font).is_none() && self.fonts.default_family_name().is_none()
        {
            shape_text(text, None, style.font_size, style.character_spacing)
        } else {
            self.fonts.resolve_font(&style.font, font_style, self.vfs)?;
            unreachable!()
        }
    }

    fn measure_run(
        &self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<(f32, f32, f32), PdfMakeError> {
        let font_style = style.font_style();
        if let Ok((_, bytes)) = self.fonts.resolve_font(&style.font, font_style, self.vfs) {
            let metrics = FontMetrics::parse(bytes)?;
            let shaped = shape_text(text, Some(bytes), style.font_size, style.character_spacing)?;
            let line_h = metrics.line_height_pt(style.font_size, style.line_height);
            let ascender = metrics.ascender_pt(style.font_size);
            Ok((shaped.width, line_h, ascender))
        } else if self.fonts.get(&style.font).is_none() && self.fonts.default_family_name().is_none()
        {
            let shaped = shape_text(text, None, style.font_size, style.character_spacing)?;
            let line_h = style.font_size * 1.15 * style.line_height;
            let ascender = style.font_size * 0.8;
            Ok((shaped.width, line_h, ascender))
        } else {
            self.fonts.resolve_font(&style.font, font_style, self.vfs)?;
            unreachable!()
        }
    }

    fn layout_text(&mut self, text: &str, style: &ResolvedStyle) -> Result<(), PdfMakeError> {
        let avail_width = self.area_width.max(1.0);
        let (_, line_h, ascender) = self.measure_run("M", style)?;
        let wrapped = wrap_text_uax14(text, avail_width, |s| Ok(self.measure_run(s, style)?.0))?;

        for line_text in wrapped {
            if self.cursor_y + line_h > self.max_y() {
                self.new_page();
            }
            if line_text.is_empty() {
                self.cursor_y += line_h;
                continue;
            }
            let run = self.shape_for_style(&line_text, style)?;
            let x = match style.alignment {
                Alignment::Left | Alignment::Justify => self.area_left,
                Alignment::Center => self.area_left + ((avail_width - run.width) * 0.5).max(0.0),
                Alignment::Right => self.area_left + (avail_width - run.width).max(0.0),
            };
            let y_baseline = self.cursor_y + ascender;

            self.pages[self.current_page].spans.push(PositionedSpan {
                x,
                y_baseline,
                width: run.width,
                height: line_h,
                ascender,
                text: line_text,
                shaped: run.glyphs,
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color: style.color,
                background: style.background,
                decoration: style.decoration.clone(),
            });
            self.cursor_y += line_h;
        }
        Ok(())
    }
}

fn alpha_label(n: i32, upper: bool) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let mut val = n - 1;
    let mut chars = Vec::new();
    loop {
        let rem = (val % 26) as u8;
        let base = if upper { b'A' } else { b'a' };
        chars.push((base + rem) as char);
        val = val / 26 - 1;
        if val < 0 {
            break;
        }
    }
    chars.into_iter().rev().collect()
}

fn roman_label(mut n: i32, upper: bool) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (v, sym) in table {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    if upper {
        out
    } else {
        out.to_ascii_lowercase()
    }
}
