use js_sys::Function;
use pdfmake_core::callbacks::{CallbackResolver, PageBreakContext};
use pdfmake_core::model::{CallbackId, ContentNode, PageSize};
use pdfmake_core::PdfMakeError;
use serde::Serialize;
use wasm_bindgen::JsValue;

/// Implements `CallbackResolver` by delegating to a JS trampoline function.
pub struct JsCallbackResolver {
    trampoline: Option<Function>,
    progress_cb: Option<Function>,
}

impl JsCallbackResolver {
    pub fn new(trampoline: Option<Function>, progress_cb: Option<Function>) -> Self {
        Self {
            trampoline,
            progress_cb,
        }
    }

    fn call_trampoline<P: Serialize>(
        &self,
        cb_id: CallbackId,
        payload: &P,
    ) -> Result<JsValue, PdfMakeError> {
        let Some(ref func) = self.trampoline else {
            return Ok(JsValue::NULL);
        };
        let js_payload = serde_wasm_bindgen::to_value(payload)
            .map_err(|e| PdfMakeError::Callback(format!("failed to serialize payload: {e}")))?;
        func.call2(&JsValue::NULL, &JsValue::from(cb_id.0), &js_payload)
            .map_err(|e| PdfMakeError::Callback(format!("JS callback threw: {e:?}")))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DynamicContentPayload {
    current_page: usize,
    page_count: usize,
    page_size: PageSize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackgroundPayload {
    current_page: usize,
    page_size: PageSize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PageBreakPayload<'a> {
    current_node: &'a ContentNode,
    page_number: usize,
    page_size: PageSize,
}

impl CallbackResolver for JsCallbackResolver {
    fn resolve_dynamic_content(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_count: usize,
        page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        let res = self.call_trampoline(
            cb_id,
            &DynamicContentPayload {
                current_page,
                page_count,
                page_size,
            },
        )?;
        if res.is_null() || res.is_undefined() {
            return Ok(None);
        }
        serde_wasm_bindgen::from_value(res)
            .map(Some)
            .map_err(|e| PdfMakeError::Callback(format!("invalid dynamic content return: {e}")))
    }

    fn resolve_background(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        let res = self.call_trampoline(
            cb_id,
            &BackgroundPayload {
                current_page,
                page_size,
            },
        )?;
        if res.is_null() || res.is_undefined() {
            return Ok(None);
        }
        serde_wasm_bindgen::from_value(res)
            .map(Some)
            .map_err(|e| PdfMakeError::Callback(format!("invalid background return: {e}")))
    }

    fn should_break_before(
        &self,
        cb_id: CallbackId,
        ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError> {
        let res = self.call_trampoline(
            cb_id,
            &PageBreakPayload {
                current_node: ctx.current_node,
                page_number: ctx.page_number,
                page_size: ctx.page_size,
            },
        )?;
        Ok(res.as_bool().unwrap_or(false))
    }

    fn on_progress(&self, progress: f64) {
        if let Some(ref cb) = self.progress_cb {
            let _ = cb.call1(&JsValue::NULL, &JsValue::from(progress));
        }
    }
}
