use crate::model::{CallbackId, ContentNode, PageSize};
use crate::PdfMakeError;

/// Metadata about a table node passed to `TableLayout` methods.
#[derive(Debug, Clone, Default)]
pub struct TableNodeInfo {
    pub row_count: usize,
    pub col_count: usize,
    pub widths: Vec<f32>,
}

/// Context passed to `CallbackResolver::should_break_before` during pagination.
#[derive(Debug, Clone)]
pub struct PageBreakContext<'a> {
    pub current_node: &'a ContentNode,
    pub page_number: usize,
    pub page_size: PageSize,
}

/// Resolves dynamic callbacks during layout and rendering.
///
/// Pure-Rust callers can implement this trait directly with closures/structs,
/// while `pdfmake-wasm` implements it via the JS trampoline.
pub trait CallbackResolver {
    fn resolve_dynamic_content(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_count: usize,
        page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError>;

    fn resolve_background(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError>;

    fn should_break_before(
        &self,
        cb_id: CallbackId,
        ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError>;

    fn on_progress(&self, progress: f64);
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
