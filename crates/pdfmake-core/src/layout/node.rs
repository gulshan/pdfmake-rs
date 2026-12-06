//! Laying out one node: dispatch on its type, unbreakable blocks, and absolute/relative
//! positioning.

use crate::model::{ContentNode, ContentObject, NodeKind, PageBreak, UnbreakableOverflowPolicy};
use crate::PdfMakeError;

use super::engine::{LayoutEngine, Snake};
use super::media::fixed_dimension;
use super::page::{PageItem, PositionedAttachment};
use super::references::PAGE_NUMBER_PLACEHOLDER;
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
    obj.props
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .or_else(|| obj.kind.text().and_then(in_node))
}

/// pdfmake `processLeaf`: the text node itself when it has `outline`, else the last of
/// its inline items that has it.
pub(super) fn outline_source(obj: &ContentObject) -> Option<&ContentObject> {
    if obj.props.outline == Some(true) {
        return Some(obj);
    }
    match obj.kind.text() {
        Some(ContentNode::Array(items)) => items.iter().rev().find_map(|item| match item {
            ContentNode::Object(o) if o.props.outline == Some(true) => Some(&**o),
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
                let orientation = obj.props.page_orientation.and_then(|p| p.value());
                if obj.props.page_break == Some(PageBreak::Before) || self.forced.contains(&key) {
                    self.break_page(orientation)?;
                }
                let rec = self.begin_record(key, node);
                if obj.props.unbreakable == Some(true) {
                    self.layout_unbreakable(obj, parent_style, rec)?;
                } else {
                    self.layout_object_inner(obj, parent_style)?;
                }
                self.end_record(rec);
                if obj.props.page_break == Some(PageBreak::After) {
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

        match obj.kind {
            NodeKind::Text(_) | NodeKind::PageReference(_) | NodeKind::TextReference(_) => {
                self.pending_destination = node_id(obj);
                self.pending_outline = outline_source(obj);
                let laid_out = match obj.kind {
                    NodeKind::Text(ref text) => self.layout_text_node(text, &style),
                    // Prepared references: a page number placeholder, or (unresolved) nothing.
                    NodeKind::PageReference(_) => self.layout_text(PAGE_NUMBER_PLACEHOLDER, &style),
                    _ => self.layout_text("", &style),
                };
                self.pending_destination = None;
                self.pending_outline = None;
                laid_out?;
            }
            NodeKind::Stack(ref stack) => {
                for child in stack {
                    self.layout_node(child, &style)?;
                }
            }
            NodeKind::Columns(ref cols) => {
                let gap = style.column_gap;
                if cols.snaking == Some(true) {
                    self.layout_snaking_columns(&cols.columns, gap, &style)?;
                } else {
                    self.layout_columns(&cols.columns, gap, &style)?;
                }
            }
            NodeKind::List(ref list) => self.layout_list(obj, list, &style)?,
            NodeKind::Table(ref t) => {
                self.layout_table(&t.table, t.layout.as_ref(), &style, t.alignment)?;
            }
            NodeKind::Image(ref image) => self.layout_image(obj, image, &style)?,
            NodeKind::Canvas(ref vectors) => self.layout_canvas(vectors, &style)?,
            NodeKind::Qr(ref qr) => self.layout_qr(obj, qr, &style)?,
            NodeKind::Attachment(ref a) => {
                // pdfmake `measureAttachment` / `addAttachment`: an icon area, not aligned.
                let w = fixed_dimension(&obj.props.width).unwrap_or(7.0);
                let h = fixed_dimension(&obj.props.height).unwrap_or(18.0);
                self.ensure_space(h)?;
                self.push_item(PageItem::Attachment(PositionedAttachment {
                    rect: [self.area_left, self.cursor_y, w, h],
                    file: a.file.clone(),
                    icon: a.icon.clone(),
                    appearance_bbox: None,
                }));
                self.cursor_y += h;
            }
            // Sections are laid out by `layout_body`; tables of contents are expanded before
            // layout.
            NodeKind::Section(_) | NodeKind::Toc(_) | NodeKind::Empty => {}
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
        if obj.props.absolute_position.is_none() && obj.props.relative_position.is_none() {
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
        if let Some(p) = obj.props.absolute_position {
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
            self.no_break = obj.kind.is_box();
        }
        if let Some(p) = obj.props.relative_position {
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
        ContentNode::Object(o) => o.kind.name(),
    }
}
