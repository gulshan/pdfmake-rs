//! Laying out one node: dispatch on its type, unbreakable blocks, and absolute/relative
//! positioning.

use crate::model::{ContentNode, ContentObject, PageBreak, UnbreakableOverflowPolicy};
use crate::PdfMakeError;

use super::engine::{LayoutEngine, Snake};
use super::media::fixed_dimension;
use super::page::{PageItem, PositionedAttachment};
use super::style::{ResolvedStyle, ZERO_MARGINS};

/// Flow state saved while a positioned node is laid out (pdfmake `beginDetachedBlock`).
pub(super) struct Detached {
    pub(super) page: usize,
    pub(super) cursor_y: f32,
    pub(super) area_left: f32,
    pub(super) area_width: f32,
    pub(super) reserved_bottom: f32,
    pub(super) row_break_offset: f32,
    pub(super) no_break: bool,
    pub(super) snake: Option<Snake>,
    pub(super) snake_nested: usize,
    pub(super) col_top: Option<(usize, f32)>,
    /// Horizontal move of the pending list markers (pdfmake draws a marker at the x of the
    /// item's first line).
    pub(super) marker_dx: f32,
    /// `break_y` of the pages that existed: page breaks of positioned content do not split
    /// the tables around it.
    pub(super) break_ys: Vec<Option<f32>>,
}

/// pdfmake `getNodeId`: the node's `id`, or the first `id` among its inline text items.
pub(super) fn node_id(obj: &ContentObject) -> Option<&str> {
    fn in_node(node: &ContentNode) -> Option<&str> {
        match node {
            ContentNode::Object(o) => node_id(o),
            ContentNode::Array(items) => items.iter().find_map(in_node),
            _ => None,
        }
    }
    obj.id
        .as_deref()
        .filter(|id| !id.is_empty())
        .or_else(|| obj.text.as_deref().and_then(in_node))
}

/// pdfmake `processLeaf`: the text node itself when it has `outline`, else the last of
/// its inline items that has it.
pub(super) fn outline_source(obj: &ContentObject) -> Option<&ContentObject> {
    if obj.outline == Some(true) {
        return Some(obj);
    }
    match obj.text.as_deref() {
        Some(ContentNode::Array(items)) => items.iter().rev().find_map(|item| match item {
            ContentNode::Object(o) if o.outline == Some(true) => Some(&**o),
            _ => None,
        }),
        _ => None,
    }
}

impl<'a> LayoutEngine<'a> {
    pub(super) fn layout_node(
        &mut self,
        node: &'a ContentNode,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let key = node as *const ContentNode as usize;
        match node {
            ContentNode::Array(items) => {
                for item in items {
                    self.layout_node(item, parent_style)?;
                }
                Ok(())
            }
            ContentNode::Text(_) | ContentNode::Number(_) => {
                if self.forced.contains(&key) {
                    self.new_page()?;
                }
                let rec = self.begin_record(key, node);
                match node {
                    ContentNode::Text(s) => self.layout_text(s, parent_style)?,
                    ContentNode::Number(n) => self.layout_text(&n.to_string(), parent_style)?,
                    _ => {}
                }
                self.end_record(rec);
                Ok(())
            }
            ContentNode::Object(obj) => {
                let orientation = obj.page_orientation.and_then(|p| p.value());
                if obj.page_break == Some(PageBreak::Before) || self.forced.contains(&key) {
                    self.break_page(orientation)?;
                }
                let rec = self.begin_record(key, node);
                if obj.unbreakable == Some(true) {
                    self.layout_unbreakable(obj, parent_style, rec)?;
                } else {
                    self.layout_object_inner(obj, parent_style)?;
                }
                self.end_record(rec);
                if obj.page_break == Some(PageBreak::After) {
                    self.break_page(orientation)?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn layout_unbreakable(
        &mut self,
        obj: &'a ContentObject,
        parent_style: &ResolvedStyle,
        rec: Option<usize>,
    ) -> Result<(), PdfMakeError> {
        let snap = self.snapshot();
        let start = (self.current_page, self.flow_breaks);
        let was_at_top = self.at_flow_top();

        self.layout_object_inner(obj, parent_style)?;

        // Moved to another page or snaking column.
        let moved = |e: &Self, (page, breaks): (usize, u32)| {
            e.current_page > page || e.flow_breaks != breaks
        };
        if moved(self, start) {
            if !was_at_top {
                // Roll back and retry on a fresh page (or in the next snaking column).
                self.restore(&snap);
                self.flow_break()?;
                self.restart_record(rec);
                let fresh = (self.current_page, self.flow_breaks);
                self.layout_object_inner(obj, parent_style)?;
                if !moved(self, fresh) {
                    return Ok(());
                }
            }
            if self.overflow_policy == UnbreakableOverflowPolicy::Error {
                return Err(PdfMakeError::UnbreakableOverflow);
            }
        }
        Ok(())
    }

    pub(super) fn layout_object_inner(
        &mut self,
        obj: &'a ContentObject,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let mut style = parent_style.clone();
        style.margin = ZERO_MARGINS;
        style.apply_object(obj, self.named_styles);

        let detached = self.begin_detached(obj, &mut style);
        self.apply_vertical_margin(style.margin.top)?;

        let saved = (self.area_left, self.area_width, self.col_dx, self.col_dw);
        self.area_left += style.margin.left;
        self.area_width = (self.area_width - style.margin.left - style.margin.right).max(1.0);

        if let Some(ref text_node) = obj.text {
            self.pending_destination = node_id(obj);
            self.pending_outline = outline_source(obj);
            let laid_out = self.layout_text_node(text_node, &style);
            self.pending_destination = None;
            self.pending_outline = None;
            laid_out?;
        } else if let Some(ref stack) = obj.stack {
            for child in stack {
                self.layout_node(child, &style)?;
            }
        } else if let Some(ref cols) = obj.columns {
            let gap = style.column_gap;
            if obj.snaking_columns == Some(true) {
                self.layout_snaking_columns(cols, gap, &style)?;
            } else {
                self.layout_columns(cols, gap, &style)?;
            }
        } else if let Some(ref items) = obj.ul {
            self.layout_list(obj, items, false, &style)?;
        } else if let Some(ref items) = obj.ol {
            self.layout_list(obj, items, true, &style)?;
        } else if let Some(ref table) = obj.table {
            self.layout_table(table, obj.layout.as_ref(), &style, obj.table_alignment)?;
        } else if obj.image.is_some() || obj.svg.is_some() {
            self.layout_image(obj, &style)?;
        } else if let Some(ref vectors) = obj.canvas {
            self.layout_canvas(vectors, &style)?;
        } else if obj.qr.is_some() {
            self.layout_qr(obj, &style)?;
        } else if let Some(ref file) = obj.attachment {
            // pdfmake `measureAttachment` / `addAttachment`: an icon area, not aligned.
            let w = fixed_dimension(&obj.width).unwrap_or(7.0);
            let h = fixed_dimension(&obj.height).unwrap_or(18.0);
            self.ensure_space(h)?;
            self.push_item(PageItem::Attachment(PositionedAttachment {
                rect: [self.area_left, self.cursor_y, w, h],
                file: file.clone(),
                icon: obj.icon.clone(),
                appearance_bbox: None,
            }));
            self.cursor_y += h;
        }

        (self.area_left, self.area_width) = self.shifted_area(saved.0, saved.1, saved.2, saved.3);
        self.apply_vertical_margin(style.margin.bottom)?;
        if let Some(saved) = detached {
            self.end_detached(saved);
        }
        Ok(())
    }

    /// pdfmake `absolutePosition` (page coordinates; the width up to the right page margin)
    /// and `relativePosition` (an offset from the current position): the node is laid out
    /// there without margins, and the flow continues where it was.
    pub(super) fn begin_detached(
        &mut self,
        obj: &ContentObject,
        style: &mut ResolvedStyle,
    ) -> Option<Detached> {
        if obj.absolute_position.is_none() && obj.relative_position.is_none() {
            return None;
        }
        let mut saved = Detached {
            marker_dx: 0.0,
            page: self.current_page,
            cursor_y: self.cursor_y,
            area_left: self.area_left,
            area_width: self.area_width,
            reserved_bottom: self.reserved_bottom,
            row_break_offset: self.row_break_offset,
            no_break: self.no_break,
            snake: self.snake.take(),
            snake_nested: std::mem::take(&mut self.snake_nested),
            col_top: self.col_top.take(),
            break_ys: self.pages.iter().map(|p| p.break_y).collect(),
        };
        style.margin = ZERO_MARGINS;
        self.row_break_offset = 0.0;
        if let Some(p) = obj.absolute_position {
            let x = p.x.unwrap_or(0.0);
            // Headers, footers and backgrounds span the whole page.
            let right = if self.fixed_area {
                0.0
            } else {
                self.margins.right
            };
            self.area_left = x;
            self.area_width = (self.page_size.width - x - right).max(1.0);
            self.cursor_y = p.y.unwrap_or(0.0);
            self.reserved_bottom = 0.0;
            // pdfmake `addImage`, `addCanvas`, …: only nodes without `absolutePosition` move to
            // the next page when they do not fit.
            self.no_break = obj.image.is_some()
                || obj.svg.is_some()
                || obj.canvas.is_some()
                || obj.qr.is_some()
                || obj.attachment.is_some();
        }
        if let Some(p) = obj.relative_position {
            self.area_left += p.x.unwrap_or(0.0);
            self.cursor_y += p.y.unwrap_or(0.0);
        }
        saved.marker_dx = self.area_left - saved.area_left;
        for m in &mut self.pending_markers {
            m.list_left += saved.marker_dx;
        }
        Some(saved)
    }

    pub(super) fn end_detached(&mut self, saved: Detached) {
        self.current_page = saved.page;
        self.cursor_y = saved.cursor_y;
        self.area_left = saved.area_left;
        self.area_width = saved.area_width;
        self.reserved_bottom = saved.reserved_bottom;
        self.row_break_offset = saved.row_break_offset;
        self.no_break = saved.no_break;
        self.snake = saved.snake;
        self.snake_nested = saved.snake_nested;
        self.col_top = saved.col_top;
        for m in &mut self.pending_markers {
            m.list_left -= saved.marker_dx;
        }
        for (page, break_y) in self.pages.iter_mut().zip(saved.break_ys) {
            page.break_y = break_y;
        }
    }
}

pub(super) fn node_type(node: &ContentNode) -> &'static str {
    match node {
        ContentNode::Text(_) | ContentNode::Number(_) => "text",
        ContentNode::Array(_) => "stack",
        ContentNode::Object(o) => {
            if o.text.is_some() {
                "text"
            } else if o.stack.is_some() {
                "stack"
            } else if o.columns.is_some() {
                "columns"
            } else if o.ul.is_some() {
                "ul"
            } else if o.ol.is_some() {
                "ol"
            } else if o.table.is_some() {
                "table"
            } else if o.image.is_some() {
                "image"
            } else if o.svg.is_some() {
                "svg"
            } else if o.qr.is_some() {
                "qr"
            } else if o.attachment.is_some() {
                "attachment"
            } else {
                "unknown"
            }
        }
    }
}
