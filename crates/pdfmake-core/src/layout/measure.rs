//! Minimum and maximum widths of nodes (pdfmake `DocMeasure`), for auto-sized columns and cells.

use crate::model::{ContentNode, Dimension};
use crate::PdfMakeError;

use super::engine::LayoutEngine;
use super::media::{fixed_dimension, image_box, qr_code};
use super::style::{ResolvedStyle, ZERO_MARGINS};
use super::text::{sized_runs, InlineItem};
use super::{canvas, table};

impl<'a> LayoutEngine<'a> {
    /// Returns the (minimum, maximum) intrinsic width of a node, including horizontal margins.
    pub(super) fn measure_min_max(
        &self,
        node: &'a ContentNode,
        style: &ResolvedStyle,
    ) -> Result<(f32, f32), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.text_min_max(&[(s.clone(), style.clone())], style),
            ContentNode::Number(n) => self.text_min_max(&[(n.to_string(), style.clone())], style),
            ContentNode::Array(items) => {
                let mut out = (0.0f32, 0.0f32);
                for item in items {
                    let (mn, mx) = self.measure_min_max(item, style)?;
                    out = (out.0.max(mn), out.1.max(mx));
                }
                Ok(out)
            }
            ContentNode::Object(obj) => {
                let mut s = style.clone();
                s.margin = ZERO_MARGINS;
                s.apply_object(obj, self.named_styles);
                let horiz = s.margin.left + s.margin.right;
                if let Some(Dimension::Fixed(w)) = obj.width {
                    return Ok((w + horiz, w + horiz));
                }
                let (mn, mx) = if let Some(ref t) = obj.text {
                    let mut runs = Vec::new();
                    self.collect_inline_runs(t, &s, &mut runs);
                    self.text_min_max(&runs, &s)?
                } else if let Some(ref stack) = obj.stack {
                    let mut out = (0.0f32, 0.0f32);
                    for child in stack {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0.max(a), out.1.max(b));
                    }
                    out
                } else if let Some(ref cols) = obj.columns {
                    // pdfmake ColumnCalculator.measureMinMax
                    let gap = s.column_gap * cols.len().saturating_sub(1) as f32;
                    let (specs, mins, maxs) = self.column_measures(cols, &s)?;
                    let mut out = (gap, gap);
                    let mut star = (0.0f32, 0.0f32, 0usize);
                    for (i, spec) in specs.iter().enumerate() {
                        match spec {
                            table::ColSpec::Fill => {
                                star = (star.0.max(mins[i]), star.1.max(maxs[i]), star.2 + 1)
                            }
                            table::ColSpec::Fixed(w) => out = (out.0 + w, out.1 + w),
                            _ => out = (out.0 + mins[i], out.1 + maxs[i]),
                        }
                    }
                    (
                        out.0 + star.0 * star.2 as f32,
                        out.1 + star.1 * star.2 as f32,
                    )
                } else if let Some(items) = obj.ul.as_ref().or(obj.ol.as_ref()) {
                    let mut out = (0.0f32, 0.0f32);
                    for child in items {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0.max(a), out.1.max(b));
                    }
                    let gap = self.list_markers(obj, items, obj.ol.is_some(), &s)?.0;
                    (out.0 + gap, out.1 + gap)
                } else if let Some(ref table) = obj.table {
                    self.measure_table(table, obj.layout.as_ref(), &s)?
                } else if obj.image.is_some() || obj.svg.is_some() {
                    let (_, data) = self.load_image(obj)?;
                    let w = image_box(obj, &data).0;
                    (w, w)
                } else if let Some(ref vectors) = obj.canvas {
                    let w = canvas::measure(vectors).0;
                    (w, w)
                } else if obj.qr.is_some() {
                    let w = qr_code(obj)?.size;
                    (w, w)
                } else if obj.attachment.is_some() {
                    let w = fixed_dimension(&obj.width).unwrap_or(7.0);
                    (w, w)
                } else {
                    (0.0, 0.0)
                };
                Ok((mn + horiz, mx + horiz))
            }
        }
    }

    /// pdfmake `TextInlines.buildInlines` min/max: min = widest inline without its leading and
    /// trailing spaces; max = widest explicit line without its first leading and last trailing
    /// spaces. Uses the same inlines (and word cache) as [`Self::layout_inline_runs`].
    pub(super) fn text_min_max(
        &self,
        runs: &[(String, ResolvedStyle)],
        node_style: &ResolvedStyle,
    ) -> Result<(f32, f32), PdfMakeError> {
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
        let mut min_w = 0.0f32;
        let mut max_w = 0.0f32;
        // (width so far, leading cut of the line's first inline)
        let mut line: Option<(f32, f32)> = None;
        for item in self.inline_items(runs, &fonts) {
            match item {
                InlineItem::Word(w) => {
                    min_w = min_w.max((w.width - w.leading - w.trailing).max(0.0));
                    let (width, lead) = line.get_or_insert((0.0, w.leading));
                    *width += w.width;
                    max_w = max_w.max((*width - *lead - w.trailing).max(0.0));
                }
                InlineItem::Break(_) => line = None,
            }
        }
        // pdfmake: a `noWrap` text node is as wide as its widest line.
        if node_style.no_wrap {
            min_w = max_w;
        }
        Ok((min_w, max_w.max(min_w)))
    }
}
