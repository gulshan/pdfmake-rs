mod bridge;

use js_sys::{Function, Uint8Array};
use pdfmake_core::{CreatePdfOptions, DocumentDefinition, FontFamily, OutputDocument, PdfMake};
use wasm_bindgen::prelude::*;

use crate::bridge::JsCallbackResolver;

/// A JS `Error` with a `code` property (see `PdfMakeError::code`).
fn js_error(code: &str, message: impl std::fmt::Display) -> JsValue {
    let error = js_sys::Error::new(&message.to_string());
    let _ = js_sys::Reflect::set(&error, &JsValue::from_str("code"), &JsValue::from_str(code));
    error.into()
}

/// Reads a JS `DocumentDefinition` (through `serde_json::Value`: serde errors are then cheap
/// Rust errors instead of JS `Error` objects). An invalid document throws an
/// `INVALID_DOCUMENT` error with a `path` property (`content[2].colour`).
fn parse_document(doc_def_js: JsValue) -> Result<DocumentDefinition, JsValue> {
    let invalid = |message: String, path: &str| {
        let error = js_error("INVALID_DOCUMENT", message);
        if !path.is_empty() {
            let _ =
                js_sys::Reflect::set(&error, &JsValue::from_str("path"), &JsValue::from_str(path));
        }
        error
    };
    let json: serde_json::Value = serde_wasm_bindgen::from_value(doc_def_js)
        .map_err(|e| invalid(format!("invalid document definition: {e}"), ""))?;
    pdfmake_core::parse_document(json)
        .map_err(|e| invalid(format!("invalid document definition: {e}"), &e.path))
}

/// A document definition read by [`parse_document_js`], ready for `createPdf`.
#[wasm_bindgen]
pub struct WasmDocument {
    inner: DocumentDefinition,
}

/// Reads (and checks) a JS `DocumentDefinition`, before its resources are loaded.
#[wasm_bindgen(js_name = parseDocument)]
pub fn parse_document_js(doc_def_js: JsValue) -> Result<WasmDocument, JsValue> {
    parse_document(doc_def_js).map(|inner| WasmDocument { inner })
}

/// Generated PDF output exposed to JavaScript.
#[wasm_bindgen]
pub struct WasmOutputDocument {
    inner: OutputDocument,
}

#[wasm_bindgen]
impl WasmOutputDocument {
    /// Returns the generated PDF as a `Uint8Array`.
    #[wasm_bindgen]
    pub fn bytes(&self) -> Uint8Array {
        Uint8Array::from(self.inner.as_bytes())
    }

    /// Returns the total number of pages in the generated PDF.
    #[wasm_bindgen(getter, js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.inner.page_count()
    }

    /// Returns the generated PDF encoded as a base64 string.
    #[wasm_bindgen(js_name = toBase64)]
    pub fn to_base64(&self) -> String {
        self.inner.to_base64()
    }
}

/// WebAssembly facade over `pdfmake_core::PdfMake`.
#[wasm_bindgen]
pub struct WasmPdfMake {
    core: PdfMake,
}

impl Default for WasmPdfMake {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WasmPdfMake {
    /// Creates a new `WasmPdfMake` instance.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            core: PdfMake::new(),
        }
    }

    /// Inserts a binary file (font or image) into the virtual file system.
    #[wasm_bindgen(js_name = addVfsFile)]
    pub fn add_vfs_file(&mut self, name: &str, bytes: &[u8]) {
        self.core.add_vfs_file(name, bytes.to_vec());
    }

    /// Returns `true` if a file exists in the virtual file system.
    #[wasm_bindgen(js_name = hasVfsFile)]
    pub fn has_vfs_file(&self, name: &str) -> bool {
        self.core.vfs().contains(name)
    }

    /// Removes a file from the virtual file system; returns `true` if it existed.
    #[wasm_bindgen(js_name = removeVfsFile)]
    pub fn remove_vfs_file(&mut self, name: &str) -> bool {
        self.core.vfs_mut().remove(name).is_some()
    }

    /// Clears all entries in the virtual file system.
    #[wasm_bindgen(js_name = clearVfs)]
    pub fn clear_vfs(&mut self) {
        self.core.vfs_mut().clear();
    }

    /// Adds or merges font family definitions.
    #[wasm_bindgen(js_name = addFonts)]
    pub fn add_fonts(&mut self, fonts_js: JsValue) -> Result<(), JsValue> {
        let fonts: bridge::OrderedMap<FontFamily> = serde_wasm_bindgen::from_value(fonts_js)
            .map_err(|e| js_error("INVALID_ARGUMENT", format!("invalid fonts map: {e}")))?;
        self.core.add_fonts(fonts.0);
        Ok(())
    }

    /// Replaces all font family definitions.
    #[wasm_bindgen(js_name = setFonts)]
    pub fn set_fonts(&mut self, fonts_js: JsValue) -> Result<(), JsValue> {
        let fonts: bridge::OrderedMap<FontFamily> = serde_wasm_bindgen::from_value(fonts_js)
            .map_err(|e| js_error("INVALID_ARGUMENT", format!("invalid fonts map: {e}")))?;
        self.core.set_fonts(fonts.0);
        Ok(())
    }

    /// Clears all registered font families.
    #[wasm_bindgen(js_name = clearFonts)]
    pub fn clear_fonts(&mut self) {
        self.core.clear_fonts();
    }

    /// Generates a PDF document from a document read by `parseDocument`.
    #[wasm_bindgen(js_name = createPdf)]
    pub fn create_pdf(
        &self,
        doc: &WasmDocument,
        options_js: JsValue,
        trampoline: Option<Function>,
        progress_cb: Option<Function>,
    ) -> Result<WasmOutputDocument, JsValue> {
        let options: CreatePdfOptions = if options_js.is_undefined() || options_js.is_null() {
            CreatePdfOptions::default()
        } else {
            serde_wasm_bindgen::from_value(options_js)
                .map_err(|e| js_error("INVALID_ARGUMENT", format!("invalid options: {e}")))?
        };
        let resolver = JsCallbackResolver::new(trampoline, progress_cb);
        let out = self
            .core
            .create_pdf(&doc.inner, &options, &resolver)
            .map_err(|e| js_error(e.code(), &e))?;
        Ok(WasmOutputDocument { inner: out })
    }
}
