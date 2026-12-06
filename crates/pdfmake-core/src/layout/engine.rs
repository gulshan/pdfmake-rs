//! The layout engine's state: pages, the flow cursor, page breaks, snapshots and node records.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::callbacks::{NodeInfo, StartPosition};
use crate::fonts::FontRegistry;
use crate::layout::table::TableCtx;
use crate::model::{
    ContentNode, ContentObject, ImageSource, PageMargins, PageOrientation, PageSize, Style,
    UnbreakableOverflowPolicy,
};
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

use super::document::{with_orientation, NodeRecord};
use super::font_cache::FontCache;
use super::list::PendingMarker;
use super::node::node_type;
use super::page::{LaidOutPage, PageItem};
use super::text::flatten_text;
use super::{LayoutOptions, SharedImages};

/// Rollback point for unbreakable blocks and table rows.
pub(super) struct Snapshot {
    pub(super) pages_len: usize,
    pub(super) current_page: usize,
    /// Item counts of pages `current_page..` at snapshot time.
    pub(super) item_lens: Vec<usize>,
    pub(super) cursor_y: f32,
    pub(super) records_len: usize,
    pub(super) area_left: f32,
    pub(super) area_width: f32,
    pub(super) col_dx: f32,
    pub(super) col_dw: f32,
    pub(super) col_top: Option<(usize, f32)>,
    /// Column, top and bottom of the snaking columns group.
    pub(super) snake: Option<(usize, f32, (usize, f32))>,
}

/// A snaking columns group being laid out (pdfmake's `snakingColumns` snapshot).
#[derive(Debug, Clone)]
pub(super) struct Snake {
    pub(super) widths: Vec<f32>,
    pub(super) gap: f32,
    /// The column being filled.
    pub(super) column: usize,
    /// Where the columns start on the current page.
    pub(super) top: f32,
    /// The lowest point any column reached (on the latest page).
    pub(super) bottom: (usize, f32),
    /// Tables started inside the group: `table_stack[table_depth..]`; their header rows
    /// repeat in every column.
    pub(super) table_depth: usize,
    /// `col_dx` when the group started.
    pub(super) dx_start: f32,
}

pub(super) struct LayoutEngine<'a> {
    pub(super) page_size: PageSize,
    pub(super) margins: PageMargins,
    pub(super) section: usize,
    pub(super) area_left: f32,
    pub(super) area_width: f32,
    pub(super) pages: Vec<LaidOutPage>,
    pub(super) current_page: usize,
    pub(super) cursor_y: f32,
    pub(super) fonts: &'a FontRegistry,
    pub(super) vfs: &'a VirtualFileSystem,
    pub(super) named_styles: Option<&'a HashMap<String, Style>>,
    pub(super) overflow_policy: UnbreakableOverflowPolicy,
    pub(super) opts: LayoutOptions<'a>,
    /// Node keys that get a forced page break (from `pageBreakBefore`).
    pub(super) forced: HashSet<usize>,
    /// Whether to record nodes for `pageBreakBefore`.
    pub(super) track: bool,
    pub(super) records: Vec<NodeRecord>,
    pub(super) record_index: HashMap<usize, usize>,
    /// Header/footer/background mode: never paginate.
    pub(super) fixed_area: bool,
    /// Tables currently being laid out whose header rows repeat on new pages.
    pub(super) table_stack: Vec<Rc<TableCtx<'a>>>,
    pub(super) repeating_headers: bool,
    /// Decoded images shared across engines and layout passes.
    pub(super) images: SharedImages,
    /// Document-level `images` dictionary.
    pub(super) doc_images: Option<&'a HashMap<String, ImageSource>>,
    /// List markers to draw next to the next text line.
    pub(super) pending_markers: Vec<PendingMarker>,
    /// Parsed fonts and measured word widths.
    pub(super) font_cache: RefCell<FontCache<'a>>,
    /// Space kept free at the bottom of every page while laying out the cells of a table row
    /// (its bottom padding and line, pdfmake's `reservedAtBottom`).
    pub(super) reserved_bottom: f32,
    /// Offset from the top of a new page while laying out the cells of a table row (its top
    /// padding, plus its top line in tables without header rows).
    pub(super) row_break_offset: f32,
    /// `id` of the text node being laid out: its first line becomes a named destination.
    pub(super) pending_destination: Option<&'a str>,
    /// The text node (or inline item) with `outline` being laid out: its first line
    /// becomes an outline entry.
    pub(super) pending_outline: Option<&'a ContentObject>,
    /// Laying out an image, SVG, canvas, QR code or attachment with its own
    /// `absolutePosition`: it stays where it is placed, even when it does not fit.
    pub(super) no_break: bool,
    /// The innermost snaking columns group (pdfmake `getSnakingSnapshot`).
    pub(super) snake: Option<Snake>,
    /// Column groups and table rows entered inside `snake`: their page breaks stay in the
    /// column (pdfmake `isInNestedNonSnakingGroup`).
    pub(super) snake_nested: usize,
    /// Total horizontal move (and width change) of the flow by snaking column changes:
    /// areas saved before a change are restored shifted by the difference.
    pub(super) col_dx: f32,
    pub(super) col_dw: f32,
    /// Top of the current snaking column (page, y), which counts as the top of the page.
    pub(super) col_top: Option<(usize, f32)>,
    /// Breaks to a new page or snaking column so far.
    pub(super) flow_breaks: u32,
}

impl<'a> LayoutEngine<'a> {
    pub(super) fn new(
        fonts: &'a FontRegistry,
        vfs: &'a VirtualFileSystem,
        named_styles: Option<&'a HashMap<String, Style>>,
        overflow_policy: UnbreakableOverflowPolicy,
        opts: LayoutOptions<'a>,
        page_size: PageSize,
        margins: PageMargins,
    ) -> Self {
        let mut engine = Self {
            page_size,
            margins,
            section: 0,
            area_left: 0.0,
            area_width: 1.0,
            pages: Vec::new(),
            current_page: 0,
            cursor_y: margins.top,
            fonts,
            vfs,
            named_styles,
            overflow_policy,
            opts,
            forced: HashSet::new(),
            track: false,
            records: Vec::new(),
            record_index: HashMap::new(),
            fixed_area: false,
            table_stack: Vec::new(),
            repeating_headers: false,
            images: Rc::default(),
            doc_images: None,
            pending_markers: Vec::new(),
            font_cache: RefCell::default(),
            reserved_bottom: 0.0,
            row_break_offset: 0.0,
            pending_destination: None,
            pending_outline: None,
            no_break: false,
            snake: None,
            snake_nested: 0,
            col_dx: 0.0,
            col_dw: 0.0,
            col_top: None,
            flow_breaks: 0,
        };
        engine.set_geometry(page_size, margins);
        engine
    }

    pub(super) fn set_geometry(&mut self, size: PageSize, margins: PageMargins) {
        self.page_size = size;
        self.margins = margins;
        self.area_left = margins.left;
        self.area_width = (size.width - margins.left - margins.right).max(1.0);
    }

    /// pdfmake `moveToNextPage(pageOrientation)`: page breaks may switch orientation.
    pub(super) fn break_page(
        &mut self,
        orientation: Option<PageOrientation>,
    ) -> Result<(), PdfMakeError> {
        if let Some(o) = orientation {
            let size = with_orientation(self.page_size, o);
            if size != self.page_size {
                self.set_geometry(size, self.margins);
                // Force a fresh page with the new geometry.
                self.current_page = self.pages.len().saturating_sub(1);
            }
        }
        self.new_page()
    }

    pub(super) fn new_page(&mut self) -> Result<(), PdfMakeError> {
        if self.fixed_area {
            return Ok(());
        }
        let (cp, y) = (self.current_page, self.cursor_y);
        let leaving = &mut self.pages[cp].break_y;
        *leaving = Some(leaving.map_or(y, |b| b.max(y)));
        if self.current_page + 1 < self.pages.len() {
            self.current_page += 1;
            self.cursor_y = self.pages[self.current_page].flow_top;
        } else {
            self.pages
                .push(LaidOutPage::new(self.page_size, self.margins, self.section));
            self.current_page = self.pages.len() - 1;
            self.cursor_y = self.margins.top;
            if !self.table_stack.is_empty() && !self.repeating_headers {
                self.repeat_table_headers(0, true)?;
            }
        }
        // pdfmake `onRowBreak`: a table row continuing on this page starts below its top
        // padding.
        self.cursor_y += self.row_break_offset;
        Ok(())
    }

    pub(super) fn max_y(&self) -> f32 {
        if self.fixed_area {
            f32::INFINITY
        } else {
            self.page_size.height - self.margins.bottom - self.reserved_bottom
        }
    }

    pub(super) fn page_bottom(&self, page: usize) -> f32 {
        let p = &self.pages[page];
        p.size.height - p.margins.bottom
    }

    pub(super) fn at_flow_top(&self) -> bool {
        let top = self.pages[self.current_page].flow_top;
        self.is_flow_top(self.current_page, self.cursor_y)
            || (self.row_break_offset > 0.0
                && (self.cursor_y - top - self.row_break_offset).abs() < 0.5)
    }

    /// Whether `y` is the top of the flow on `page`: of the page, or of the snaking column.
    pub(super) fn is_flow_top(&self, page: usize, y: f32) -> bool {
        (y - self.pages[page].flow_top).abs() < 0.5
            || self
                .col_top
                .is_some_and(|(p, top)| p == page && (y - top).abs() < 0.5)
    }

    /// pdfmake `snakingAwarePageBreak` / `_fitOnPage`: in snaking columns, the next column
    /// (at the top of the columns), or after the last one the first column of a new page;
    /// elsewhere a new page.
    pub(super) fn flow_break(&mut self) -> Result<(), PdfMakeError> {
        if self.fixed_area {
            return Ok(());
        }
        self.flow_breaks += 1;
        let pos = (self.current_page, self.cursor_y);
        let Some(snake) = self.snake.as_mut().filter(|_| self.snake_nested == 0) else {
            return self.new_page();
        };
        if pos.0 > snake.bottom.0 || (pos.0 == snake.bottom.0 && pos.1 > snake.bottom.1) {
            snake.bottom = pos;
        }
        let c = snake.column;
        if c + 1 < snake.widths.len() {
            let (dx, dw) = (
                snake.widths[c] + snake.gap,
                snake.widths[c + 1] - snake.widths[c],
            );
            snake.column += 1;
            self.cursor_y = snake.top;
            self.shift_flow(dx, dw);
        } else {
            let dx = -(snake.widths[..c].iter().sum::<f32>() + c as f32 * snake.gap);
            let dw = snake.widths[0] - snake.widths[c];
            snake.column = 0;
            let depth = snake.table_depth;
            self.shift_flow(dx, dw);
            // Header rows of tables around the group repeat once per page.
            let own = self
                .table_stack
                .split_off(depth.min(self.table_stack.len()));
            let broke = self.new_page();
            self.table_stack.extend(own);
            broke?;
            let pos = (self.current_page, self.cursor_y);
            if let Some(snake) = self.snake.as_mut() {
                snake.top = pos.1;
                snake.bottom = pos;
            }
        }
        // Header rows of the group's own tables repeat in every column.
        let depth = self.snake.as_ref().map_or(0, |s| s.table_depth);
        if self.table_stack.len() > depth {
            self.repeat_table_headers(depth, false)?;
        }
        self.col_top = Some((self.current_page, self.cursor_y));
        Ok(())
    }

    /// Moves the flow (and the pending list markers) to another snaking column.
    pub(super) fn shift_flow(&mut self, dx: f32, dw: f32) {
        self.area_left += dx;
        self.area_width = (self.area_width + dw).max(1.0);
        self.col_dx += dx;
        self.col_dw += dw;
        for m in &mut self.pending_markers {
            m.list_left += dx;
        }
    }

    /// An area saved before snaking column changes, moved with them.
    pub(super) fn shifted_area(&self, left: f32, width: f32, dx: f32, dw: f32) -> (f32, f32) {
        (left + self.col_dx - dx, (width + self.col_dw - dw).max(1.0))
    }

    /// pdfmake `processNode`: a top or bottom margin that does not fit on the page moves to
    /// the top of the next page (or snaking column), even at the top of a page or after the
    /// last node (a trailing empty page); the rest of the margin is dropped.
    pub(super) fn apply_vertical_margin(&mut self, margin: f32) -> Result<(), PdfMakeError> {
        if margin > 0.0 && !self.no_break && self.cursor_y + margin > self.max_y() {
            self.cursor_y = self.max_y();
            self.flow_break()
        } else {
            self.cursor_y += margin;
            Ok(())
        }
    }

    /// Breaks to a new page if `h` does not fit (unless already at the top of a page).
    pub(super) fn ensure_space(&mut self, h: f32) -> Result<(), PdfMakeError> {
        if self.no_break {
            return Ok(());
        }
        if self.cursor_y + h > self.max_y() && !self.at_flow_top() {
            self.flow_break()?;
        }
        Ok(())
    }

    pub(super) fn push_item(&mut self, item: PageItem) {
        let cp = self.current_page;
        self.pages[cp].items.push(item);
    }

    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            pages_len: self.pages.len(),
            current_page: self.current_page,
            item_lens: self.pages[self.current_page..]
                .iter()
                .map(|p| p.items.len())
                .collect(),
            cursor_y: self.cursor_y,
            records_len: self.records.len(),
            area_left: self.area_left,
            area_width: self.area_width,
            col_dx: self.col_dx,
            col_dw: self.col_dw,
            col_top: self.col_top,
            snake: self.snake.as_ref().map(|s| (s.column, s.top, s.bottom)),
        }
    }

    pub(super) fn restore(&mut self, snap: &Snapshot) {
        self.pages.truncate(snap.pages_len);
        for (i, len) in snap.item_lens.iter().enumerate() {
            if let Some(page) = self.pages.get_mut(snap.current_page + i) {
                page.items.truncate(*len);
            }
        }
        self.current_page = snap.current_page;
        self.cursor_y = snap.cursor_y;
        let dx = snap.col_dx - self.col_dx;
        for m in &mut self.pending_markers {
            m.list_left += dx;
        }
        self.area_left = snap.area_left;
        self.area_width = snap.area_width;
        self.col_dx = snap.col_dx;
        self.col_dw = snap.col_dw;
        self.col_top = snap.col_top;
        if let (Some(s), Some((column, top, bottom))) = (self.snake.as_mut(), snap.snake) {
            s.column = column;
            s.top = top;
            s.bottom = bottom;
        }
        for rec in self
            .records
            .drain(snap.records_len.min(self.records.len())..)
        {
            self.record_index.remove(&rec.key);
        }
    }

    pub(super) fn begin_record(&mut self, key: usize, node: &ContentNode) -> Option<usize> {
        if !self.track || self.record_index.contains_key(&key) {
            return None;
        }
        let obj = match node {
            ContentNode::Object(o) => Some(o.as_ref()),
            _ => None,
        };
        let idx = self.records.len();
        self.records.push(NodeRecord {
            key,
            info: NodeInfo {
                id: obj.and_then(|o| o.props.id.clone()),
                headline_level: obj.and_then(|o| o.props.headline_level),
                text: flatten_text(node),
                style: obj.and_then(|o| o.props.style.clone()),
                page_break: obj.and_then(|o| o.props.page_break),
                page_orientation: obj
                    .and_then(|o| o.props.page_orientation.and_then(|p| p.value())),
                node_type: node_type(node),
                page_numbers: Vec::new(),
                pages: 0,
                start_position: self.start_position(),
            },
            start_page: self.current_page,
            end_page: self.current_page,
            has_explicit_break: obj.is_some_and(|o| o.props.page_break.is_some()),
        });
        self.record_index.insert(key, idx);
        Some(idx)
    }

    pub(super) fn start_position(&self) -> StartPosition {
        let inner_h = (self.page_size.height - self.margins.top - self.margins.bottom).max(1.0);
        let inner_w = (self.page_size.width - self.margins.left - self.margins.right).max(1.0);
        StartPosition {
            page_number: self.current_page + 1,
            left: self.area_left,
            top: self.cursor_y,
            vertical_ratio: (self.cursor_y - self.margins.top) / inner_h,
            horizontal_ratio: (self.area_left - self.margins.left) / inner_w,
            page_inner_height: inner_h,
            page_inner_width: inner_w,
            page_orientation: if self.page_size.width > self.page_size.height {
                PageOrientation::Landscape
            } else {
                PageOrientation::Portrait
            },
        }
    }

    pub(super) fn restart_record(&mut self, idx: Option<usize>) {
        if let Some(i) = idx {
            let pos = self.start_position();
            let page = self.current_page;
            if let Some(rec) = self.records.get_mut(i) {
                rec.info.start_position = pos;
                rec.start_page = page;
                rec.end_page = page;
            }
        }
    }

    pub(super) fn end_record(&mut self, idx: Option<usize>) {
        if let Some(i) = idx {
            let page = self.current_page;
            if let Some(rec) = self.records.get_mut(i) {
                rec.end_page = rec.end_page.max(page);
            }
        }
    }
}
