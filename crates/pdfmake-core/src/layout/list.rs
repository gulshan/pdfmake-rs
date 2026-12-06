//! `ul` and `ol` nodes and their markers.

use crate::model::{ContentNode, DecorationStyle, ListNode, ListSeparator, ListType, NodeKind};
use crate::PdfMakeError;

use super::engine::LayoutEngine;
use super::page::{PageItem, PositionedEllipse, PositionedRect, PositionedSpan};
use super::style::ResolvedStyle;

/// List marker waiting for the first line of its list item (pdfmake attaches markers
/// to the first line laid out inside the item).
#[derive(Debug, Clone)]
pub(super) struct PendingMarker {
    pub(super) kind: MarkerKind,
    pub(super) style: ResolvedStyle,
    /// Left edge of the list (markers are drawn at `list_left`, bodies at `list_left + gap`).
    pub(super) list_left: f32,
}

#[derive(Debug, Clone)]
pub(super) enum MarkerKind {
    Disc,
    Circle,
    Square,
    Text(String),
}

impl<'a> LayoutEngine<'a> {
    /// Computes the list gap (pdfmake: width of `"9. "`, or the widest ordered marker)
    /// and the marker of each item (`None` for nested lists and `type: none`).
    pub(super) fn list_markers(
        &self,
        list: &'a ListNode,
        style: &ResolvedStyle,
    ) -> Result<(f32, Vec<Option<MarkerKind>>), PdfMakeError> {
        let items = &list.items;
        let mut gap = self.measure_run("9. ", style)?.0;
        let is_list = |n: &ContentNode| matches!(n, ContentNode::Object(o) if matches!(o.kind, NodeKind::List(_)));
        let item_type = |n: &'a ContentNode| match n {
            ContentNode::Object(o) => o.props.item_list_type,
            _ => None,
        };
        let list_type = list.list_type;
        let mut markers = Vec::with_capacity(items.len());

        if list.ordered {
            let reversed = list.reversed.unwrap_or(false);
            let mut counter = list.start.unwrap_or_else(|| {
                if reversed {
                    items.iter().filter(|n| !is_list(n)).count() as i32
                } else {
                    1
                }
            });
            for item in items {
                if is_list(item) {
                    markers.push(None);
                    continue;
                }
                let value = match item {
                    ContentNode::Object(o) => o.props.counter.unwrap_or(counter),
                    _ => counter,
                };
                let kind = item_type(item).or(list_type).unwrap_or(ListType::Decimal);
                let text = ordered_marker_text(value, kind, list.separator.as_ref());
                if let Some(ref t) = text {
                    gap = gap.max(self.measure_run(t, style)?.0);
                }
                markers.push(text.map(MarkerKind::Text));
                counter += if reversed { -1 } else { 1 };
            }
        } else {
            for item in items {
                markers.push(if is_list(item) {
                    None
                } else {
                    match item_type(item).or(list_type).unwrap_or(ListType::Disc) {
                        ListType::None => None,
                        ListType::Circle => Some(MarkerKind::Circle),
                        ListType::Square => Some(MarkerKind::Square),
                        _ => Some(MarkerKind::Disc),
                    }
                });
            }
        }
        Ok((gap, markers))
    }

    pub(super) fn layout_list(
        &mut self,
        list: &'a ListNode,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let (gap, markers) = self.list_markers(list, style)?;
        // pdfmake: the item's `markerColor` read through the style stack, else the list's
        // `color`.
        let mut marker_style = style.clone();
        marker_style.color = style.marker_color.unwrap_or(style.color);

        let saved = (self.area_left, self.area_width, self.col_dx, self.col_dw);
        let list_left = self.area_left;
        self.area_left += gap;
        self.area_width = (self.area_width - gap).max(1.0);

        for (item, marker) in list.items.iter().zip(markers) {
            let depth = self.pending_markers.len();
            if let Some(kind) = marker {
                let mut ms = marker_style.clone();
                if let ContentNode::Object(o) = item {
                    let mut item_style = style.clone();
                    item_style.apply_object(o, self.named_styles);
                    if let Some(c) = item_style.marker_color {
                        ms.color = c;
                    }
                }
                self.pending_markers.push(PendingMarker {
                    kind,
                    style: ms,
                    list_left: list_left + self.col_dx - saved.2,
                });
            }
            self.layout_node(item, style)?;
            self.pending_markers.truncate(depth);
        }

        (self.area_left, self.area_width) = self.shifted_area(saved.0, saved.1, saved.2, saved.3);
        Ok(())
    }

    /// Draws pending list markers next to a text line starting at `line_top`.
    pub(super) fn emit_markers(
        &mut self,
        line_top: f32,
        line_ascender: f32,
    ) -> Result<(), PdfMakeError> {
        if self.pending_markers.is_empty() {
            return Ok(());
        }
        let markers = std::mem::take(&mut self.pending_markers);
        for m in markers {
            let fs = m.style.font_size;
            let (_, line_h, asc) = self.measure_run("9", &m.style)?;
            let color = m.style.color;
            match m.kind {
                MarkerKind::Disc | MarkerKind::Circle => {
                    let r = fs / 6.0;
                    let filled = matches!(m.kind, MarkerKind::Disc);
                    self.push_item(PageItem::Ellipse(PositionedEllipse {
                        cx: m.list_left + r,
                        cy: line_top + asc - fs / 3.0,
                        rx: r,
                        ry: r,
                        fill: filled.then_some(color),
                        stroke: (!filled).then_some(color),
                        line_width: 1.0,
                    }));
                }
                MarkerKind::Square => {
                    let size = fs / 3.0;
                    self.push_item(PageItem::Rect(PositionedRect {
                        x: m.list_left,
                        y: line_top + asc - fs / 3.0 - size / 2.0,
                        width: size,
                        height: size,
                        color,
                        opacity: 1.0,
                        pattern: None,
                    }));
                }
                MarkerKind::Text(text) => {
                    let run = self.shape_for_style(&text, &m.style)?;
                    self.push_item(PageItem::Text(PositionedSpan {
                        x: m.list_left,
                        y_baseline: line_top + line_ascender,
                        width: run.width,
                        height: line_h,
                        ascender: asc,
                        run_height: line_h,
                        run_ascender: asc,
                        text,
                        shaped: run.glyphs,
                        font_name: m.style.font.clone(),
                        font_style: m.style.font_style(),
                        font_size: fs,
                        color,
                        background: None,
                        decoration: None,
                        decoration_style: DecorationStyle::Solid,
                        decoration_color: color,
                        decoration_thickness: None,
                        opacity: 1.0,
                        baseline_shift: 0.0,
                        page_ref: None,
                    }));
                }
            }
        }
        Ok(())
    }
}

/// pdfmake `buildOrderedMarker` text (including the trailing space), or `None` for `none`.
pub(super) fn ordered_marker_text(
    counter: i32,
    kind: ListType,
    separator: Option<&ListSeparator>,
) -> Option<String> {
    let value = match kind {
        ListType::None => return None,
        ListType::UpperAlpha => alpha_label(counter, true),
        ListType::LowerAlpha => alpha_label(counter, false),
        ListType::UpperRoman if (1..=4999).contains(&counter) => roman_label(counter, true),
        ListType::LowerRoman if (1..=4999).contains(&counter) => roman_label(counter, false),
        _ => counter.to_string(),
    };
    Some(match separator {
        None => format!("{value}. "),
        Some(ListSeparator::Suffix(s)) if s.is_empty() => value,
        Some(ListSeparator::Suffix(s)) => format!("{value}{s} "),
        Some(ListSeparator::Wrap(parts)) => {
            let prefix = parts.first().cloned().flatten().unwrap_or_default();
            let suffix = parts.get(1).cloned().flatten().unwrap_or_default();
            format!("{prefix}{value}{suffix} ")
        }
    })
}

pub(super) fn alpha_label(n: i32, upper: bool) -> String {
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

pub(super) fn roman_label(mut n: i32, upper: bool) -> String {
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
