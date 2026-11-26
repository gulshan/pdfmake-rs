pub mod callbacks;
pub mod encrypt;
pub mod fonts;
pub mod images;
pub mod layout;
pub mod model;
pub mod render;
pub mod standard_fonts;
pub mod table_layouts;
pub mod vfs;

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use callbacks::{
    CallbackResolver, NodeInfo, NoopCallbackResolver, PageBreakContext, StartPosition,
    TableNodeInfo,
};
pub use fonts::{FontFamily, FontMetrics, FontRegistry, FontSource, FontStyle};
pub use layout::{LayoutOptions, LayoutResult, PageItem};
pub use model::{
    Alignment, CallbackId, CallbackRef, Color, ContentInput, ContentNode, ContentObject, Dimension,
    DocumentDefinition, DocumentInfo, DynamicContent, ImageCover, ImageSource, InheritKeyword,
    Inheritable, InlineTableLayout, LayoutColor, LayoutNumber, ListSeparator, PageBreak,
    PageMargins, PageOrientation, PageSize, PdfPermissions, Style, TableDefinition, TableHeights,
    TableLayoutSpec, TableWidths, UnbreakableOverflowPolicy,
};
pub use standard_fonts::StandardFont;
pub use table_layouts::{builtin_table_layout, builtin_table_layouts, TableLayout};
pub use vfs::VirtualFileSystem;

/// Errors returned by `pdfmake-core`.
#[derive(Debug, Error)]
pub enum PdfMakeError {
    #[error("font family not found: {0}")]
    FontNotFound(String),
    #[error("virtual file system entry not found: {0}")]
    VfsFileNotFound(String),
    #[error("invalid font data: {0}")]
    InvalidFont(String),
    #[error("invalid document definition: {0}")]
    InvalidDocument(String),
    #[error("callback error: {0}")]
    Callback(String),
    #[error("render error: {0}")]
    Render(String),
    #[error("invalid image: {0}")]
    InvalidImage(String),
    #[error("encryption error: {0}")]
    Encryption(String),
    #[error("unbreakable block exceeds single page height")]
    UnbreakableOverflow,
}

impl PdfMakeError {
    /// Stable machine-readable code (`PdfMakeError.code` in JavaScript).
    pub fn code(&self) -> &'static str {
        match self {
            Self::FontNotFound(_) => "FONT_NOT_FOUND",
            Self::VfsFileNotFound(_) => "FILE_NOT_FOUND",
            Self::InvalidFont(_) => "INVALID_FONT",
            Self::InvalidDocument(_) => "INVALID_DOCUMENT",
            Self::Callback(_) => "CALLBACK_ERROR",
            Self::Render(_) => "RENDER_ERROR",
            Self::InvalidImage(_) => "INVALID_IMAGE",
            Self::Encryption(_) => "ENCRYPTION_ERROR",
            Self::UnbreakableOverflow => "UNBREAKABLE_OVERFLOW",
        }
    }
}

/// Options passed to `PdfMake::create_pdf`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePdfOptions {
    /// Adds a `/OpenAction` that opens the print dialog (pdfmake `print()`).
    #[serde(default)]
    pub open_action_as_print: bool,
    /// Per-call named table layouts (JS `tableLayouts`); looked up before registered layouts.
    #[serde(default)]
    pub table_layouts: HashMap<String, InlineTableLayout>,
}

/// Generated PDF output artifact.
#[derive(Debug, Clone)]
pub struct OutputDocument {
    bytes: Vec<u8>,
    page_count: usize,
}

impl OutputDocument {
    /// Returns the raw PDF bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consumes the output document and returns the raw PDF bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Returns the number of generated pages.
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// Encodes the PDF bytes as standard base64.
    pub fn to_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }

    /// Writes the PDF bytes to a file on disk.
    #[cfg(feature = "std")]
    pub fn write_to_file(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()> {
        std::fs::write(path, &self.bytes)
    }
}

/// Main pure-Rust PDF generator.
pub struct PdfMake {
    vfs: VirtualFileSystem,
    fonts: FontRegistry,
    table_layouts: HashMap<String, Arc<dyn TableLayout>>,
}

impl Default for PdfMake {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfMake {
    /// Creates a new `PdfMake` instance with built-in table layouts.
    pub fn new() -> Self {
        Self {
            vfs: VirtualFileSystem::new(),
            fonts: FontRegistry::new(),
            table_layouts: builtin_table_layouts(),
        }
    }

    /// Returns a reference to the virtual file system.
    pub fn vfs(&self) -> &VirtualFileSystem {
        &self.vfs
    }

    /// Returns a mutable reference to the virtual file system.
    pub fn vfs_mut(&mut self) -> &mut VirtualFileSystem {
        &mut self.vfs
    }

    /// Inserts a file into the virtual file system.
    pub fn add_vfs_file(&mut self, name: impl Into<String>, bytes: Vec<u8>) {
        self.vfs.insert(name, bytes);
    }

    /// Adds or merges font families into the font registry (see [`FontRegistry::add_fonts`]).
    pub fn add_fonts(&mut self, fonts: impl IntoIterator<Item = (String, FontFamily)>) {
        self.fonts.add_fonts(fonts);
    }

    /// Replaces all registered font families.
    pub fn set_fonts(&mut self, fonts: impl IntoIterator<Item = (String, FontFamily)>) {
        self.fonts.set_fonts(fonts);
    }

    /// Clears all registered font families.
    pub fn clear_fonts(&mut self) {
        self.fonts.clear();
    }

    /// Returns a reference to the font registry.
    pub fn fonts(&self) -> &FontRegistry {
        &self.fonts
    }

    /// Registers a custom table layout.
    pub fn add_table_layout(&mut self, name: impl Into<String>, layout: Arc<dyn TableLayout>) {
        self.table_layouts.insert(name.into(), layout);
    }

    /// Replaces all table layouts.
    pub fn set_table_layouts(&mut self, layouts: HashMap<String, Arc<dyn TableLayout>>) {
        self.table_layouts = layouts;
    }

    /// Clears all table layouts.
    pub fn clear_table_layouts(&mut self) {
        self.table_layouts.clear();
    }

    /// Returns a registered table layout by name.
    pub fn table_layout(&self, name: &str) -> Option<&Arc<dyn TableLayout>> {
        self.table_layouts.get(name)
    }

    /// Generates a PDF document synchronously.
    pub fn create_pdf(
        &self,
        doc_def: &DocumentDefinition,
        options: &CreatePdfOptions,
        callbacks: &dyn CallbackResolver,
    ) -> Result<OutputDocument, PdfMakeError> {
        let layout_opts = LayoutOptions {
            table_layouts: Some(&self.table_layouts),
            custom_table_layouts: Some(&options.table_layouts),
            callbacks,
        };
        let laid_out = layout::layout_document_with(doc_def, &self.fonts, &self.vfs, &layout_opts)?;
        let page_count = laid_out.pages.len();
        let mut bytes = render::render_pdf(
            doc_def,
            &laid_out,
            &self.fonts,
            &self.vfs,
            options,
            callbacks,
        )?;
        if let Some(settings) = encrypt::EncryptionSettings::from_document(
            doc_def.user_password.as_deref(),
            doc_def.owner_password.as_deref(),
            doc_def.permissions.as_ref(),
        ) {
            bytes = encrypt::encrypt_pdf(&bytes, &settings)?;
        }
        Ok(OutputDocument { bytes, page_count })
    }
}
