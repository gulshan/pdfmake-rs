use serde::Serialize;

use crate::model::{CallbackId, ContentNode, PageBreak, PageOrientation, PageSize, StyleRef};
use crate::PdfMakeError;

/// Metadata about a table node passed to `TableLayout` methods and JS layout callbacks.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableNodeInfo {
    pub row_count: usize,
    pub col_count: usize,
    /// Calculated content widths per column (empty while widths are still being measured).
    pub widths: Vec<f32>,
    pub header_rows: usize,
}

/// Position where a node starts (mirrors pdfmake's `startPosition`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headline_level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<StyleRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_break: Option<PageBreak>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_orientation: Option<PageOrientation>,
    /// `text`, `stack`, `columns`, `ul`, `ol`, `table`, `image`, `svg` or `unknown`.
    pub node_type: &'static str,
    /// 1-based page numbers this node spans.
    pub page_numbers: Vec<usize>,
    /// Total page count of the current layout pass.
    pub pages: usize,
    pub start_position: StartPosition,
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

/// Resolves dynamic callbacks during layout and rendering.
///
/// Pure-Rust callers can implement this trait directly with closures/structs,
/// while `pdfmake-wasm` implements it via the JS trampoline.
pub trait CallbackResolver {
    /// `header` / `footer` callbacks: `(currentPage, pageCount, pageSize)`, 1-based page.
    fn resolve_dynamic_content(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_count: usize,
        page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError>;

    /// `background` callback: `(currentPage, pageSize)`, 1-based page.
    fn resolve_background(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError>;

    /// `pageBreakBefore` callback. Returning `true` inserts a page break before the node.
    fn should_break_before(
        &self,
        cb_id: CallbackId,
        ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError>;

    fn on_progress(&self, progress: f64);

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
    /// `Ok(None)` means "no color" (the line or fill is not drawn).
    fn resolve_table_color(
        &self,
        _cb_id: CallbackId,
        _index: usize,
        _node: &TableNodeInfo,
        _col_index: Option<usize>,
    ) -> Result<Option<String>, PdfMakeError> {
        Ok(None)
    }
}

/// Default no-op callback resolver for static pure-Rust documents.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopCallbackResolver;

impl CallbackResolver for NoopCallbackResolver {
    fn resolve_dynamic_content(
        &self,
        _cb_id: CallbackId,
        _current_page: usize,
        _page_count: usize,
        _page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        Ok(None)
    }

    fn resolve_background(
        &self,
        _cb_id: CallbackId,
        _current_page: usize,
        _page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        Ok(None)
    }

    fn should_break_before(
        &self,
        _cb_id: CallbackId,
        _ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError> {
        Ok(false)
    }

    fn on_progress(&self, _progress: f64) {}
}
