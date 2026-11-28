#[cfg(feature = "serde")]
use serde::Serialize;

use crate::model::{
    CallbackId, ContentNode, LineStyle, PageBreak, PageOrientation, PageSize, StyleRef,
};
use crate::PdfMakeError;

/// Metadata about a table node passed to `TableLayout` methods and JS layout callbacks.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct TableNodeInfo {
    pub row_count: usize,
    pub col_count: usize,
    /// Calculated content widths per column (empty while widths are still being measured).
    pub widths: Vec<f32>,
    pub header_rows: usize,
}

/// Position where a node starts (mirrors pdfmake's `startPosition`).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct StartPosition {
    /// 1-based page number.
    pub page_number: usize,
    pub left: f32,
    pub top: f32,
    pub vertical_ratio: f32,
    pub horizontal_ratio: f32,
    pub page_inner_height: f32,
    pub page_inner_width: f32,
    pub page_orientation: PageOrientation,
}

/// Linearized information about a laid-out node, passed to `pageBreakBefore`.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct NodeInfo {
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub id: Option<String>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub headline_level: Option<u32>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub text: Option<String>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub style: Option<StyleRef>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub page_break: Option<PageBreak>,
    #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
    pub page_orientation: Option<PageOrientation>,
    /// `text`, `stack`, `columns`, `ul`, `ol`, `table`, `image`, `svg` or `unknown`.
    pub node_type: &'static str,
    /// 1-based page numbers this node spans.
    pub page_numbers: Vec<usize>,
    /// Total page count of the current layout pass.
    pub pages: usize,
    pub start_position: StartPosition,
}

/// The page a `header`, `footer` or `background` is made for.
#[derive(Debug, Clone, Copy)]
pub struct PageInfo {
    /// 1-based page number.
    pub current_page: usize,
    pub page_count: usize,
    pub page_size: PageSize,
}

/// Context passed to `CallbackResolver::should_break_before` during pagination.
#[derive(Debug, Clone, Copy)]
pub struct PageBreakContext<'a> {
    /// Index of the current node within `nodes`.
    pub index: usize,
    /// All nodes of the current layout pass, in document order.
    pub nodes: &'a [NodeInfo],
    /// Layout pass number (changes whenever `nodes` changes).
    pub pass: usize,
}

impl<'a> PageBreakContext<'a> {
    pub fn current(&self) -> &'a NodeInfo {
        &self.nodes[self.index]
    }

    fn page(&self) -> usize {
        self.current().page_numbers.first().copied().unwrap_or(0)
    }

    pub fn following_nodes_on_page(&self) -> Vec<&'a NodeInfo> {
        let page = self.page();
        self.nodes[self.index + 1..]
            .iter()
            .filter(|n| n.page_numbers.contains(&page))
            .collect()
    }

    pub fn nodes_on_next_page(&self) -> Vec<&'a NodeInfo> {
        let page = self.page() + 1;
        self.nodes[self.index + 1..]
            .iter()
            .filter(|n| n.page_numbers.contains(&page))
            .collect()
    }

    pub fn previous_nodes_on_page(&self) -> Vec<&'a NodeInfo> {
        let page = self.page();
        self.nodes[..self.index]
            .iter()
            .filter(|n| n.page_numbers.contains(&page))
            .collect()
    }
}

/// Answers `{ "__cbId": n }` callback placeholders of JSON documents (`pdfmake-wasm`
/// implements it with the JS callbacks) and reports progress. Every method has a default
/// that does nothing; Rust documents usually use closures ([`crate::model::Func`]) instead.
pub trait CallbackResolver {
    /// `header` / `footer` callbacks: `(currentPage, pageCount, pageSize)`, 1-based page.
    fn resolve_dynamic_content(
        &self,
        _cb_id: CallbackId,
        _current_page: usize,
        _page_count: usize,
        _page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        Ok(None)
    }

    /// `background` callback: `(currentPage, pageSize)`, 1-based page.
    fn resolve_background(
        &self,
        _cb_id: CallbackId,
        _current_page: usize,
        _page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        Ok(None)
    }

    /// `pageBreakBefore` callback. Returning `true` inserts a page break before the node.
    fn should_break_before(
        &self,
        _cb_id: CallbackId,
        _ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError> {
        Ok(false)
    }

    /// Rendering progress in `[0, 1]`.
    fn on_progress(&self, _progress: f64) {}

    /// Evaluates a numeric table layout callback (e.g. `hLineWidth`, `paddingLeft`, `heights`).
    fn resolve_table_number(
        &self,
        _cb_id: CallbackId,
        _index: usize,
        _node: &TableNodeInfo,
        _col_index: Option<usize>,
    ) -> Result<Option<f32>, PdfMakeError> {
        Ok(None)
    }

    /// Evaluates a color table layout callback (e.g. `hLineColor`, `fillColor`).
    /// `Ok(None)` means "no color" (the line or fill is not drawn); `fillColor` may also
    /// return a pattern fill.
    fn resolve_table_color(
        &self,
        _cb_id: CallbackId,
        _index: usize,
        _node: &TableNodeInfo,
        _col_index: Option<usize>,
    ) -> Result<Option<crate::model::ColorSpec>, PdfMakeError> {
        Ok(None)
    }

    /// Evaluates a line style table layout callback (`hLineStyle`, `vLineStyle`).
    /// `Ok(None)` draws a solid line.
    fn resolve_table_line_style(
        &self,
        _cb_id: CallbackId,
        _index: usize,
        _node: &TableNodeInfo,
    ) -> Result<Option<LineStyle>, PdfMakeError> {
        Ok(None)
    }
}

/// Default no-op callback resolver for static pure-Rust documents.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopCallbackResolver;

impl CallbackResolver for NoopCallbackResolver {}
