pub mod shaping;
mod table;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::callbacks::{
    CallbackResolver, NodeInfo, NoopCallbackResolver, PageBreakContext, StartPosition,
};
use crate::fonts::{FontMetrics, FontRegistry, FontStyle};
use crate::images::{decode_image, parse_svg, resolve_image_bytes, ImageData, ImageStore};
use crate::layout::shaping::{shape_text, wrap_text_uax14, ShapedGlyph};
use crate::layout::table::TableCtx;
use crate::model::{
    Alignment, CallbackId, Color, ContentInput, ContentNode, ContentObject, Dimension,
    DocumentDefinition, DynamicContent, ImageSource, InlineTableLayout, PageBreak, PageMargins,
    PageOrientation, PageSize, Style, StyleRef, UnbreakableOverflowPolicy,
};

type SharedImages = Rc<RefCell<ImageStore>>;
use crate::table_layouts::TableLayout;
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// Upper bound on `pageBreakBefore` re-layout passes (each `true` answer triggers one).
const MAX_PAGE_BREAK_PASSES: usize = 256;
/// Horizontal indent used for list items.
const LIST_INDENT: f32 = 18.0;

/// Resolved style properties for a text run or block.
#[derive(Debug, Clone)]
pub struct ResolvedStyle {
    pub font: String,
    pub font_size: f32,
    pub bold: bool,
    pub italics: bool,
    pub color: Color,
    pub background: Option<Color>,
    pub alignment: Alignment,
    pub line_height: f32,
    pub character_spacing: f32,
    pub decoration: Option<String>,
    pub margin: PageMargins,
}

const ZERO_MARGINS: PageMargins = PageMargins {
    left: 0.0,
    top: 0.0,
    right: 0.0,
    bottom: 0.0,
};

impl ResolvedStyle {
    pub fn font_style(&self) -> FontStyle {
        FontStyle::from_flags(self.bold, self.italics)
    }

    fn apply_style(&mut self, style: &Style) {
        if let Some(ref font) = style.font {
            self.font = font.clone();
        }
        if let Some(size) = style.font_size {
            self.font_size = size;
        }
        if let Some(bold) = style.bold {
            self.bold = bold;
        }
        if let Some(italics) = style.italics {
            self.italics = italics;
        }
        if let Some(ref color_str) = style.color {
            if let Some(c) = Color::parse(color_str) {
                self.color = c;
            }
        }
        if let Some(ref bg_str) = style.background {
            self.background = Color::parse(bg_str);
        }
        if let Some(alignment) = style.alignment {
            self.alignment = alignment;
        }
        if let Some(lh) = style.line_height {
            self.line_height = lh;
        }
        if let Some(cs) = style.character_spacing {
            self.character_spacing = cs;
        }
        if let Some(ref dec) = style.decoration {
            self.decoration = Some(dec.clone());
        }
        if let Some(ref m) = style.margin {
            self.margin = m.resolve();
        }
    }

    fn apply_object(&mut self, obj: &ContentObject, named_styles: Option<&HashMap<String, Style>>) {
        if let (Some(style_ref), Some(styles)) = (&obj.style, named_styles) {
            match style_ref {
                StyleRef::Single(name) => {
                    if let Some(s) = styles.get(name) {
                        self.apply_style(s);
                    }
                }
                StyleRef::Multiple(names) => {
                    for name in names {
                        if let Some(s) = styles.get(name) {
                            self.apply_style(s);
                        }
                    }
                }
            }
        }
        if let Some(ref font) = obj.font {
            self.font = font.clone();
        }
        if let Some(size) = obj.font_size {
            self.font_size = size;
        }
        if let Some(bold) = obj.bold {
            self.bold = bold;
        }
        if let Some(italics) = obj.italics {
            self.italics = italics;
        }
        if let Some(ref color_str) = obj.color {
            if let Some(c) = Color::parse(color_str) {
                self.color = c;
            }
        }
        if let Some(ref bg_str) = obj.background {
            self.background = Color::parse(bg_str);
        }
        if let Some(alignment) = obj.alignment {
            self.alignment = alignment;
        }
        if let Some(lh) = obj.line_height {
            self.line_height = lh;
        }
        if let Some(cs) = obj.character_spacing {
            self.character_spacing = cs;
        }
        if let Some(ref dec) = obj.decoration {
            self.decoration = Some(dec.clone());
        }
        if let Some(ref m) = obj.margin {
            self.margin = m.resolve();
        }
    }
}

/// A positioned, shaped text span on a page (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedSpan {
    pub x: f32,
    pub y_baseline: f32,
    pub width: f32,
    pub height: f32,
    pub ascender: f32,
    pub text: String,
    pub shaped: Vec<ShapedGlyph>,
    pub font_name: String,
    pub font_style: FontStyle,
    pub font_size: f32,
    pub color: Color,
    pub background: Option<Color>,
    pub decoration: Option<String>,
}

/// A stroked line segment (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedLine {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub width: f32,
    pub color: Color,
}

/// A filled rectangle; `y` is the top edge (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Color,
    pub opacity: f32,
}

/// A placed image/SVG; `y` is the top edge (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedImage {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Index into `LayoutResult::images`.
    pub image: usize,
    pub opacity: f32,
    /// Clip rectangle `[x, y, width, height]` (used by `cover`).
    pub clip: Option<[f32; 4]>,
}

/// A drawable item on a page; items are painted in order.
#[derive(Debug, Clone)]
pub enum PageItem {
    Text(PositionedSpan),
    Line(PositionedLine),
    Rect(PositionedRect),
    Image(PositionedImage),
}

/// A laid-out page ready for PDF rendering.
#[derive(Debug, Clone)]
pub struct LaidOutPage {
    pub size: PageSize,
    pub margins: PageMargins,
    /// Index of the section this page belongs to (0 when `sections` is unused).
    pub section: usize,
    pub items: Vec<PageItem>,
    /// Y where body flow starts on this page (below repeated table headers).
    pub(crate) flow_top: f32,
}

impl LaidOutPage {
    fn new(size: PageSize, margins: PageMargins, section: usize) -> Self {
        Self {
            size,
            margins,
            section,
            items: Vec::new(),
            flow_top: margins.top,
        }
    }

    pub fn spans(&self) -> impl Iterator<Item = &PositionedSpan> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Text(s) => Some(s),
            _ => None,
        })
    }

    pub fn lines(&self) -> impl Iterator<Item = &PositionedLine> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Line(l) => Some(l),
            _ => None,
        })
    }

    pub fn rects(&self) -> impl Iterator<Item = &PositionedRect> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Rect(r) => Some(r),
            _ => None,
        })
    }

    pub fn images(&self) -> impl Iterator<Item = &PositionedImage> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Image(img) => Some(img),
            _ => None,
        })
    }
}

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
    let base = base_style(doc, fonts);
    let mut forced: HashSet<usize> = HashSet::new();
    let mut pass = 0usize;
    let images: SharedImages = Rc::default();

    loop {
        let (pages, records) = layout_body(doc, fonts, vfs, *opts, &forced, &base, &images)?;
        let nodes = build_node_infos(&pages, &records);

        if let (Some(cb), true) = (doc.page_break_before, pass < MAX_PAGE_BREAK_PASSES) {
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
                if opts
                    .callbacks
                    .should_break_before(CallbackId(cb.cb_id), &ctx)?
                {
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
        add_dynamic_content(doc, fonts, vfs, *opts, &base, &images, &mut pages)?;
        let images = std::mem::take(&mut images.borrow_mut().images);
        return Ok(LayoutResult {
            pages,
            nodes,
            images,
        });
    }
}

fn base_style(doc: &DocumentDefinition, fonts: &FontRegistry) -> ResolvedStyle {
    let default_font = fonts.default_family_name().unwrap_or("Roboto").to_string();
    let mut base = ResolvedStyle {
        font: default_font,
        font_size: 12.0,
        bold: false,
        italics: false,
        color: Color::BLACK,
        background: None,
        alignment: Alignment::Left,
        line_height: 1.0,
        character_spacing: 0.0,
        decoration: None,
        margin: ZERO_MARGINS,
    };
    if let Some(ref ds) = doc.default_style {
        base.apply_style(ds);
    }
    base
}

fn layout_body<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    forced: &HashSet<usize>,
    base: &ResolvedStyle,
    images: &SharedImages,
) -> Result<(Vec<LaidOutPage>, Vec<NodeRecord>), PdfMakeError> {
    let default_orientation = doc.page_orientation.unwrap_or(PageOrientation::Portrait);
    let default_page_size = doc
        .page_size
        .as_ref()
        .map(|s| s.resolve(default_orientation))
        .unwrap_or_else(|| PageSize::a4().oriented(default_orientation));
    let default_margins = doc
        .page_margins
        .as_ref()
        .map(|m| m.resolve())
        .unwrap_or_default();

    let mut engine = LayoutEngine::new(
        fonts,
        vfs,
        doc.styles.as_ref(),
        doc.unbreakable_overflow.unwrap_or_default(),
        opts,
        default_page_size,
        default_margins,
    );
    engine.track = true;
    engine.forced = forced.clone();
    engine.images = images.clone();
    engine.doc_images = doc.images.as_ref();

    if let Some(sections) = doc.sections.as_ref().filter(|s| !s.is_empty()) {
        for (idx, section) in sections.iter().enumerate() {
            let orient = section
                .page_orientation
                .or(doc.page_orientation)
                .unwrap_or(PageOrientation::Portrait);
            let size = section
                .page_size
                .as_ref()
                .or(doc.page_size.as_ref())
                .map(|s| s.resolve(orient))
                .unwrap_or_else(|| PageSize::a4().oriented(orient));
            let margins = section
                .page_margins
                .as_ref()
                .or(doc.page_margins.as_ref())
                .map(|m| m.resolve())
                .unwrap_or_default();

            engine.set_geometry(size, margins);
            engine.section = idx;
            if idx == 0 {
                engine.pages.push(LaidOutPage::new(size, margins, idx));
                engine.current_page = 0;
                engine.cursor_y = margins.top;
            } else {
                // Always start a fresh page for a new section.
                engine.current_page = engine.pages.len() - 1;
                engine.new_page()?;
            }
            engine.layout_content_input(&section.content, base)?;
        }
    } else {
        engine
            .pages
            .push(LaidOutPage::new(default_page_size, default_margins, 0));
        engine.layout_content_input(&doc.content, base)?;
    }

    Ok((engine.pages, engine.records))
}

fn build_node_infos(pages: &[LaidOutPage], records: &[NodeRecord]) -> Vec<NodeInfo> {
    records
        .iter()
        .map(|rec| {
            let mut info = rec.info.clone();
            info.page_numbers = (rec.start_page..=rec.end_page).map(|p| p + 1).collect();
            info.pages = pages.len();
            info
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DynamicKind {
    Header,
    Footer,
    Background,
}

fn add_dynamic_content<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    base: &ResolvedStyle,
    images: &SharedImages,
    pages: &mut [LaidOutPage],
) -> Result<(), PdfMakeError> {
    let count = pages.len();
    for (i, page) in pages.iter_mut().enumerate() {
        let (size, margins, section) = (page.size, page.margins, page.section);
        let sec = doc.sections.as_ref().and_then(|s| s.get(section));
        let header = sec.and_then(|s| s.header.as_ref()).or(doc.header.as_ref());
        let footer = sec.and_then(|s| s.footer.as_ref()).or(doc.footer.as_ref());
        let background = sec
            .and_then(|s| s.background.as_ref())
            .or(doc.background.as_ref());

        let ctx = DynamicCtx {
            doc,
            fonts,
            vfs,
            opts,
            base,
            images,
            page_index: i,
            page_count: count,
            size,
            margins,
        };
        if let Some(bg) = background {
            let items = ctx.layout(bg, DynamicKind::Background, 0.0)?;
            page.items.splice(0..0, items);
        }
        if let Some(h) = header {
            let items = ctx.layout(h, DynamicKind::Header, 0.0)?;
            page.items.extend(items);
        }
        if let Some(f) = footer {
            let items = ctx.layout(f, DynamicKind::Footer, size.height - margins.bottom)?;
            page.items.extend(items);
        }
    }
    Ok(())
}

struct DynamicCtx<'a, 'b> {
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    base: &'b ResolvedStyle,
    images: &'b SharedImages,
    page_index: usize,
    page_count: usize,
    size: PageSize,
    margins: PageMargins,
}

impl<'a> DynamicCtx<'a, '_> {
    fn layout(
        &self,
        dc: &'a DynamicContent,
        kind: DynamicKind,
        y: f32,
    ) -> Result<Vec<PageItem>, PdfMakeError> {
        match dc {
            DynamicContent::Static(input) => self.layout_fixed(&input.as_slice(), y),
            DynamicContent::Callback(cb) => {
                let id = CallbackId(cb.cb_id);
                let node = if kind == DynamicKind::Background {
                    self.opts
                        .callbacks
                        .resolve_background(id, self.page_index + 1, self.size)?
                } else {
                    self.opts.callbacks.resolve_dynamic_content(
                        id,
                        self.page_index + 1,
                        self.page_count,
                        self.size,
                    )?
                };
                match node {
                    Some(n) => self.layout_fixed(&[&n], y),
                    None => Ok(Vec::new()),
                }
            }
        }
    }

    /// Lays out nodes in a non-paginating area spanning the full page width at `y`.
    fn layout_fixed<'n>(
        &self,
        nodes: &[&'n ContentNode],
        y: f32,
    ) -> Result<Vec<PageItem>, PdfMakeError>
    where
        'a: 'n,
    {
        let mut engine: LayoutEngine<'n> = LayoutEngine::new(
            self.fonts,
            self.vfs,
            self.doc.styles.as_ref(),
            UnbreakableOverflowPolicy::AllowBreak,
            self.opts,
            self.size,
            self.margins,
        );
        engine.fixed_area = true;
        engine.images = self.images.clone();
        engine.doc_images = self.doc.images.as_ref();
        engine.area_left = 0.0;
        engine.area_width = self.size.width.max(1.0);
        engine
            .pages
            .push(LaidOutPage::new(self.size, self.margins, 0));
        engine.cursor_y = y;
        for node in nodes {
            engine.layout_node(node, self.base)?;
        }
        Ok(std::mem::take(&mut engine.pages[0].items))
    }
}

/// Node bookkeeping for `pageBreakBefore`.
struct NodeRecord {
    key: usize,
    info: NodeInfo,
    start_page: usize,
    end_page: usize,
    has_explicit_break: bool,
}

/// Rollback point for unbreakable blocks and table rows.
struct Snapshot {
    pages_len: usize,
    current_page: usize,
    /// Item counts of pages `current_page..` at snapshot time.
    item_lens: Vec<usize>,
    cursor_y: f32,
    records_len: usize,
}

struct LayoutEngine<'a> {
    page_size: PageSize,
    margins: PageMargins,
    section: usize,
    area_left: f32,
    area_width: f32,
    pages: Vec<LaidOutPage>,
    current_page: usize,
    cursor_y: f32,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    named_styles: Option<&'a HashMap<String, Style>>,
    overflow_policy: UnbreakableOverflowPolicy,
    opts: LayoutOptions<'a>,
    /// Node keys that get a forced page break (from `pageBreakBefore`).
    forced: HashSet<usize>,
    /// Whether to record nodes for `pageBreakBefore`.
    track: bool,
    records: Vec<NodeRecord>,
    record_index: HashMap<usize, usize>,
    /// Header/footer/background mode: never paginate.
    fixed_area: bool,
    /// Tables currently being laid out whose header rows repeat on new pages.
    table_stack: Vec<Rc<TableCtx<'a>>>,
    repeating_headers: bool,
    /// Decoded images shared across engines and layout passes.
    images: SharedImages,
    /// Document-level `images` dictionary.
    doc_images: Option<&'a HashMap<String, ImageSource>>,
}

impl<'a> LayoutEngine<'a> {
    fn new(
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
        };
        engine.set_geometry(page_size, margins);
        engine
    }

    fn set_geometry(&mut self, size: PageSize, margins: PageMargins) {
        self.page_size = size;
        self.margins = margins;
        self.area_left = margins.left;
        self.area_width = (size.width - margins.left - margins.right).max(1.0);
    }

    fn layout_content_input(
        &mut self,
        input: &'a ContentInput,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        for node in input.as_slice() {
            self.layout_node(node, style)?;
        }
        Ok(())
    }

    fn new_page(&mut self) -> Result<(), PdfMakeError> {
        if self.fixed_area {
            return Ok(());
        }
        if self.current_page + 1 < self.pages.len() {
            self.current_page += 1;
            self.cursor_y = self.pages[self.current_page].flow_top;
            return Ok(());
        }
        self.pages
            .push(LaidOutPage::new(self.page_size, self.margins, self.section));
        self.current_page = self.pages.len() - 1;
        self.cursor_y = self.margins.top;
        if !self.table_stack.is_empty() && !self.repeating_headers {
            self.repeat_table_headers()?;
        }
        Ok(())
    }

    fn max_y(&self) -> f32 {
        if self.fixed_area {
            f32::INFINITY
        } else {
            self.page_size.height - self.margins.bottom
        }
    }

    fn page_bottom(&self, page: usize) -> f32 {
        let p = &self.pages[page];
        p.size.height - p.margins.bottom
    }

    fn at_flow_top(&self) -> bool {
        (self.cursor_y - self.pages[self.current_page].flow_top).abs() < 0.5
    }

    /// Breaks to a new page if `h` does not fit (unless already at the top of a page).
    fn ensure_space(&mut self, h: f32) -> Result<(), PdfMakeError> {
        if self.cursor_y + h > self.max_y() && !self.at_flow_top() {
            self.new_page()?;
        }
        Ok(())
    }

    fn push_item(&mut self, item: PageItem) {
        let cp = self.current_page;
        self.pages[cp].items.push(item);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            pages_len: self.pages.len(),
            current_page: self.current_page,
            item_lens: self.pages[self.current_page..]
                .iter()
                .map(|p| p.items.len())
                .collect(),
            cursor_y: self.cursor_y,
            records_len: self.records.len(),
        }
    }

    fn restore(&mut self, snap: &Snapshot) {
        self.pages.truncate(snap.pages_len);
        for (i, len) in snap.item_lens.iter().enumerate() {
            if let Some(page) = self.pages.get_mut(snap.current_page + i) {
                page.items.truncate(*len);
            }
        }
        self.current_page = snap.current_page;
        self.cursor_y = snap.cursor_y;
        for rec in self
            .records
            .drain(snap.records_len.min(self.records.len())..)
        {
            self.record_index.remove(&rec.key);
        }
    }

    fn begin_record(&mut self, key: usize, node: &ContentNode) -> Option<usize> {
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
                id: obj.and_then(|o| o.id.clone()),
                headline_level: obj.and_then(|o| o.headline_level),
                text: flatten_text(node),
                style: obj.and_then(|o| o.style.clone()),
                page_break: obj.and_then(|o| o.page_break),
                page_orientation: obj.and_then(|o| o.page_orientation),
                node_type: node_type(node),
                page_numbers: Vec::new(),
                pages: 0,
                start_position: self.start_position(),
            },
            start_page: self.current_page,
            end_page: self.current_page,
            has_explicit_break: obj.is_some_and(|o| o.page_break.is_some()),
        });
        self.record_index.insert(key, idx);
        Some(idx)
    }

    fn start_position(&self) -> StartPosition {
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

    fn restart_record(&mut self, idx: Option<usize>) {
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

    fn end_record(&mut self, idx: Option<usize>) {
        if let Some(i) = idx {
            let page = self.current_page;
            if let Some(rec) = self.records.get_mut(i) {
                rec.end_page = rec.end_page.max(page);
            }
        }
    }

    fn layout_node(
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
                if obj.page_break == Some(PageBreak::Before) || self.forced.contains(&key) {
                    self.new_page()?;
                }
                let rec = self.begin_record(key, node);
                if obj.unbreakable == Some(true) {
                    self.layout_unbreakable(obj, parent_style, rec)?;
                } else {
                    self.layout_object_inner(obj, parent_style)?;
                }
                self.end_record(rec);
                if obj.page_break == Some(PageBreak::After) {
                    self.new_page()?;
                }
                Ok(())
            }
        }
    }

    fn layout_unbreakable(
        &mut self,
        obj: &'a ContentObject,
        parent_style: &ResolvedStyle,
        rec: Option<usize>,
    ) -> Result<(), PdfMakeError> {
        let snap = self.snapshot();
        let start_page = self.current_page;
        let was_at_top = self.at_flow_top();

        self.layout_object_inner(obj, parent_style)?;

        if self.current_page > start_page {
            if !was_at_top {
                // Roll back and retry on a fresh page.
                self.restore(&snap);
                self.new_page()?;
                self.restart_record(rec);
                let fresh_page = self.current_page;
                self.layout_object_inner(obj, parent_style)?;
                if self.current_page <= fresh_page {
                    return Ok(());
                }
            }
            if self.overflow_policy == UnbreakableOverflowPolicy::Error {
                return Err(PdfMakeError::InvalidDocument(
                    "unbreakable block exceeds single page height".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn layout_object_inner(
        &mut self,
        obj: &'a ContentObject,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let mut style = parent_style.clone();
        style.margin = ZERO_MARGINS;
        style.apply_object(obj, self.named_styles);

        self.cursor_y += style.margin.top;

        let saved_left = self.area_left;
        let saved_width = self.area_width;
        self.area_left += style.margin.left;
        self.area_width = (self.area_width - style.margin.left - style.margin.right).max(1.0);

        if let Some(ref text_node) = obj.text {
            self.layout_text_node(text_node, &style)?;
        } else if let Some(ref stack) = obj.stack {
            for child in stack {
                self.layout_node(child, &style)?;
            }
        } else if let Some(ref cols) = obj.columns {
            self.layout_columns(cols, obj.column_gap.unwrap_or(0.0), &style)?;
        } else if let Some(ref items) = obj.ul {
            self.layout_unordered_list(
                items,
                obj.list_type.as_deref(),
                obj.marker_color.as_deref(),
                &style,
            )?;
        } else if let Some(ref items) = obj.ol {
            self.layout_ordered_list(
                items,
                obj.list_type.as_deref(),
                obj.start.unwrap_or(1),
                obj.reversed.unwrap_or(false),
                obj.marker_color.as_deref(),
                &style,
            )?;
        } else if let Some(ref table) = obj.table {
            self.layout_table(table, obj.layout.as_ref(), &style)?;
        } else if obj.image.is_some() || obj.svg.is_some() {
            self.layout_image(obj, &style)?;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        self.cursor_y += style.margin.bottom;
        Ok(())
    }

    fn layout_columns(
        &mut self,
        cols: &'a [ContentNode],
        gap: f32,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if cols.is_empty() {
            return Ok(());
        }

        let total_gaps = gap * (cols.len().saturating_sub(1) as f32);
        let avail = (self.area_width - total_gaps).max(1.0);
        let widths = self.resolve_column_widths(cols, avail, style)?;

        let start_page = self.current_page;
        let start_y = self.cursor_y;
        let saved_left = self.area_left;
        let saved_width = self.area_width;

        let mut max_page = start_page;
        let mut max_y = start_y;
        let mut col_x = saved_left;

        for (col_node, col_w) in cols.iter().zip(widths.iter().copied()) {
            self.current_page = start_page;
            self.cursor_y = start_y;
            self.area_left = col_x;
            self.area_width = col_w.max(1.0);

            self.layout_node(col_node, style)?;

            if self.current_page > max_page
                || (self.current_page == max_page && self.cursor_y > max_y)
            {
                max_page = self.current_page;
                max_y = self.cursor_y;
            }
            col_x += col_w + gap;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        self.current_page = max_page;
        self.cursor_y = max_y;
        Ok(())
    }

    fn resolve_column_widths(
        &self,
        cols: &'a [ContentNode],
        avail: f32,
        style: &ResolvedStyle,
    ) -> Result<Vec<f32>, PdfMakeError> {
        let mut resolved = vec![None; cols.len()];
        let mut star_count = 0usize;
        let mut used = 0.0f32;

        for (i, col) in cols.iter().enumerate() {
            let width_spec = match col {
                ContentNode::Object(obj) => obj.width.as_ref(),
                _ => None,
            };
            match width_spec {
                Some(Dimension::Fixed(w)) => {
                    resolved[i] = Some(*w);
                    used += *w;
                }
                Some(Dimension::Keyword(k)) if k == "auto" => {
                    let intrinsic = self.measure_min_max(col, style)?.1;
                    resolved[i] = Some(intrinsic);
                    used += intrinsic;
                }
                Some(Dimension::Keyword(k)) if k.ends_with('%') => {
                    let pct = k.trim_end_matches('%').parse::<f32>().unwrap_or(0.0);
                    let w = avail * (pct / 100.0);
                    resolved[i] = Some(w);
                    used += w;
                }
                _ => {
                    star_count += 1;
                }
            }
        }

        let star_w = if star_count > 0 {
            ((avail - used).max(0.0)) / (star_count as f32)
        } else {
            0.0
        };

        Ok(resolved.into_iter().map(|w| w.unwrap_or(star_w)).collect())
    }

    /// Returns the (minimum, maximum) intrinsic width of a node, including horizontal margins.
    fn measure_min_max(
        &self,
        node: &'a ContentNode,
        style: &ResolvedStyle,
    ) -> Result<(f32, f32), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.text_min_max(&[(s.clone(), style.clone())]),
            ContentNode::Number(n) => self.text_min_max(&[(n.to_string(), style.clone())]),
            ContentNode::Array(items) => {
                let mut out = (0.0f32, 0.0f32);
                for item in items {
                    let (mn, mx) = self.measure_min_max(item, style)?;
                    out = (out.0.max(mn), out.1.max(mx));
                }
                Ok(out)
            }
            ContentNode::Object(obj) => {
                let mut s = style.clone();
                s.margin = ZERO_MARGINS;
                s.apply_object(obj, self.named_styles);
                let horiz = s.margin.left + s.margin.right;
                if let Some(Dimension::Fixed(w)) = obj.width {
                    return Ok((w + horiz, w + horiz));
                }
                let (mn, mx) = if let Some(ref t) = obj.text {
                    let mut runs = Vec::new();
                    self.collect_inline_runs(t, &s, &mut runs);
                    self.text_min_max(&runs)?
                } else if let Some(ref stack) = obj.stack {
                    let mut out = (0.0f32, 0.0f32);
                    for child in stack {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0.max(a), out.1.max(b));
                    }
                    out
                } else if let Some(ref cols) = obj.columns {
                    let gap = obj.column_gap.unwrap_or(0.0) * cols.len().saturating_sub(1) as f32;
                    let mut out = (gap, gap);
                    for child in cols {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0 + a, out.1 + b);
                    }
                    out
                } else if let Some(items) = obj.ul.as_ref().or(obj.ol.as_ref()) {
                    let mut out = (0.0f32, 0.0f32);
                    for child in items {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0.max(a), out.1.max(b));
                    }
                    (out.0 + LIST_INDENT, out.1 + LIST_INDENT)
                } else if let Some(ref table) = obj.table {
                    self.measure_table(table, obj.layout.as_ref(), &s)?
                } else if obj.image.is_some() || obj.svg.is_some() {
                    let (_, data) = self.load_image(obj)?;
                    let w = image_box(obj, &data).0;
                    (w, w)
                } else {
                    (0.0, 0.0)
                };
                Ok((mn + horiz, mx + horiz))
            }
        }
    }

    /// Loads (or fetches from the shared cache) the image or SVG of an object node.
    fn load_image(&self, obj: &ContentObject) -> Result<(usize, Arc<ImageData>), PdfMakeError> {
        let mut store = self.images.borrow_mut();
        if let Some(ref src) = obj.image {
            // Key by the resolved source so aliases of the same image share one XObject.
            let key = self
                .doc_images
                .and_then(|m| m.get(src))
                .map_or(src.as_str(), ImageSource::url);
            store.get_or_load(key, || {
                let bytes = resolve_image_bytes(src, self.doc_images, self.vfs)?;
                decode_image(&bytes)
            })
        } else if let Some(ref markup) = obj.svg {
            store.get_or_load(&format!("svg:{markup}"), || parse_svg(markup))
        } else {
            Err(PdfMakeError::InvalidDocument("node has no image".into()))
        }
    }

    fn layout_image(
        &mut self,
        obj: &ContentObject,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let (image, data) = self.load_image(obj)?;
        let (w, h, draw, clip) = image_box(obj, &data);
        self.ensure_space(h)?;
        let x = match style.alignment {
            Alignment::Left | Alignment::Justify => self.area_left,
            Alignment::Center => self.area_left + ((self.area_width - w) * 0.5).max(0.0),
            Alignment::Right => self.area_left + (self.area_width - w).max(0.0),
        };
        let y = self.cursor_y;
        self.push_item(PageItem::Image(PositionedImage {
            x: x + draw[0],
            y: y + draw[1],
            width: draw[2],
            height: draw[3],
            image,
            opacity: obj.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
            clip: clip.then_some([x, y, w, h]),
        }));
        self.cursor_y += h;
        Ok(())
    }

    /// Min = widest word; max = widest explicit line of the concatenated runs.
    fn text_min_max(&self, runs: &[(String, ResolvedStyle)]) -> Result<(f32, f32), PdfMakeError> {
        let mut min_w = 0.0f32;
        let mut max_w = 0.0f32;
        let mut line_w = 0.0f32;
        for (text, style) in runs {
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    max_w = max_w.max(line_w);
                    line_w = 0.0;
                }
                if line.is_empty() {
                    continue;
                }
                line_w += self.measure_run(line, style)?.0;
                for word in line.split_whitespace() {
                    min_w = min_w.max(self.measure_run(word, style)?.0);
                }
            }
        }
        max_w = max_w.max(line_w);
        Ok((min_w, max_w.max(min_w)))
    }

    fn layout_unordered_list(
        &mut self,
        items: &'a [ContentNode],
        list_type: Option<&str>,
        marker_color: Option<&str>,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let bullet = match list_type.unwrap_or("disc") {
            "none" => "",
            "circle" => "o",
            "square" => "-",
            _ => "*",
        };
        let mut marker_style = style.clone();
        if let Some(mc) = marker_color.and_then(Color::parse) {
            marker_style.color = mc;
        }
        self.layout_list_items(items, |_| bullet.to_string(), &marker_style, style)
    }

    fn layout_ordered_list(
        &mut self,
        items: &'a [ContentNode],
        list_type: Option<&str>,
        start: i32,
        reversed: bool,
        marker_color: Option<&str>,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let mut marker_style = style.clone();
        if let Some(mc) = marker_color.and_then(Color::parse) {
            marker_style.color = mc;
        }
        let kind = list_type.unwrap_or("decimal");
        let len = items.len() as i32;
        self.layout_list_items(
            items,
            |idx| {
                let n = if reversed {
                    start + len - 1 - (idx as i32)
                } else {
                    start + (idx as i32)
                };
                match kind {
                    "none" => String::new(),
                    "lower-alpha" => format!("{}.", alpha_label(n, false)),
                    "upper-alpha" => format!("{}.", alpha_label(n, true)),
                    "lower-roman" => format!("{}.", roman_label(n, false)),
                    "upper-roman" => format!("{}.", roman_label(n, true)),
                    _ => format!("{n}."),
                }
            },
            &marker_style,
            style,
        )
    }

    fn layout_list_items<F>(
        &mut self,
        items: &'a [ContentNode],
        marker_fn: F,
        marker_style: &ResolvedStyle,
        body_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError>
    where
        F: Fn(usize) -> String,
    {
        let saved_left = self.area_left;
        let saved_width = self.area_width;

        for (idx, item) in items.iter().enumerate() {
            let marker = marker_fn(idx);
            if !marker.is_empty() {
                let (_, line_h, ascender) = self.measure_run(&marker, marker_style)?;
                self.ensure_space(line_h)?;
                let run = self.shape_for_style(&marker, marker_style)?;
                let y_baseline = self.cursor_y + ascender;
                self.push_item(PageItem::Text(PositionedSpan {
                    x: saved_left,
                    y_baseline,
                    width: run.width,
                    height: line_h,
                    ascender,
                    text: marker,
                    shaped: run.glyphs,
                    font_name: marker_style.font.clone(),
                    font_style: marker_style.font_style(),
                    font_size: marker_style.font_size,
                    color: marker_style.color,
                    background: None,
                    decoration: None,
                }));
            }

            self.area_left = saved_left + LIST_INDENT;
            self.area_width = (saved_width - LIST_INDENT).max(1.0);
            self.layout_node(item, body_style)?;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        Ok(())
    }

    fn layout_text_node(
        &mut self,
        node: &'a ContentNode,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.layout_text(s, style),
            ContentNode::Number(n) => self.layout_text(&n.to_string(), style),
            ContentNode::Array(items) => {
                // Collect inline rich-text spans and lay them out on shared lines
                let mut inline_runs: Vec<(String, ResolvedStyle)> = Vec::new();
                for item in items {
                    self.collect_inline_runs(item, style, &mut inline_runs);
                }
                self.layout_inline_runs(&inline_runs, style)
            }
            ContentNode::Object(_) => self.layout_node(node, style),
        }
    }

    fn collect_inline_runs(
        &self,
        node: &ContentNode,
        parent_style: &ResolvedStyle,
        out: &mut Vec<(String, ResolvedStyle)>,
    ) {
        match node {
            ContentNode::Text(s) => out.push((s.clone(), parent_style.clone())),
            ContentNode::Number(n) => out.push((n.to_string(), parent_style.clone())),
            ContentNode::Array(items) => {
                for item in items {
                    self.collect_inline_runs(item, parent_style, out);
                }
            }
            ContentNode::Object(obj) => {
                let mut s = parent_style.clone();
                s.apply_object(obj, self.named_styles);
                if let Some(ref text_node) = obj.text {
                    self.collect_inline_runs(text_node, &s, out);
                }
            }
        }
    }

    fn layout_inline_runs(
        &mut self,
        runs: &[(String, ResolvedStyle)],
        para_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if runs.is_empty() {
            return Ok(());
        }
        // Simple inline flow: place spans sequentially on the current line, wrapping when exceeding area_width
        let mut line_spans: Vec<(String, ResolvedStyle, f32, f32, f32)> = Vec::new();
        let mut line_w = 0.0f32;

        for (text, style) in runs {
            for (p_idx, para) in text.split('\n').enumerate() {
                if p_idx > 0 {
                    self.flush_inline_line(&line_spans, line_w, para_style)?;
                    line_spans.clear();
                    line_w = 0.0;
                }
                if para.is_empty() {
                    continue;
                }
                let avail = (self.area_width - line_w).max(1.0);
                let (full_w, line_h, asc) = self.measure_run(para, style)?;
                if line_w + full_w <= self.area_width {
                    line_spans.push((para.to_string(), style.clone(), full_w, line_h, asc));
                    line_w += full_w;
                } else {
                    let wrapped =
                        wrap_text_uax14(para, avail, |s| Ok(self.measure_run(s, style)?.0))?;
                    for (w_idx, w_line) in wrapped.into_iter().enumerate() {
                        if w_idx > 0 {
                            self.flush_inline_line(&line_spans, line_w, para_style)?;
                            line_spans.clear();
                            line_w = 0.0;
                        }
                        if !w_line.is_empty() {
                            let (seg_w, seg_h, seg_asc) = self.measure_run(&w_line, style)?;
                            line_spans.push((w_line, style.clone(), seg_w, seg_h, seg_asc));
                            line_w += seg_w;
                        }
                    }
                }
            }
        }

        if !line_spans.is_empty() {
            self.flush_inline_line(&line_spans, line_w, para_style)?;
        }
        Ok(())
    }

    fn flush_inline_line(
        &mut self,
        spans: &[(String, ResolvedStyle, f32, f32, f32)],
        total_w: f32,
        para_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if spans.is_empty() {
            return Ok(());
        }
        let max_h = spans.iter().map(|s| s.3).fold(0.0f32, f32::max);
        let max_asc = spans.iter().map(|s| s.4).fold(0.0f32, f32::max);

        self.ensure_space(max_h)?;

        let mut x = match para_style.alignment {
            Alignment::Left | Alignment::Justify => self.area_left,
            Alignment::Center => self.area_left + ((self.area_width - total_w) * 0.5).max(0.0),
            Alignment::Right => self.area_left + (self.area_width - total_w).max(0.0),
        };
        let y_baseline = self.cursor_y + max_asc;

        for (text, style, w, h, asc) in spans {
            let shaped = self.shape_for_style(text, style)?;
            self.push_item(PageItem::Text(PositionedSpan {
                x,
                y_baseline,
                width: *w,
                height: *h,
                ascender: *asc,
                text: text.clone(),
                shaped: shaped.glyphs,
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color: style.color,
                background: style.background,
                decoration: style.decoration.clone(),
            }));
            x += *w;
        }
        self.cursor_y += max_h;
        Ok(())
    }

    fn shape_for_style(
        &self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<shaping::ShapedRun, PdfMakeError> {
        let font_style = style.font_style();
        match self.fonts.resolve_font(&style.font, font_style, self.vfs) {
            Ok((_, bytes)) => {
                shape_text(text, Some(bytes), style.font_size, style.character_spacing)
            }
            Err(e) => {
                if self.fonts.get(&style.font).is_none()
                    && self.fonts.default_family_name().is_none()
                {
                    shape_text(text, None, style.font_size, style.character_spacing)
                } else {
                    Err(e)
                }
            }
        }
    }

    fn measure_run(
        &self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<(f32, f32, f32), PdfMakeError> {
        let font_style = style.font_style();
        match self.fonts.resolve_font(&style.font, font_style, self.vfs) {
            Ok((_, bytes)) => {
                let metrics = FontMetrics::parse(bytes)?;
                let shaped =
                    shape_text(text, Some(bytes), style.font_size, style.character_spacing)?;
                let line_h = metrics.line_height_pt(style.font_size, style.line_height);
                let ascender = metrics.ascender_pt(style.font_size);
                Ok((shaped.width, line_h, ascender))
            }
            Err(e) => {
                if self.fonts.get(&style.font).is_none()
                    && self.fonts.default_family_name().is_none()
                {
                    let shaped = shape_text(text, None, style.font_size, style.character_spacing)?;
                    let line_h = style.font_size * 1.15 * style.line_height;
                    let ascender = style.font_size * 0.8;
                    Ok((shaped.width, line_h, ascender))
                } else {
                    Err(e)
                }
            }
        }
    }

    fn layout_text(&mut self, text: &str, style: &ResolvedStyle) -> Result<(), PdfMakeError> {
        let avail_width = self.area_width.max(1.0);
        let (_, line_h, ascender) = self.measure_run("M", style)?;
        let wrapped = wrap_text_uax14(text, avail_width, |s| Ok(self.measure_run(s, style)?.0))?;

        for line_text in wrapped {
            self.ensure_space(line_h)?;
            if line_text.is_empty() {
                self.cursor_y += line_h;
                continue;
            }
            let run = self.shape_for_style(&line_text, style)?;
            let x = match style.alignment {
                Alignment::Left | Alignment::Justify => self.area_left,
                Alignment::Center => self.area_left + ((avail_width - run.width) * 0.5).max(0.0),
                Alignment::Right => self.area_left + (avail_width - run.width).max(0.0),
            };
            let y_baseline = self.cursor_y + ascender;

            self.push_item(PageItem::Text(PositionedSpan {
                x,
                y_baseline,
                width: run.width,
                height: line_h,
                ascender,
                text: line_text,
                shaped: run.glyphs,
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color: style.color,
                background: style.background,
                decoration: style.decoration.clone(),
            }));
            self.cursor_y += line_h;
        }
        Ok(())
    }
}

fn fixed_dimension(d: &Option<Dimension>) -> Option<f32> {
    match d {
        Some(Dimension::Fixed(v)) => Some(*v),
        _ => None,
    }
}

/// pdfmake image sizing. Returns `(box_w, box_h, [dx, dy, draw_w, draw_h], clip)`.
fn image_box(obj: &ContentObject, data: &ImageData) -> (f32, f32, [f32; 4], bool) {
    let (iw, ih) = (data.width.max(f32::EPSILON), data.height.max(f32::EPSILON));
    if let Some([fw, fh]) = obj.fit {
        let factor = if iw / ih > fw / fh.max(f32::EPSILON) {
            fw / iw
        } else {
            fh / ih
        };
        let (w, h) = (iw * factor, ih * factor);
        return (w, h, [0.0, 0.0, w, h], false);
    }
    if let Some(ref cover) = obj.cover {
        let bw = cover.width.or(fixed_dimension(&obj.width)).unwrap_or(iw);
        let bh = cover.height.or(fixed_dimension(&obj.height)).unwrap_or(ih);
        let factor = (bw / iw).max(bh / ih);
        let (dw, dh) = (iw * factor, ih * factor);
        let dx = match cover.align.as_deref() {
            Some("left") => 0.0,
            Some("right") => bw - dw,
            _ => (bw - dw) / 2.0,
        };
        let dy = match cover.valign.as_deref() {
            Some("top") => 0.0,
            Some("bottom") => bh - dh,
            _ => (bh - dh) / 2.0,
        };
        return (bw, bh, [dx, dy, dw, dh], true);
    }
    let w = fixed_dimension(&obj.width).unwrap_or(iw);
    let h = fixed_dimension(&obj.height).unwrap_or(ih * w / iw);
    (w, h, [0.0, 0.0, w, h], false)
}

fn flatten_text(node: &ContentNode) -> Option<String> {
    match node {
        ContentNode::Text(s) => Some(s.clone()),
        ContentNode::Number(n) => Some(n.to_string()),
        ContentNode::Array(items) => {
            let parts: Vec<String> = items.iter().filter_map(flatten_text).collect();
            (!parts.is_empty()).then(|| parts.concat())
        }
        ContentNode::Object(obj) => obj.text.as_deref().and_then(flatten_text),
    }
}

fn node_type(node: &ContentNode) -> &'static str {
    match node {
        ContentNode::Text(_) | ContentNode::Number(_) => "text",
        ContentNode::Array(_) => "stack",
        ContentNode::Object(o) => {
            if o.text.is_some() {
                "text"
            } else if o.stack.is_some() {
                "stack"
            } else if o.columns.is_some() {
                "columns"
            } else if o.ul.is_some() {
                "ul"
            } else if o.ol.is_some() {
                "ol"
            } else if o.table.is_some() {
                "table"
            } else if o.image.is_some() {
                "image"
            } else if o.svg.is_some() {
                "svg"
            } else {
                "unknown"
            }
        }
    }
}

fn alpha_label(n: i32, upper: bool) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let mut val = n - 1;
    let mut chars = Vec::new();
    loop {
        let rem = (val % 26) as u8;
        let base = if upper { b'A' } else { b'a' };
        chars.push((base + rem) as char);
        val = val / 26 - 1;
        if val < 0 {
            break;
        }
    }
    chars.into_iter().rev().collect()
}

fn roman_label(mut n: i32, upper: bool) -> String {
    if n <= 0 {
        return n.to_string();
    }
    let table = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (v, sym) in table {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    if upper {
        out
    } else {
        out.to_ascii_lowercase()
    }
}
