use std::cell::RefCell;

use js_sys::{Function, Object, Reflect};
use pdfmake_core::callbacks::{CallbackResolver, PageBreakContext, TableNodeInfo};
use pdfmake_core::model::{CallbackId, ColorSpec, ContentNode, LineStyle, PageSize};
use pdfmake_core::PdfMakeError;
use serde::Serialize;
use wasm_bindgen::JsValue;

/// Implements `CallbackResolver` by delegating to a JS trampoline function
/// `(cbId: number, payload: { kind, ... }) => unknown`.
pub struct JsCallbackResolver {
    trampoline: Option<Function>,
    progress_cb: Option<Function>,
    /// Serialized node list for the current `pageBreakBefore` pass: `(pass, nodes)`.
    page_break_nodes: RefCell<Option<(usize, JsValue)>>,
}

impl JsCallbackResolver {
    pub fn new(trampoline: Option<Function>, progress_cb: Option<Function>) -> Self {
        Self {
            trampoline,
            progress_cb,
            page_break_nodes: RefCell::new(None),
        }
    }

    fn call_raw(&self, cb_id: CallbackId, payload: &JsValue) -> Result<JsValue, PdfMakeError> {
        let Some(ref func) = self.trampoline else {
            return Ok(JsValue::UNDEFINED);
        };
        func.call2(&JsValue::NULL, &JsValue::from(cb_id.0), payload)
            .map_err(|e| PdfMakeError::Callback(format!("JS callback threw: {e:?}")))
    }

    fn call_trampoline<P: Serialize>(
        &self,
        cb_id: CallbackId,
        payload: &P,
    ) -> Result<JsValue, PdfMakeError> {
        if self.trampoline.is_none() {
            return Ok(JsValue::UNDEFINED);
        }
        let js_payload = to_js(payload)?;
        self.call_raw(cb_id, &js_payload)
    }

    fn content_result(res: JsValue, what: &str) -> Result<Option<ContentNode>, PdfMakeError> {
        if res.is_null() || res.is_undefined() {
            return Ok(None);
        }
        from_js(res)
            .map(Some)
            .map_err(|e| PdfMakeError::Callback(format!("invalid {what} return: {e}")))
    }
}

/// Converts a JS value into `T` through `serde_json::Value`: serde errors raised while
/// deserializing the model (e.g. by untagged enums trying variants) are then cheap Rust
/// errors instead of JS `Error` objects built by `serde-wasm-bindgen`.
pub(crate) fn from_js<T: serde::de::DeserializeOwned>(value: JsValue) -> Result<T, String> {
    let json: serde_json::Value =
        serde_wasm_bindgen::from_value(value).map_err(|e| e.to_string())?;
    serde_json::from_value(json).map_err(|e| e.to_string())
}

fn to_js<P: Serialize + ?Sized>(payload: &P) -> Result<JsValue, PdfMakeError> {
    payload
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| PdfMakeError::Callback(format!("failed to serialize payload: {e}")))
}

fn set(obj: &Object, key: &str, value: &JsValue) -> Result<(), PdfMakeError> {
    Reflect::set(obj, &JsValue::from_str(key), value)
        .map(|_| ())
        .map_err(|e| PdfMakeError::Callback(format!("failed to build payload: {e:?}")))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DynamicContentPayload {
    kind: &'static str,
    current_page: usize,
    page_count: usize,
    page_size: PageSize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackgroundPayload {
    kind: &'static str,
    current_page: usize,
    page_size: PageSize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TablePayload<'a> {
    kind: &'static str,
    index: usize,
    node: &'a TableNodeInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    col_index: Option<usize>,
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
                kind: "dynamic",
                current_page,
                page_count,
                page_size,
            },
        )?;
        Self::content_result(res, "header/footer")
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
                kind: "background",
                current_page,
                page_size,
            },
        )?;
        Self::content_result(res, "background")
    }

    fn should_break_before(
        &self,
        cb_id: CallbackId,
        ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError> {
        if self.trampoline.is_none() {
            return Ok(false);
        }
        // Serialize the node list once per layout pass; per-node calls only send the index.
        let nodes = {
            let mut cache = self.page_break_nodes.borrow_mut();
            match cache.as_ref() {
                Some((pass, nodes)) if *pass == ctx.pass => nodes.clone(),
                _ => {
                    let nodes = to_js(ctx.nodes)?;
                    *cache = Some((ctx.pass, nodes.clone()));
                    nodes
                }
            }
        };
        let payload = Object::new();
        set(&payload, "kind", &JsValue::from_str("pageBreak"))?;
        set(&payload, "index", &JsValue::from(ctx.index as u32))?;
        set(&payload, "nodes", &nodes)?;
        let res = self.call_raw(cb_id, &payload)?;
        Ok(res.is_truthy())
    }

    fn on_progress(&self, progress: f64) {
        if let Some(ref cb) = self.progress_cb {
            let _ = cb.call1(&JsValue::NULL, &JsValue::from(progress));
        }
    }

    fn resolve_table_number(
        &self,
        cb_id: CallbackId,
        index: usize,
        node: &TableNodeInfo,
        col_index: Option<usize>,
    ) -> Result<Option<f32>, PdfMakeError> {
        let res = self.call_trampoline(
            cb_id,
            &TablePayload {
                kind: "tableNumber",
                index,
                node,
                col_index,
            },
        )?;
        Ok(res.as_f64().map(|v| v as f32))
    }

    fn resolve_table_color(
        &self,
        cb_id: CallbackId,
        index: usize,
        node: &TableNodeInfo,
        col_index: Option<usize>,
    ) -> Result<Option<ColorSpec>, PdfMakeError> {
        let res = self.call_trampoline(
            cb_id,
            &TablePayload {
                kind: "tableColor",
                index,
                node,
                col_index,
            },
        )?;
        // A color string, or a pattern fill `[name, color]`.
        if let Some(s) = res.as_string() {
            return Ok(Some(ColorSpec::parse(&s)));
        }
        Ok(serde_wasm_bindgen::from_value(res).ok())
    }

    fn resolve_table_line_style(
        &self,
        cb_id: CallbackId,
        index: usize,
        node: &TableNodeInfo,
    ) -> Result<Option<LineStyle>, PdfMakeError> {
        let res = self.call_trampoline(
            cb_id,
            &TablePayload {
                kind: "tableLineStyle",
                index,
                node,
                col_index: None,
            },
        )?;
        // pdfmake reads `style && style.dash`: anything else draws a solid line.
        if res.is_null() || res.is_undefined() {
            return Ok(None);
        }
        Ok(from_js::<LineStyle>(res).ok())
    }
}

/// A JS object's entries in key order (`HashMap` would lose the font registration order).
pub(crate) struct OrderedMap<T>(pub Vec<(String, T)>);

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for OrderedMap<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: serde::Deserialize<'de>> serde::de::Visitor<'de> for Visitor<T> {
            type Value = OrderedMap<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(OrderedMap(entries))
            }
        }
        deserializer.deserialize_map(Visitor(std::marker::PhantomData))
    }
}
