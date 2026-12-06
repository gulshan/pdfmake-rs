pub mod canvas;
mod columns;
mod document;
mod engine;
mod font_cache;
mod list;
mod measure;
mod media;
mod node;
mod page;
mod references;
pub mod shaping;
mod style;
mod table;
mod text;

pub use canvas::{Fill, Paint, PathOp, PositionedVector};
pub use page::{
    LaidOutPage, LinkArea, NamedDestination, OutlineEntry, PageItem, PageRef, PositionedAttachment,
    PositionedEllipse, PositionedImage, PositionedLine, PositionedRect, PositionedSpan,
    PositionedWatermark,
};
pub use style::ResolvedStyle;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::callbacks::{CallbackResolver, NodeInfo, NoopCallbackResolver, PageBreakContext};
use crate::fonts::FontRegistry;
use crate::images::{ImageData, ImageStore};
use crate::model::{CallbackId, DocumentDefinition, InlineTableLayout, PageBreakBefore};
use crate::table_layouts::TableLayout;
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

use document::{add_dynamic_content, build_node_infos, layout_body, resolve_page_refs};
use style::base_style;

type SharedImages = Rc<RefCell<ImageStore>>;

/// Upper bound on `pageBreakBefore` re-layout passes (each `true` answer triggers one).
const MAX_PAGE_BREAK_PASSES: usize = 256;

/// Complete laid-out document.
#[derive(Debug, Clone)]
pub struct LayoutResult {
    pub pages: Vec<LaidOutPage>,
    /// Linear node list of the final layout pass (as seen by `pageBreakBefore`).
    pub nodes: Vec<NodeInfo>,
    /// Decoded images referenced by `PageItem::Image`.
    pub images: Vec<Arc<ImageData>>,
}

/// Inputs to layout beyond the document itself.
#[derive(Clone, Copy)]
pub struct LayoutOptions<'a> {
    /// Registered native table layouts (looked up by name after `custom_table_layouts`).
    pub table_layouts: Option<&'a HashMap<String, Arc<dyn TableLayout>>>,
    /// Per-call named layouts (e.g. JS `tableLayouts`), possibly containing callbacks.
    pub custom_table_layouts: Option<&'a HashMap<String, InlineTableLayout>>,
    pub callbacks: &'a dyn CallbackResolver,
}

impl Default for LayoutOptions<'_> {
    fn default() -> Self {
        Self {
            table_layouts: None,
            custom_table_layouts: None,
            callbacks: &NoopCallbackResolver,
        }
    }
}

/// Performs layout with default options (built-in table layouts, no callbacks).
pub fn layout_document(
    doc: &DocumentDefinition,
    fonts: &FontRegistry,
    vfs: &VirtualFileSystem,
) -> Result<LayoutResult, PdfMakeError> {
    layout_document_with(doc, fonts, vfs, &LayoutOptions::default())
}

/// Performs layout of a `DocumentDefinition` (sections, text, columns, lists, tables,
/// `unbreakable`, `pageBreakBefore`, headers/footers/backgrounds).
pub fn layout_document_with<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: &LayoutOptions<'a>,
) -> Result<LayoutResult, PdfMakeError> {
    let prepared = references::prepare(doc)?;
    let doc: &DocumentDefinition = &prepared;
    let base = base_style(doc, fonts);
    let mut forced: HashSet<usize> = HashSet::new();
    let mut pass = 0usize;
    let images: SharedImages = Rc::default();

    loop {
        let (pages, records, sections) =
            layout_body(doc, fonts, vfs, *opts, &forced, &base, &images)?;
        let nodes = build_node_infos(&pages, &records);

        if let (Some(pbb), true) = (&doc.page_break_before, pass < MAX_PAGE_BREAK_PASSES) {
            let mut trigger = None;
            for (index, rec) in records.iter().enumerate() {
                if rec.has_explicit_break || forced.contains(&rec.key) {
                    continue;
                }
                let ctx = PageBreakContext {
                    index,
                    nodes: &nodes,
                    pass,
                };
                let brk = match pbb {
                    PageBreakBefore::Callback(cb) => opts
                        .callbacks
                        .should_break_before(CallbackId(cb.cb_id), &ctx)?,
                    PageBreakBefore::Fn(f) => f(&ctx),
                };
                if brk {
                    trigger = Some(rec.key);
                    break;
                }
            }
            if let Some(key) = trigger {
                forced.insert(key);
                pass += 1;
                continue;
            }
        }

        let mut pages = pages;
        // pdfmake: a reference shows the page of the referenced node's first line.
        let mut first_page: HashMap<&str, usize> = HashMap::new();
        for (i, page) in pages.iter().enumerate() {
            for d in page.destinations() {
                first_page.entry(d.name.as_str()).or_insert(i + 1);
            }
        }
        let first_page: HashMap<String, usize> = first_page
            .into_iter()
            .map(|(name, page)| (name.to_string(), page))
            .collect();
        add_dynamic_content(
            doc, fonts, vfs, *opts, &base, &images, &sections, &mut pages,
        )?;
        resolve_page_refs(&mut pages, &first_page, fonts, vfs, *opts)?;
        let images = std::mem::take(&mut images.borrow_mut().images);
        return Ok(LayoutResult {
            pages,
            nodes,
            images,
        });
    }
}
