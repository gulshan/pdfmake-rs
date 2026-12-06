//! Minimum and maximum widths of nodes (pdfmake `DocMeasure`), for auto-sized columns and cells.

use crate::model::{ContentNode, Dimension, NodeKind};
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
                if let Some(Dimension::Fixed(w)) = obj.props.width {
                    return Ok((w + horiz, w + horiz));
                }
                let (mn, mx) = match obj.kind {
                    NodeKind::Text(_) | NodeKind::PageReference(_) | NodeKind::TextReference(_) => {
                        let mut runs = Vec::new();
                        self.collect_object_runs(obj, &s, &mut runs);
                        self.text_min_max(&runs, &s)?
                    }
                    NodeKind::Stack(ref stack) => {
                        let mut out = (0.0f32, 0.0f32);
                        for child in stack {
                            let (a, b) = self.measure_min_max(child, &s)?;
                            out = (out.0.max(a), out.1.max(b));
                        }
                        out
                    }
                    NodeKind::Columns(ref cols) => {
                        // pdfmake ColumnCalculator.measureMinMax
                        let cols = &cols.columns;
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
                    }
                    NodeKind::List(ref list) => {
                        let mut out = (0.0f32, 0.0f32);
                        for child in &list.items {
                            let (a, b) = self.measure_min_max(child, &s)?;
                            out = (out.0.max(a), out.1.max(b));
                        }
                        let gap = self.list_markers(list, &s)?.0;
                        (out.0 + gap, out.1 + gap)
                    }
                    NodeKind::Table(ref t) => {
                        self.measure_table(&t.table, t.layout.as_ref(), &s)?
                    }
                    NodeKind::Image(ref image) => {
                        let (_, data) = self.load_image(image)?;
                        let w = image_box(obj, image, &data).0;
                        (w, w)
                    }
                    NodeKind::Canvas(ref vectors) => {
                        let w = canvas::measure(vectors).0;
                        (w, w)
                    }
                    NodeKind::Qr(ref qr) => {
                        let w = qr_code(obj, qr)?.size;
                        (w, w)
                    }
                    NodeKind::Attachment(_) => {
                        let w = fixed_dimension(&obj.props.width).unwrap_or(7.0);
                        (w, w)
                    }
                    NodeKind::Section(_) | NodeKind::Toc(_) | NodeKind::Empty => (0.0, 0.0),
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
