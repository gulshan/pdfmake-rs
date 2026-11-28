pub mod canvas;
mod references;
pub mod shaping;
mod table;

pub use canvas::{Fill, Paint, PathOp, PositionedVector};

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use crate::callbacks::{
    CallbackResolver, NodeInfo, NoopCallbackResolver, PageBreakContext, PageInfo, StartPosition,
};
use crate::fonts::{FontMetrics, FontRegistry, FontSource, FontStyle};
use crate::images::{decode_image, parse_svg, resolve_image_bytes, ImageData, ImageStore};
use crate::layout::shaping::{shape_text_with_features, ShapedGlyph};
use crate::layout::table::TableCtx;
use crate::model::{
    Alignment, AttachmentRef, CallbackId, Color, ColorSpec, ContentNode, ContentObject, Decoration,
    DecorationStyle, Dimension, DocumentDefinition, DynamicContent, Fit, ImageSource, Inheritable,
    InlineTableLayout, LinkTargets, ListSeparator, ListType, PageBreak, PageBreakBefore,
    PageMargins, PageOrientation, PageSize, PageSizeSpec, Style, StyleRef,
    UnbreakableOverflowPolicy, Watermark, WatermarkSpec, WordBreak,
};
use crate::standard_fonts::StandardFont;

type SharedImages = Rc<RefCell<ImageStore>>;
use crate::table_layouts::TableLayout;
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// Upper bound on `pageBreakBefore` re-layout passes (each `true` answer triggers one).
const MAX_PAGE_BREAK_PASSES: usize = 256;

/// Resolved style properties for a text run or block.
#[derive(Debug, Clone)]
pub struct ResolvedStyle {
    pub font: String,
    pub font_size: f32,
    pub bold: bool,
    pub italics: bool,
    pub color: Color,
    pub background: Option<Fill>,
    pub alignment: Alignment,
    pub line_height: f32,
    pub character_spacing: f32,
    pub decoration: Option<Decoration>,
    pub decoration_style: Option<DecorationStyle>,
    /// `None`: the text color.
    pub decoration_color: Option<Color>,
    pub decoration_thickness: Option<f32>,
    pub margin: PageMargins,
    /// Inherited link targets (pdfmake resolves `link*` through the whole style stack).
    pub links: Option<Rc<LinkTargets>>,
    pub opacity: f32,
    pub sup: bool,
    pub sub: bool,
    pub no_wrap: bool,
    pub break_all: bool,
    pub leading_indent: f32,
    pub preserve_leading_spaces: bool,
    pub preserve_trailing_spaces: bool,
    /// OpenType features as `tag` / `-tag` settings joined by commas (`""`: the defaults).
    pub font_features: Rc<str>,
    /// `columnGap` (pdfmake reads it through the whole style stack, `defaultStyle` included).
    pub column_gap: f32,
    /// Destination whose page number this text shows (a prepared `pageReference`; not
    /// inherited).
    pub page_ref: Option<Rc<str>>,
}

/// Style properties shared by `Style` and `ContentObject` beyond the basic ones.
macro_rules! apply_text_extras {
    ($self:ident, $src:expr) => {{
        let src = $src;
        if let Some(v) = src.sup {
            $self.sup = v;
        }
        if let Some(v) = src.sub {
            $self.sub = v;
        }
        if let Some(v) = src.no_wrap {
            $self.no_wrap = v;
        }
        if let Some(v) = src.word_break {
            $self.break_all = v == WordBreak::BreakAll;
        }
        if let Some(v) = src.preserve_leading_spaces {
            $self.preserve_leading_spaces = v;
        }
        if let Some(v) = src.preserve_trailing_spaces {
            $self.preserve_trailing_spaces = v;
        }
        if let Some(v) = src.leading_indent {
            $self.leading_indent = v;
        }
        if let Some(v) = src.opacity {
            $self.opacity = v.clamp(0.0, 1.0);
        }
        if let Some(v) = src.decoration_style {
            $self.decoration_style = Some(v);
        }
        if let Some(ref v) = src.decoration_color {
            $self.decoration_color = v.color();
        }
        if let Some(v) = src.decoration_thickness {
            $self.decoration_thickness = Some(v);
        }
        if let Some(ref v) = src.font_features {
            $self.font_features = Rc::from(v.settings().join(","));
        }
        if let Some(v) = src.column_gap {
            $self.column_gap = v;
        }
    }};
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
        if let Some(c) = style.color.as_ref().and_then(ColorSpec::color) {
            self.color = c;
        }
        if let Some(ref bg) = style.background {
            self.background = Fill::from_spec(bg);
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
        if let Some(dec) = style.decoration {
            self.decoration = Some(dec);
        }
        // pdfmake's getNodeMargin: `margin` replaces, otherwise single sides override.
        match style.margin {
            Some(ref m) => self.margin = m.resolve(),
            None => style.margin_sides().apply_to(&mut self.margin),
        }
        if let Some(links) = LinkTargets::merge(
            self.links.as_ref(),
            style.link.as_ref(),
            style.link_to_page,
            style.link_to_destination.as_ref(),
        ) {
            self.links = Some(links);
        }
        apply_text_extras!(self, style);
    }

    /// The style a text run is measured and drawn with: `sup` / `sub` text is 58% of the
    /// font size (pdfmake applies this to the resolved size, so it does not compound).
    fn for_run(&self) -> std::borrow::Cow<'_, Self> {
        if self.sup || self.sub {
            let mut s = self.clone();
            s.font_size *= 0.58;
            std::borrow::Cow::Owned(s)
        } else {
            std::borrow::Cow::Borrowed(self)
        }
    }

    /// pdfmake `offsetText`: how far `sup` / `sub` text moves from the baseline (down is
    /// positive), for a run's (already reduced) font size.
    fn baseline_shift(&self) -> f32 {
        let mut shift = 0.0;
        if self.sup {
            shift -= self.font_size * 0.75;
        }
        if self.sub {
            shift += self.font_size * 0.35;
        }
        shift
    }

    fn apply_style_ref(&mut self, style: &StyleRef, named: Option<&HashMap<String, Style>>) {
        match style {
            StyleRef::Single(name) => {
                if let Some(styles) = named {
                    self.apply_named_style(name, styles, &mut Vec::new());
                }
            }
            StyleRef::Multiple(styles) => {
                for s in styles {
                    self.apply_style_ref(s, named);
                }
            }
            StyleRef::Inline(s) => self.apply_style(s),
        }
    }

    /// pdfmake `getStylePropertyFromStyle`: a style's own properties win over the styles it
    /// `extends`, later ones over earlier ones (each name once per lookup path).
    fn apply_named_style<'s>(
        &mut self,
        name: &'s str,
        styles: &'s HashMap<String, Style>,
        path: &mut Vec<&'s str>,
    ) {
        if path.contains(&name) {
            return;
        }
        let Some(style) = styles.get(name) else {
            return;
        };
        path.push(name);
        if let Some(ref parents) = style.extends {
            for parent in parents.names() {
                self.apply_named_style(parent, styles, path);
            }
        }
        path.pop();
        self.apply_style(style);
    }

    fn apply_object(&mut self, obj: &ContentObject, named_styles: Option<&HashMap<String, Style>>) {
        if let Some(ref style) = obj.style {
            self.apply_style_ref(style, named_styles);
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
        if let Some(c) = obj.color.as_ref().and_then(ColorSpec::color) {
            self.color = c;
        }
        if let Some(bg) = obj.background_fill() {
            self.background = Fill::from_spec(&bg);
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
        if let Some(dec) = obj.decoration {
            self.decoration = Some(dec);
        }
        match obj.margin {
            Some(ref m) => self.margin = m.resolve(),
            None => obj.margin_sides().apply_to(&mut self.margin),
        }
        if let Some(links) = LinkTargets::merge(
            self.links.as_ref(),
            obj.link.as_ref(),
            obj.link_to_page,
            obj.link_to_destination.as_ref(),
        ) {
            self.links = Some(links);
        }
        apply_text_extras!(self, obj);
        self.page_ref = obj.page_reference.as_deref().map(Rc::from);
    }
}

/// A positioned, shaped text span on a page (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedSpan {
    pub x: f32,
    pub y_baseline: f32,
    pub width: f32,
    /// Height and ascender of the whole line.
    pub height: f32,
    pub ascender: f32,
    /// Height and ascender of this span's own font and size (pdfmake's inline metrics).
    pub run_height: f32,
    pub run_ascender: f32,
    pub text: String,
    pub shaped: Vec<ShapedGlyph>,
    pub font_name: String,
    pub font_style: FontStyle,
    pub font_size: f32,
    pub color: Color,
    pub background: Option<Fill>,
    pub decoration: Option<Decoration>,
    pub decoration_style: DecorationStyle,
    pub decoration_color: Color,
    pub decoration_thickness: Option<f32>,
    pub opacity: f32,
    /// `sup` / `sub` offset of the glyphs from `y_baseline` (down is positive).
    pub baseline_shift: f32,
    /// A page number placeholder, replaced after layout.
    pub page_ref: Option<Box<PageRef>>,
}

/// The destination whose page number replaces a span's placeholder text, and the style the
/// number is shaped and aligned with.
#[derive(Debug, Clone)]
pub struct PageRef {
    pub target: Rc<str>,
    pub style: ResolvedStyle,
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
    /// `([dash, gap], phase)`.
    pub dash: Option<([f32; 2], f32)>,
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
    /// A document `patterns` entry painted in `color`.
    pub pattern: Option<Rc<str>>,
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

/// An ellipse (list bullets); center coordinates are top-down PDF points.
#[derive(Debug, Clone)]
pub struct PositionedEllipse {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub line_width: f32,
}

/// A link annotation; `rect` is `[x, y, width, height]` with `y` the top edge (top-down).
#[derive(Debug, Clone)]
pub struct LinkArea {
    pub rect: [f32; 4],
    pub targets: Rc<LinkTargets>,
}

/// A named destination (`id` of a text node) at a top-down point of its page.
#[derive(Debug, Clone)]
pub struct NamedDestination {
    pub name: String,
    pub x: f32,
    pub y: f32,
}

/// A PDF outline (bookmark) entry: the first line of a text node with `outline`, at the
/// top-down point of its first inline.
#[derive(Debug, Clone)]
pub struct OutlineEntry {
    /// The node's `id`, for entries nested in this one.
    pub id: Option<String>,
    pub parent_id: Option<String>,
    pub title: String,
    pub expanded: bool,
    pub x: f32,
    pub y: f32,
}

/// A file attachment annotation (pdfkit `fileAnnotation`); `rect` is `[x, y, width, height]`
/// with `y` the top edge (top-down).
#[derive(Debug, Clone)]
pub struct PositionedAttachment {
    pub rect: [f32; 4],
    pub file: AttachmentRef,
    /// `Name`: the icon.
    pub icon: Option<String>,
    /// `linkToFile` on an image: pdfkit's empty appearance with this `BBox` (top-down values,
    /// as pdfmake passes them).
    pub appearance_bbox: Option<[f32; 4]>,
}

/// A drawable item on a page; items are painted in order. `Link`, `Destination`,
/// `Outline` and `Attachment` are not painted: they become annotations, named destinations
/// and outline entries.
#[derive(Debug, Clone)]
pub enum PageItem {
    Text(PositionedSpan),
    Line(PositionedLine),
    Rect(PositionedRect),
    Image(PositionedImage),
    Ellipse(PositionedEllipse),
    /// A `canvas` vector.
    Vector(PositionedVector),
    Link(LinkArea),
    Destination(NamedDestination),
    Outline(OutlineEntry),
    Attachment(PositionedAttachment),
}

impl PageItem {
    /// Moves the item down by `dy` (a table cell's `verticalAlignment`).
    fn translate_y(&mut self, dy: f32) {
        match self {
            PageItem::Text(s) => s.y_baseline += dy,
            PageItem::Line(l) => {
                l.y1 += dy;
                l.y2 += dy;
            }
            PageItem::Rect(r) => r.y += dy,
            PageItem::Image(i) => {
                i.y += dy;
                if let Some(c) = i.clip.as_mut() {
                    c[1] += dy;
                }
            }
            PageItem::Ellipse(e) => e.cy += dy,
            PageItem::Vector(v) => {
                for op in &mut v.path {
                    match op {
                        PathOp::Move(_, y) | PathOp::Line(_, y) => *y += dy,
                        PathOp::Cubic(_, y1, _, y2, _, y) => {
                            *y1 += dy;
                            *y2 += dy;
                            *y += dy;
                        }
                        PathOp::Rect(_, y, _, _) => *y += dy,
                        PathOp::Close => {}
                    }
                }
                if let Some(Paint::LinearGradient { y1, y2, .. }) = v.fill.as_mut() {
                    *y1 += dy;
                    *y2 += dy;
                }
            }
            PageItem::Link(l) => l.rect[1] += dy,
            PageItem::Destination(d) => d.y += dy,
            PageItem::Outline(o) => o.y += dy,
            PageItem::Attachment(a) => a.rect[1] += dy,
        }
    }
}

/// List marker waiting for the first line of its list item (pdfmake attaches markers
/// to the first line laid out inside the item).
#[derive(Debug, Clone)]
struct PendingMarker {
    kind: MarkerKind,
    style: ResolvedStyle,
    /// Left edge of the list (markers are drawn at `list_left`, bodies at `list_left + gap`).
    list_left: f32,
}

#[derive(Debug, Clone)]
enum MarkerKind {
    Disc,
    Circle,
    Square,
    Text(String),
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
    /// Lowest y at which flow left this page for the next one (pdfmake `pageBreak.prevY`);
    /// reset when a table row starts, so a split row's frame can end below its content.
    pub(crate) break_y: Option<f32>,
    /// Drawn over everything else on the page.
    pub watermark: Option<PositionedWatermark>,
}

/// A page watermark: `span` is placed unrotated (centered on the page) and drawn rotated
/// by `angle` degrees (clockwise) around the page center.
#[derive(Debug, Clone)]
pub struct PositionedWatermark {
    pub span: PositionedSpan,
    pub angle: f32,
}

impl LaidOutPage {
    fn new(size: PageSize, margins: PageMargins, section: usize) -> Self {
        Self {
            size,
            margins,
            section,
            items: Vec::new(),
            flow_top: margins.top,
            break_y: None,
            watermark: None,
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

    pub fn vectors(&self) -> impl Iterator<Item = &PositionedVector> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Vector(v) => Some(v),
            _ => None,
        })
    }

    pub fn links(&self) -> impl Iterator<Item = &LinkArea> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Link(l) => Some(l),
            _ => None,
        })
    }

    pub fn attachments(&self) -> impl Iterator<Item = &PositionedAttachment> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Attachment(a) => Some(a),
            _ => None,
        })
    }

    pub fn destinations(&self) -> impl Iterator<Item = &NamedDestination> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Destination(d) => Some(d),
            _ => None,
        })
    }

    pub fn outlines(&self) -> impl Iterator<Item = &OutlineEntry> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Outline(o) => Some(o),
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
        decoration_style: None,
        decoration_color: None,
        decoration_thickness: None,
        margin: ZERO_MARGINS,
        links: None,
        opacity: 1.0,
        sup: false,
        sub: false,
        no_wrap: false,
        break_all: false,
        leading_indent: 0.0,
        preserve_leading_spaces: false,
        preserve_trailing_spaces: false,
        font_features: Rc::from(""),
        column_gap: 0.0,
        page_ref: None,
    };
    if let Some(ref ds) = doc.default_style {
        base.apply_style(ds);
    }
    base
}

/// Per-section header/footer/background override.
#[derive(Clone, Copy, Default)]
enum Slot<'a> {
    /// Not set on the section: use the document-level value.
    #[default]
    Unset,
    /// Explicit `null`: nothing.
    Off,
    Set(&'a DynamicContent),
}

impl<'a> Slot<'a> {
    /// Resolves a section property (`"inherit"` copies the previous section's slot).
    fn from_section(value: &'a Option<Option<DynamicContent>>, previous: Slot<'a>) -> Self {
        match value {
            None => Slot::Unset,
            Some(None) => Slot::Off,
            Some(Some(dc)) if dc.as_str() == Some("inherit") => previous,
            Some(Some(dc)) => Slot::Set(dc),
        }
    }

    fn or_document(self, doc: Option<&'a DynamicContent>) -> Option<&'a DynamicContent> {
        match self {
            Slot::Unset => doc,
            Slot::Off => None,
            Slot::Set(dc) => Some(dc),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct SectionSlots<'a> {
    header: Slot<'a>,
    footer: Slot<'a>,
    background: Slot<'a>,
    watermark: MarkSlot<'a>,
}

/// Per-section watermark override (see [`Slot`]).
#[derive(Clone, Copy, Default)]
enum MarkSlot<'a> {
    #[default]
    Unset,
    Off,
    Set(&'a WatermarkSpec),
}

impl<'a> MarkSlot<'a> {
    fn from_section(value: &'a Option<Option<WatermarkSpec>>, previous: Self) -> Self {
        match value {
            None => Self::Unset,
            Some(None) => Self::Off,
            Some(Some(w)) if w.is_inherit() => previous,
            Some(Some(w)) => Self::Set(w),
        }
    }

    fn or_document(self, doc: Option<&'a WatermarkSpec>) -> Option<&'a WatermarkSpec> {
        match self {
            Self::Unset => doc,
            Self::Off => None,
            Self::Set(w) => Some(w),
        }
    }
}

/// Applies a page orientation the way pdfmake does (only swaps when needed).
fn with_orientation(size: PageSize, orientation: PageOrientation) -> PageSize {
    let landscape = size.width > size.height;
    match orientation {
        PageOrientation::Landscape if !landscape => PageSize {
            width: size.height,
            height: size.width,
        },
        PageOrientation::Portrait if landscape => PageSize {
            width: size.height,
            height: size.width,
        },
        _ => size,
    }
}

type BodyLayout<'a> = (Vec<LaidOutPage>, Vec<NodeRecord>, Vec<SectionSlots<'a>>);

fn layout_body<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    forced: &HashSet<usize>,
    base: &ResolvedStyle,
    images: &SharedImages,
) -> Result<BodyLayout<'a>, PdfMakeError> {
    let default_orientation = doc.page_orientation.unwrap_or(PageOrientation::Portrait);
    let default_page_size = with_orientation(
        doc.page_size
            .as_ref()
            .map(|s| s.resolve(PageOrientation::Portrait))
            .unwrap_or_else(PageSize::a4),
        default_orientation,
    );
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
    // Node records (text, positions) only feed `pageBreakBefore`.
    engine.track = doc.page_break_before.is_some();
    engine.forced = forced.clone();
    engine.images = images.clone();
    engine.doc_images = doc.images.as_ref();

    let mut sections: Vec<SectionSlots<'a>> = vec![SectionSlots::default()];
    for node in doc.content.as_slice() {
        let section = match node {
            ContentNode::Object(o) => o.section.as_deref().map(|s| (o.as_ref(), s)),
            _ => None,
        };
        let Some((props, body)) = section else {
            if engine.pages.is_empty() {
                engine
                    .pages
                    .push(LaidOutPage::new(default_page_size, default_margins, 0));
            }
            engine.layout_node(node, base)?;
            continue;
        };

        // pdfmake processSection: start a new page unless the current one is empty.
        let current = engine.pages.get(engine.current_page);
        if current.is_none_or(|p| !p.items.is_empty()) {
            let size = match &props.page_size {
                Some(PageSizeSpec::Name(n)) if n == "inherit" => current.map(|p| p.size),
                Some(spec) => Some(spec.resolve(PageOrientation::Portrait)),
                None => None,
            }
            .unwrap_or(default_page_size);
            let size = match props.page_orientation {
                Some(Inheritable::Value(o)) => with_orientation(size, o),
                Some(Inheritable::Inherit(_)) => match current {
                    Some(p) if p.size.width > p.size.height => {
                        with_orientation(size, PageOrientation::Landscape)
                    }
                    Some(_) => with_orientation(size, PageOrientation::Portrait),
                    None => size,
                },
                None => size,
            };
            let margins = match &props.page_margins {
                Some(Inheritable::Inherit(_)) => current.map(|p| p.margins),
                Some(Inheritable::Value(m)) => Some(m.resolve()),
                None => None,
            }
            .unwrap_or(default_margins);
            let previous = current.map(|p| sections[p.section]).unwrap_or_default();
            sections.push(SectionSlots {
                header: Slot::from_section(&props.header, previous.header),
                footer: Slot::from_section(&props.footer, previous.footer),
                background: Slot::from_section(&props.background, previous.background),
                watermark: MarkSlot::from_section(&props.watermark, previous.watermark),
            });

            engine.set_geometry(size, margins);
            engine.section = sections.len() - 1;
            if engine.pages.is_empty() {
                engine
                    .pages
                    .push(LaidOutPage::new(size, margins, engine.section));
                engine.current_page = 0;
                engine.cursor_y = margins.top;
            } else {
                engine.current_page = engine.pages.len() - 1;
                engine.new_page()?;
            }
        }
        engine.layout_node(body, base)?;
    }
    if engine.pages.is_empty() {
        engine
            .pages
            .push(LaidOutPage::new(default_page_size, default_margins, 0));
    }

    Ok((engine.pages, engine.records, sections))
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

/// Replaces page number placeholders with the page numbers, moved like pdfmake's
/// `preparePageNodeRefLine`: right-aligned text keeps its right edge, centered text its
/// center. A link on the placeholder shrinks to the number.
fn resolve_page_refs<'a>(
    pages: &mut [LaidOutPage],
    first_page: &HashMap<String, usize>,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
) -> Result<(), PdfMakeError> {
    let has_refs = |p: &LaidOutPage| p.spans().any(|s| s.page_ref.is_some());
    let Some(first) = pages.first() else {
        return Ok(());
    };
    if !pages.iter().any(has_refs) {
        return Ok(());
    }
    let engine = LayoutEngine::new(
        fonts,
        vfs,
        None,
        UnbreakableOverflowPolicy::AllowBreak,
        opts,
        first.size,
        first.margins,
    );
    for page in pages.iter_mut() {
        for i in 0..page.items.len() {
            let PageItem::Text(span) = &mut page.items[i] else {
                continue;
            };
            let Some(page_ref) = span.page_ref.take() else {
                continue;
            };
            let number = first_page.get(&*page_ref.target).ok_or_else(|| {
                PdfMakeError::InvalidDocument(format!(
                    "Page reference id not found: {}",
                    page_ref.target
                ))
            })?;
            let text = number.to_string();
            let font = engine.font_for(&page_ref.style)?;
            let shaped = engine.shaped_run(&text, &page_ref.style, &font);
            let (old_x, old_w) = (span.x, span.width);
            let diff = old_w - shaped.width;
            span.x += match page_ref.style.alignment {
                Alignment::Right => diff,
                Alignment::Center => diff / 2.0,
                _ => 0.0,
            };
            span.width = shaped.width;
            span.shaped = shaped.glyphs.clone();
            span.text = text;
            let (x, width) = (span.x, span.width);
            if let Some(PageItem::Link(link)) = page.items.get_mut(i + 1) {
                if (link.rect[0] - old_x).abs() < 0.01 {
                    link.rect[0] = x;
                    link.rect[2] = width;
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_dynamic_content<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    base: &ResolvedStyle,
    images: &SharedImages,
    sections: &[SectionSlots<'a>],
    pages: &mut [LaidOutPage],
) -> Result<(), PdfMakeError> {
    let count = pages.len();
    let mut mark_engine: Option<LayoutEngine<'a>> = None;
    for (i, page) in pages.iter_mut().enumerate() {
        let (size, margins) = (page.size, page.margins);
        let slots = sections.get(page.section).copied().unwrap_or_default();
        let header = slots.header.or_document(doc.header.as_ref());
        let footer = slots.footer.or_document(doc.footer.as_ref());
        let background = slots.background.or_document(doc.background.as_ref());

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
        let mark = slots.watermark.or_document(doc.watermark.as_ref());
        if let Some(w) = mark.and_then(WatermarkSpec::options) {
            let engine = mark_engine.get_or_insert_with(|| {
                LayoutEngine::new(
                    fonts,
                    vfs,
                    doc.styles.as_ref(),
                    UnbreakableOverflowPolicy::AllowBreak,
                    opts,
                    size,
                    margins,
                )
            });
            page.watermark = Some(engine.watermark(&w, base, size)?);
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
            DynamicContent::Fn(f) => {
                let page = PageInfo {
                    current_page: self.page_index + 1,
                    page_count: self.page_count,
                    page_size: self.size,
                };
                match f(&page) {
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

/// Slack when comparing a line's summed inline widths with the available width (float
/// rounding against widths measured in one piece, such as an `auto` column).
const LINE_WIDTH_EPSILON: f32 = 1e-3;

/// A pdfmake inline: one UAX #14 segment (a word with its trailing spaces) of a text run.
#[derive(Clone)]
struct InlineWord {
    run: usize,
    /// Byte range in the run's text.
    range: std::ops::Range<usize>,
    width: f32,
    /// Width of trailing spaces (`trailingCut`).
    trailing: f32,
    /// Width of leading spaces (`leadingCut`).
    leading: f32,
    /// No break opportunity before the next inline (`noNewLine`).
    glue: bool,
}

enum InlineItem {
    Word(InlineWord),
    /// A `\n` in the given run.
    Break(usize),
}

struct InlineLine {
    /// Index of the line's first item (where a reflow starts).
    start: usize,
    /// Indices of [`InlineItem::Word`]s.
    words: Vec<usize>,
    /// Ended by `\n` or the end of the text (not justified).
    last_in_paragraph: bool,
    /// Run whose line height an empty line takes.
    blank_run: usize,
}

/// Longest string (bytes) whose shaped run is cached; longer text is shaped word by word.
const MAX_CACHED_RUN_LEN: usize = 64;

/// A font prepared once per layout engine.
struct CachedFont<'a> {
    /// Address of the font bytes or standard font data (cache key).
    id: usize,
    face: FontFace<'a>,
    metrics: FontMetrics,
}

// Always behind `Rc<CachedFont>`, so the size difference costs nothing.
#[allow(clippy::large_enum_variant)]
enum FontFace<'a> {
    TrueType(shaping::ShapingFace<'a>),
    Standard(&'static StandardFont),
}

#[derive(Default)]
struct FontCache<'a> {
    faces: HashMap<usize, Rc<CachedFont<'a>>>,
    /// Resolved fonts by `(family, style)`.
    by_style: Vec<FontForStyle<'a>>,
    runs: FxMap<RunKey, FxMap<Box<str>, Rc<shaping::ShapedRun>>>,
}

/// `(family, style, font)` entry of [`FontCache::by_style`].
type FontForStyle<'a> = (String, FontStyle, Rc<CachedFont<'a>>);

/// `(font id, font size bits, character spacing bits)`: shaped runs are cached per key.
type RunKey = (usize, u32, u32, Rc<str>);

/// A `HashMap` with [`FxHasher`] for the hot layout caches (short keys looked up per word).
type FxMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<FxHasher>>;

/// The Fx hash (as used by rustc): much cheaper than the default SipHash for short keys;
/// the caches only hold document text, so hash flooding is not a concern.
#[derive(Default, Clone, Copy)]
struct FxHasher(u64);

impl FxHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for c in chunks {
            self.add(u64::from_le_bytes(*c));
        }
        if !rest.is_empty() {
            let mut buf = [0u8; 8];
            buf[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(buf));
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(i as u64);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Rollback point for unbreakable blocks and table rows.
struct Snapshot {
    pages_len: usize,
    current_page: usize,
    /// Item counts of pages `current_page..` at snapshot time.
    item_lens: Vec<usize>,
    cursor_y: f32,
    records_len: usize,
    area_left: f32,
    area_width: f32,
    col_dx: f32,
    col_dw: f32,
    col_top: Option<(usize, f32)>,
    /// Column, top and bottom of the snaking columns group.
    snake: Option<(usize, f32, (usize, f32))>,
}

/// A snaking columns group being laid out (pdfmake's `snakingColumns` snapshot).
#[derive(Debug, Clone)]
struct Snake {
    widths: Vec<f32>,
    gap: f32,
    /// The column being filled.
    column: usize,
    /// Where the columns start on the current page.
    top: f32,
    /// The lowest point any column reached (on the latest page).
    bottom: (usize, f32),
    /// Tables started inside the group: `table_stack[table_depth..]`; their header rows
    /// repeat in every column.
    table_depth: usize,
    /// `col_dx` when the group started.
    dx_start: f32,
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
    /// List markers to draw next to the next text line.
    pending_markers: Vec<PendingMarker>,
    /// Parsed fonts and measured word widths.
    font_cache: RefCell<FontCache<'a>>,
    /// Space kept free at the bottom of every page while laying out the cells of a table row
    /// (its bottom padding and line, pdfmake's `reservedAtBottom`).
    reserved_bottom: f32,
    /// Offset from the top of a new page while laying out the cells of a table row (its top
    /// padding, plus its top line in tables without header rows).
    row_break_offset: f32,
    /// `id` of the text node being laid out: its first line becomes a named destination.
    pending_destination: Option<&'a str>,
    /// The text node (or inline item) with `outline` being laid out: its first line
    /// becomes an outline entry.
    pending_outline: Option<&'a ContentObject>,
    /// Laying out an image, SVG, canvas, QR code or attachment with its own
    /// `absolutePosition`: it stays where it is placed, even when it does not fit.
    no_break: bool,
    /// The innermost snaking columns group (pdfmake `getSnakingSnapshot`).
    snake: Option<Snake>,
    /// Column groups and table rows entered inside `snake`: their page breaks stay in the
    /// column (pdfmake `isInNestedNonSnakingGroup`).
    snake_nested: usize,
    /// Total horizontal move (and width change) of the flow by snaking column changes:
    /// areas saved before a change are restored shifted by the difference.
    col_dx: f32,
    col_dw: f32,
    /// Top of the current snaking column (page, y), which counts as the top of the page.
    col_top: Option<(usize, f32)>,
    /// Breaks to a new page or snaking column so far.
    flow_breaks: u32,
}

/// Flow state saved while a positioned node is laid out (pdfmake `beginDetachedBlock`).
struct Detached {
    page: usize,
    cursor_y: f32,
    area_left: f32,
    area_width: f32,
    reserved_bottom: f32,
    row_break_offset: f32,
    no_break: bool,
    snake: Option<Snake>,
    snake_nested: usize,
    col_top: Option<(usize, f32)>,
    /// Horizontal move of the pending list markers (pdfmake draws a marker at the x of the
    /// item's first line).
    marker_dx: f32,
    /// `break_y` of the pages that existed: page breaks of positioned content do not split
    /// the tables around it.
    break_ys: Vec<Option<f32>>,
}

/// pdfmake `getNodeId`: the node's `id`, or the first `id` among its inline text items.
fn node_id(obj: &ContentObject) -> Option<&str> {
    fn in_node(node: &ContentNode) -> Option<&str> {
        match node {
            ContentNode::Object(o) => node_id(o),
            ContentNode::Array(items) => items.iter().find_map(in_node),
            _ => None,
        }
    }
    obj.id
        .as_deref()
        .filter(|id| !id.is_empty())
        .or_else(|| obj.text.as_deref().and_then(in_node))
}

/// pdfmake `processLeaf`: the text node itself when it has `outline`, else the last of
/// its inline items that has it.
fn outline_source(obj: &ContentObject) -> Option<&ContentObject> {
    if obj.outline == Some(true) {
        return Some(obj);
    }
    match obj.text.as_deref() {
        Some(ContentNode::Array(items)) => items.iter().rev().find_map(|item| match item {
            ContentNode::Object(o) if o.outline == Some(true) => Some(&**o),
            _ => None,
        }),
        _ => None,
    }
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

    fn set_geometry(&mut self, size: PageSize, margins: PageMargins) {
        self.page_size = size;
        self.margins = margins;
        self.area_left = margins.left;
        self.area_width = (size.width - margins.left - margins.right).max(1.0);
    }

    /// pdfmake `moveToNextPage(pageOrientation)`: page breaks may switch orientation.
    fn break_page(&mut self, orientation: Option<PageOrientation>) -> Result<(), PdfMakeError> {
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

    fn new_page(&mut self) -> Result<(), PdfMakeError> {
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

    fn max_y(&self) -> f32 {
        if self.fixed_area {
            f32::INFINITY
        } else {
            self.page_size.height - self.margins.bottom - self.reserved_bottom
        }
    }

    fn page_bottom(&self, page: usize) -> f32 {
        let p = &self.pages[page];
        p.size.height - p.margins.bottom
    }

    fn at_flow_top(&self) -> bool {
        let top = self.pages[self.current_page].flow_top;
        self.is_flow_top(self.current_page, self.cursor_y)
            || (self.row_break_offset > 0.0
                && (self.cursor_y - top - self.row_break_offset).abs() < 0.5)
    }

    /// Whether `y` is the top of the flow on `page`: of the page, or of the snaking column.
    fn is_flow_top(&self, page: usize, y: f32) -> bool {
        (y - self.pages[page].flow_top).abs() < 0.5
            || self
                .col_top
                .is_some_and(|(p, top)| p == page && (y - top).abs() < 0.5)
    }

    /// pdfmake `snakingAwarePageBreak` / `_fitOnPage`: in snaking columns, the next column
    /// (at the top of the columns), or after the last one the first column of a new page;
    /// elsewhere a new page.
    fn flow_break(&mut self) -> Result<(), PdfMakeError> {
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
    fn shift_flow(&mut self, dx: f32, dw: f32) {
        self.area_left += dx;
        self.area_width = (self.area_width + dw).max(1.0);
        self.col_dx += dx;
        self.col_dw += dw;
        for m in &mut self.pending_markers {
            m.list_left += dx;
        }
    }

    /// An area saved before snaking column changes, moved with them.
    fn shifted_area(&self, left: f32, width: f32, dx: f32, dw: f32) -> (f32, f32) {
        (left + self.col_dx - dx, (width + self.col_dw - dw).max(1.0))
    }

    /// pdfmake `processNode`: a top or bottom margin that does not fit on the page moves to
    /// the top of the next page (or snaking column), even at the top of a page or after the
    /// last node (a trailing empty page); the rest of the margin is dropped.
    fn apply_vertical_margin(&mut self, margin: f32) -> Result<(), PdfMakeError> {
        if margin > 0.0 && !self.no_break && self.cursor_y + margin > self.max_y() {
            self.cursor_y = self.max_y();
            self.flow_break()
        } else {
            self.cursor_y += margin;
            Ok(())
        }
    }

    /// Breaks to a new page if `h` does not fit (unless already at the top of a page).
    fn ensure_space(&mut self, h: f32) -> Result<(), PdfMakeError> {
        if self.no_break {
            return Ok(());
        }
        if self.cursor_y + h > self.max_y() && !self.at_flow_top() {
            self.flow_break()?;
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
            area_left: self.area_left,
            area_width: self.area_width,
            col_dx: self.col_dx,
            col_dw: self.col_dw,
            col_top: self.col_top,
            snake: self.snake.as_ref().map(|s| (s.column, s.top, s.bottom)),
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
                page_orientation: obj.and_then(|o| o.page_orientation.and_then(|p| p.value())),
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
                let orientation = obj.page_orientation.and_then(|p| p.value());
                if obj.page_break == Some(PageBreak::Before) || self.forced.contains(&key) {
                    self.break_page(orientation)?;
                }
                let rec = self.begin_record(key, node);
                if obj.unbreakable == Some(true) {
                    self.layout_unbreakable(obj, parent_style, rec)?;
                } else {
                    self.layout_object_inner(obj, parent_style)?;
                }
                self.end_record(rec);
                if obj.page_break == Some(PageBreak::After) {
                    self.break_page(orientation)?;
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
        let start = (self.current_page, self.flow_breaks);
        let was_at_top = self.at_flow_top();

        self.layout_object_inner(obj, parent_style)?;

        // Moved to another page or snaking column.
        let moved = |e: &Self, (page, breaks): (usize, u32)| {
            e.current_page > page || e.flow_breaks != breaks
        };
        if moved(self, start) {
            if !was_at_top {
                // Roll back and retry on a fresh page (or in the next snaking column).
                self.restore(&snap);
                self.flow_break()?;
                self.restart_record(rec);
                let fresh = (self.current_page, self.flow_breaks);
                self.layout_object_inner(obj, parent_style)?;
                if !moved(self, fresh) {
                    return Ok(());
                }
            }
            if self.overflow_policy == UnbreakableOverflowPolicy::Error {
                return Err(PdfMakeError::UnbreakableOverflow);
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

        let detached = self.begin_detached(obj, &mut style);
        self.apply_vertical_margin(style.margin.top)?;

        let saved = (self.area_left, self.area_width, self.col_dx, self.col_dw);
        self.area_left += style.margin.left;
        self.area_width = (self.area_width - style.margin.left - style.margin.right).max(1.0);

        if let Some(ref text_node) = obj.text {
            self.pending_destination = node_id(obj);
            self.pending_outline = outline_source(obj);
            let laid_out = self.layout_text_node(text_node, &style);
            self.pending_destination = None;
            self.pending_outline = None;
            laid_out?;
        } else if let Some(ref stack) = obj.stack {
            for child in stack {
                self.layout_node(child, &style)?;
            }
        } else if let Some(ref cols) = obj.columns {
            let gap = style.column_gap;
            if obj.snaking_columns == Some(true) {
                self.layout_snaking_columns(cols, gap, &style)?;
            } else {
                self.layout_columns(cols, gap, &style)?;
            }
        } else if let Some(ref items) = obj.ul {
            self.layout_list(obj, items, false, &style)?;
        } else if let Some(ref items) = obj.ol {
            self.layout_list(obj, items, true, &style)?;
        } else if let Some(ref table) = obj.table {
            self.layout_table(table, obj.layout.as_ref(), &style, obj.table_alignment)?;
        } else if obj.image.is_some() || obj.svg.is_some() {
            self.layout_image(obj, &style)?;
        } else if let Some(ref vectors) = obj.canvas {
            self.layout_canvas(vectors, &style)?;
        } else if obj.qr.is_some() {
            self.layout_qr(obj, &style)?;
        } else if let Some(ref file) = obj.attachment {
            // pdfmake `measureAttachment` / `addAttachment`: an icon area, not aligned.
            let w = fixed_dimension(&obj.width).unwrap_or(7.0);
            let h = fixed_dimension(&obj.height).unwrap_or(18.0);
            self.ensure_space(h)?;
            self.push_item(PageItem::Attachment(PositionedAttachment {
                rect: [self.area_left, self.cursor_y, w, h],
                file: file.clone(),
                icon: obj.icon.clone(),
                appearance_bbox: None,
            }));
            self.cursor_y += h;
        }

        (self.area_left, self.area_width) = self.shifted_area(saved.0, saved.1, saved.2, saved.3);
        self.apply_vertical_margin(style.margin.bottom)?;
        if let Some(saved) = detached {
            self.end_detached(saved);
        }
        Ok(())
    }

    /// pdfmake `absolutePosition` (page coordinates; the width up to the right page margin)
    /// and `relativePosition` (an offset from the current position): the node is laid out
    /// there without margins, and the flow continues where it was.
    fn begin_detached(
        &mut self,
        obj: &ContentObject,
        style: &mut ResolvedStyle,
    ) -> Option<Detached> {
        if obj.absolute_position.is_none() && obj.relative_position.is_none() {
            return None;
        }
        let mut saved = Detached {
            marker_dx: 0.0,
            page: self.current_page,
            cursor_y: self.cursor_y,
            area_left: self.area_left,
            area_width: self.area_width,
            reserved_bottom: self.reserved_bottom,
            row_break_offset: self.row_break_offset,
            no_break: self.no_break,
            snake: self.snake.take(),
            snake_nested: std::mem::take(&mut self.snake_nested),
            col_top: self.col_top.take(),
            break_ys: self.pages.iter().map(|p| p.break_y).collect(),
        };
        style.margin = ZERO_MARGINS;
        self.row_break_offset = 0.0;
        if let Some(p) = obj.absolute_position {
            let x = p.x.unwrap_or(0.0);
            // Headers, footers and backgrounds span the whole page.
            let right = if self.fixed_area {
                0.0
            } else {
                self.margins.right
            };
            self.area_left = x;
            self.area_width = (self.page_size.width - x - right).max(1.0);
            self.cursor_y = p.y.unwrap_or(0.0);
            self.reserved_bottom = 0.0;
            // pdfmake `addImage`, `addCanvas`, …: only nodes without `absolutePosition` move to
            // the next page when they do not fit.
            self.no_break = obj.image.is_some()
                || obj.svg.is_some()
                || obj.canvas.is_some()
                || obj.qr.is_some()
                || obj.attachment.is_some();
        }
        if let Some(p) = obj.relative_position {
            self.area_left += p.x.unwrap_or(0.0);
            self.cursor_y += p.y.unwrap_or(0.0);
        }
        saved.marker_dx = self.area_left - saved.area_left;
        for m in &mut self.pending_markers {
            m.list_left += saved.marker_dx;
        }
        Some(saved)
    }

    fn end_detached(&mut self, saved: Detached) {
        self.current_page = saved.page;
        self.cursor_y = saved.cursor_y;
        self.area_left = saved.area_left;
        self.area_width = saved.area_width;
        self.reserved_bottom = saved.reserved_bottom;
        self.row_break_offset = saved.row_break_offset;
        self.no_break = saved.no_break;
        self.snake = saved.snake;
        self.snake_nested = saved.snake_nested;
        self.col_top = saved.col_top;
        for m in &mut self.pending_markers {
            m.list_left -= saved.marker_dx;
        }
        for (page, break_y) in self.pages.iter_mut().zip(saved.break_ys) {
            page.break_y = break_y;
        }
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

            self.snake_nested += 1;
            let laid_out = self.layout_node(col_node, style);
            self.snake_nested -= 1;
            laid_out?;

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

    /// pdfmake `snakingColumns`: the first column's content fills the columns one after
    /// the other, then continues in the first column of the next page; the flow continues
    /// below the lowest column.
    fn layout_snaking_columns(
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

        let (saved_left, saved_width) = (self.area_left, self.area_width);
        let saved_snake = self.snake.replace(Snake {
            gap,
            column: 0,
            top: self.cursor_y,
            bottom: (self.current_page, self.cursor_y),
            table_depth: self.table_stack.len(),
            dx_start: self.col_dx,
            widths: widths.clone(),
        });
        let saved_nested = std::mem::take(&mut self.snake_nested);
        let saved_flow = (self.col_dx, self.col_dw, self.col_top);
        self.area_width = widths[0].max(1.0);

        let laid_out = self.layout_node(&cols[0], style);

        let snake = std::mem::replace(&mut self.snake, saved_snake);
        self.snake_nested = saved_nested;
        let dx = saved_flow.0 - self.col_dx;
        for m in &mut self.pending_markers {
            m.list_left += dx;
        }
        (self.col_dx, self.col_dw, self.col_top) = saved_flow;
        self.area_left = saved_left;
        self.area_width = saved_width;
        laid_out?;
        if let Some(Snake { bottom, .. }) = snake {
            if bottom.0 > self.current_page
                || (bottom.0 == self.current_page && bottom.1 > self.cursor_y)
            {
                (self.current_page, self.cursor_y) = bottom;
            }
        }
        Ok(())
    }

    fn resolve_column_widths(
        &self,
        cols: &'a [ContentNode],
        avail: f32,
        style: &ResolvedStyle,
    ) -> Result<Vec<f32>, PdfMakeError> {
        let (specs, mins, maxs) = self.column_measures(cols, style)?;
        Ok(table::compute_widths(&specs, &mins, &maxs, avail, None))
    }

    /// Width spec (columns without `width` are `*`) and content min/max of each column.
    #[allow(clippy::type_complexity)]
    fn column_measures(
        &self,
        cols: &'a [ContentNode],
        style: &ResolvedStyle,
    ) -> Result<(Vec<table::ColSpec>, Vec<f32>, Vec<f32>), PdfMakeError> {
        let mut specs = Vec::with_capacity(cols.len());
        let mut mins = Vec::with_capacity(cols.len());
        let mut maxs = Vec::with_capacity(cols.len());
        for col in cols {
            specs.push(match col {
                ContentNode::Object(obj) if obj.width.is_some() => {
                    table::parse_dimension(obj.width.as_ref())
                }
                _ => table::ColSpec::Fill,
            });
            let (mn, mx) = self.measure_min_max(col, style)?;
            mins.push(mn);
            maxs.push(mx);
        }
        Ok((specs, mins, maxs))
    }

    /// Returns the (minimum, maximum) intrinsic width of a node, including horizontal margins.
    fn measure_min_max(
        &self,
        node: &'a ContentNode,
        style: &ResolvedStyle,
    ) -> Result<(f32, f32), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.text_min_max(&[(s.clone(), style.clone())], style),
            ContentNode::Number(n) => self.text_min_max(&[(n.to_string(), style.clone())], style),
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
                    self.text_min_max(&runs, &s)?
                } else if let Some(ref stack) = obj.stack {
                    let mut out = (0.0f32, 0.0f32);
                    for child in stack {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0.max(a), out.1.max(b));
                    }
                    out
                } else if let Some(ref cols) = obj.columns {
                    // pdfmake ColumnCalculator.measureMinMax
                    let gap = s.column_gap * cols.len().saturating_sub(1) as f32;
                    let (specs, mins, maxs) = self.column_measures(cols, &s)?;
                    let mut out = (gap, gap);
                    let mut star = (0.0f32, 0.0f32, 0usize);
                    for (i, spec) in specs.iter().enumerate() {
                        match spec {
                            table::ColSpec::Fill => {
                                star = (star.0.max(mins[i]), star.1.max(maxs[i]), star.2 + 1)
                            }
                            table::ColSpec::Fixed(w) => out = (out.0 + w, out.1 + w),
                            _ => out = (out.0 + mins[i], out.1 + maxs[i]),
                        }
                    }
                    (
                        out.0 + star.0 * star.2 as f32,
                        out.1 + star.1 * star.2 as f32,
                    )
                } else if let Some(items) = obj.ul.as_ref().or(obj.ol.as_ref()) {
                    let mut out = (0.0f32, 0.0f32);
                    for child in items {
                        let (a, b) = self.measure_min_max(child, &s)?;
                        out = (out.0.max(a), out.1.max(b));
                    }
                    let gap = self.list_markers(obj, items, obj.ol.is_some(), &s)?.0;
                    (out.0 + gap, out.1 + gap)
                } else if let Some(ref table) = obj.table {
                    self.measure_table(table, obj.layout.as_ref(), &s)?
                } else if obj.image.is_some() || obj.svg.is_some() {
                    let (_, data) = self.load_image(obj)?;
                    let w = image_box(obj, &data).0;
                    (w, w)
                } else if let Some(ref vectors) = obj.canvas {
                    let w = canvas::measure(vectors).0;
                    (w, w)
                } else if obj.qr.is_some() {
                    let w = qr_code(obj)?.size;
                    (w, w)
                } else if obj.attachment.is_some() {
                    let w = fixed_dimension(&obj.width).unwrap_or(7.0);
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
        // pdfmake: images and SVGs link only with their own `link*` properties.
        if let Some(targets) = LinkTargets::merge(
            None,
            obj.link.as_ref(),
            obj.link_to_page,
            obj.link_to_destination.as_ref(),
        ) {
            let rect = if clip {
                [x, y, w, h]
            } else {
                [x + draw[0], y + draw[1], draw[2], draw[3]]
            };
            self.push_link(rect, targets);
        }
        // pdfmake renders `linkToFile` for images only.
        if let (Some(file), Some(_)) = (&obj.link_to_file, &obj.image) {
            let rect = [x + draw[0], y + draw[1], draw[2], draw[3]];
            self.push_item(PageItem::Attachment(PositionedAttachment {
                rect,
                file: file.clone(),
                icon: None,
                appearance_bbox: Some(rect),
            }));
        }
        self.cursor_y += h;
        Ok(())
    }

    fn push_link(&mut self, rect: [f32; 4], targets: Rc<LinkTargets>) {
        if !targets.is_empty() {
            self.push_item(PageItem::Link(LinkArea { rect, targets }));
        }
    }

    /// pdfmake `ElementWriter.addCanvas`: the canvas moves to the next page when it does not
    /// fit, is an error when it is taller than a whole page, and is aligned by its measured
    /// width (without margins, as pdfmake after 0.3.15).
    /// pdfmake `addQr`: the code's background square and one square per dark module, placed
    /// like a canvas.
    fn layout_qr(
        &mut self,
        obj: &ContentObject,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let code = qr_code(obj)?;
        self.ensure_space(code.size)?;
        let offset = match style.alignment {
            Alignment::Right => self.area_width - code.size,
            Alignment::Center => (self.area_width - code.size) / 2.0,
            Alignment::Left | Alignment::Justify => 0.0,
        };
        let (x, y) = (self.area_left + offset, self.cursor_y);
        let square = |sx: f32, sy: f32, w: f32, color: Color| PositionedVector {
            path: vec![PathOp::Rect(x + sx, y + sy, w, w)],
            fill: Some(Paint::Solid(color)),
            stroke: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            line_width: 1.0,
            dash: None,
            line_join: 0,
            line_cap: 0,
        };
        self.push_item(PageItem::Vector(square(
            0.0,
            0.0,
            code.size,
            code.background,
        )));
        let (m, pad) = (code.module, code.module * code.padding);
        for (i, row) in code.matrix.iter().enumerate() {
            for (j, &dark) in row.iter().enumerate() {
                if dark {
                    let v = square(m * j as f32 + pad, m * i as f32 + pad, m, code.foreground);
                    self.push_item(PageItem::Vector(v));
                }
            }
        }
        self.cursor_y += code.size;
        Ok(())
    }

    fn layout_canvas(
        &mut self,
        vectors: &[crate::model::CanvasVector],
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let (w, h) = canvas::measure(vectors);
        self.ensure_space(h)?;
        if self.cursor_y + h > self.max_y() && !self.no_break {
            return Err(PdfMakeError::InvalidDocument(
                "Content cannot fit on a page within the available space.".into(),
            ));
        }
        let offset = match style.alignment {
            Alignment::Right => self.area_width - w,
            Alignment::Center => (self.area_width - w) / 2.0,
            Alignment::Left | Alignment::Justify => 0.0,
        };
        let (x, y) = (self.area_left + offset, self.cursor_y);
        for v in vectors {
            if let Some(placed) = canvas::position(v, x, y) {
                self.push_item(PageItem::Vector(placed));
            }
        }
        self.cursor_y += h;
        Ok(())
    }

    /// pdfmake `TextInlines.buildInlines` min/max: min = widest inline without its leading and
    /// trailing spaces; max = widest explicit line without its first leading and last trailing
    /// spaces. Uses the same inlines (and word cache) as [`Self::layout_inline_runs`].
    fn text_min_max(
        &self,
        runs: &[(String, ResolvedStyle)],
        node_style: &ResolvedStyle,
    ) -> Result<(f32, f32), PdfMakeError> {
        let sized;
        let runs = match sized_runs(runs) {
            Some(r) => {
                sized = r;
                &sized[..]
            }
            None => runs,
        };
        let fonts = runs
            .iter()
            .map(|(_, s)| self.font_for(s))
            .collect::<Result<Vec<_>, _>>()?;
        let mut min_w = 0.0f32;
        let mut max_w = 0.0f32;
        // (width so far, leading cut of the line's first inline)
        let mut line: Option<(f32, f32)> = None;
        for item in self.inline_items(runs, &fonts) {
            match item {
                InlineItem::Word(w) => {
                    min_w = min_w.max((w.width - w.leading - w.trailing).max(0.0));
                    let (width, lead) = line.get_or_insert((0.0, w.leading));
                    *width += w.width;
                    max_w = max_w.max((*width - *lead - w.trailing).max(0.0));
                }
                InlineItem::Break(_) => line = None,
            }
        }
        // pdfmake: a `noWrap` text node is as wide as its widest line.
        if node_style.no_wrap {
            min_w = max_w;
        }
        Ok((min_w, max_w.max(min_w)))
    }

    /// Computes the list gap (pdfmake: width of `"9. "`, or the widest ordered marker)
    /// and the marker of each item (`None` for nested lists and `type: none`).
    fn list_markers(
        &self,
        obj: &ContentObject,
        items: &'a [ContentNode],
        ordered: bool,
        style: &ResolvedStyle,
    ) -> Result<(f32, Vec<Option<MarkerKind>>), PdfMakeError> {
        let mut gap = self.measure_run("9. ", style)?.0;
        let is_list = |n: &ContentNode| matches!(n, ContentNode::Object(o) if o.ul.is_some() || o.ol.is_some());
        let item_type = |n: &'a ContentNode| match n {
            ContentNode::Object(o) => o.item_list_type,
            _ => None,
        };
        let list_type = obj.list_type;
        let mut markers = Vec::with_capacity(items.len());

        if ordered {
            let reversed = obj.reversed.unwrap_or(false);
            let mut counter = obj.start.unwrap_or_else(|| {
                if reversed {
                    items.iter().filter(|n| !is_list(n)).count() as i32
                } else {
                    1
                }
            });
            for item in items {
                if is_list(item) {
                    markers.push(None);
                    continue;
                }
                let value = match item {
                    ContentNode::Object(o) => o.counter.unwrap_or(counter),
                    _ => counter,
                };
                let kind = item_type(item).or(list_type).unwrap_or(ListType::Decimal);
                let text = ordered_marker_text(value, kind, obj.separator.as_ref());
                if let Some(ref t) = text {
                    gap = gap.max(self.measure_run(t, style)?.0);
                }
                markers.push(text.map(MarkerKind::Text));
                counter += if reversed { -1 } else { 1 };
            }
        } else {
            for item in items {
                markers.push(if is_list(item) {
                    None
                } else {
                    match item_type(item).or(list_type).unwrap_or(ListType::Disc) {
                        ListType::None => None,
                        ListType::Circle => Some(MarkerKind::Circle),
                        ListType::Square => Some(MarkerKind::Square),
                        _ => Some(MarkerKind::Disc),
                    }
                });
            }
        }
        Ok((gap, markers))
    }

    fn layout_list(
        &mut self,
        obj: &'a ContentObject,
        items: &'a [ContentNode],
        ordered: bool,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let (gap, markers) = self.list_markers(obj, items, ordered, style)?;
        let mut marker_style = style.clone();
        if let Some(c) = obj.marker_color.as_ref().and_then(ColorSpec::color) {
            marker_style.color = c;
        }

        let saved = (self.area_left, self.area_width, self.col_dx, self.col_dw);
        let list_left = self.area_left;
        self.area_left += gap;
        self.area_width = (self.area_width - gap).max(1.0);

        for (item, marker) in items.iter().zip(markers) {
            let depth = self.pending_markers.len();
            if let Some(kind) = marker {
                let mut ms = marker_style.clone();
                if let ContentNode::Object(o) = item {
                    if let Some(c) = o.marker_color.as_ref().and_then(ColorSpec::color) {
                        ms.color = c;
                    }
                }
                self.pending_markers.push(PendingMarker {
                    kind,
                    style: ms,
                    list_left: list_left + self.col_dx - saved.2,
                });
            }
            self.layout_node(item, style)?;
            self.pending_markers.truncate(depth);
        }

        (self.area_left, self.area_width) = self.shifted_area(saved.0, saved.1, saved.2, saved.3);
        Ok(())
    }

    /// Draws pending list markers next to a text line starting at `line_top`.
    fn emit_markers(&mut self, line_top: f32, line_ascender: f32) -> Result<(), PdfMakeError> {
        if self.pending_markers.is_empty() {
            return Ok(());
        }
        let markers = std::mem::take(&mut self.pending_markers);
        for m in markers {
            let fs = m.style.font_size;
            let (_, line_h, asc) = self.measure_run("9", &m.style)?;
            let color = m.style.color;
            match m.kind {
                MarkerKind::Disc | MarkerKind::Circle => {
                    let r = fs / 6.0;
                    let filled = matches!(m.kind, MarkerKind::Disc);
                    self.push_item(PageItem::Ellipse(PositionedEllipse {
                        cx: m.list_left + r,
                        cy: line_top + asc - fs / 3.0,
                        rx: r,
                        ry: r,
                        fill: filled.then_some(color),
                        stroke: (!filled).then_some(color),
                        line_width: 1.0,
                    }));
                }
                MarkerKind::Square => {
                    let size = fs / 3.0;
                    self.push_item(PageItem::Rect(PositionedRect {
                        x: m.list_left,
                        y: line_top + asc - fs / 3.0 - size / 2.0,
                        width: size,
                        height: size,
                        color,
                        opacity: 1.0,
                        pattern: None,
                    }));
                }
                MarkerKind::Text(text) => {
                    let run = self.shape_for_style(&text, &m.style)?;
                    self.push_item(PageItem::Text(PositionedSpan {
                        x: m.list_left,
                        y_baseline: line_top + line_ascender,
                        width: run.width,
                        height: line_h,
                        ascender: asc,
                        run_height: line_h,
                        run_ascender: asc,
                        text,
                        shaped: run.glyphs,
                        font_name: m.style.font.clone(),
                        font_style: m.style.font_style(),
                        font_size: fs,
                        color,
                        background: None,
                        decoration: None,
                        decoration_style: DecorationStyle::Solid,
                        decoration_color: color,
                        decoration_thickness: None,
                        opacity: 1.0,
                        baseline_shift: 0.0,
                        page_ref: None,
                    }));
                }
            }
        }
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
                self.layout_inline_runs(&inline_runs, style, false)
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

    /// pdfmake inlines of `runs` (UAX #14 segments with their widths and leading/trailing
    /// space cuts, `noNewLine` glue across runs) and `\n` breaks.
    fn inline_items(
        &self,
        runs: &[(String, ResolvedStyle)],
        fonts: &[Rc<CachedFont<'a>>],
    ) -> Vec<InlineItem> {
        let width_of =
            |text: &str, run: usize| self.shaped_run(text, &runs[run].1, &fonts[run]).width;
        let mut items: Vec<InlineItem> = Vec::new();
        for (ri, (text, style)) in runs.iter().enumerate() {
            let mut base = 0;
            for (pi, piece) in text.split('\n').enumerate() {
                if pi > 0 {
                    items.push(InlineItem::Break(ri));
                }
                // pdfmake `splitWords`: `noWrap` text is one inline, `break-all` text one
                // inline per character, other text one per UAX #14 segment.
                let ranges: Vec<std::ops::Range<usize>> = if style.no_wrap {
                    std::iter::once(0..piece.len())
                        .filter(|r| !r.is_empty())
                        .collect()
                } else if style.break_all {
                    piece
                        .char_indices()
                        .map(|(i, c)| i..i + c.len_utf8())
                        .collect()
                } else {
                    shaping::segment_ranges(piece).collect()
                };
                for r in ranges {
                    let seg = &piece[r.clone()];
                    let core = seg.trim_end_matches([' ', '\t', '\r']);
                    let rest = seg.trim_start_matches([' ', '\t']);
                    items.push(InlineItem::Word(InlineWord {
                        run: ri,
                        range: base + r.start..base + r.end,
                        width: width_of(seg, ri),
                        trailing: if core.len() < seg.len() && !style.preserve_trailing_spaces {
                            width_of(&seg[core.len()..], ri)
                        } else {
                            0.0
                        },
                        leading: if rest.len() < seg.len() && !style.preserve_leading_spaces {
                            width_of(&seg[..seg.len() - rest.len()], ri)
                        } else {
                            0.0
                        },
                        glue: false,
                    }));
                }
                base += piece.len() + 1;
            }
        }
        // pdfmake `leadingIndent`: the first inline of the text starts further right.
        if let Some((_, first)) = runs.first() {
            if first.leading_indent != 0.0 {
                if let Some(InlineItem::Word(w)) = items.first_mut() {
                    w.leading -= first.leading_indent;
                }
            }
        }
        // pdfmake `noNewLine`: no break opportunity between the last word of a run and the
        // first word of the next one.
        for i in 1..items.len() {
            if let (InlineItem::Word(a), InlineItem::Word(b)) = (&items[i - 1], &items[i]) {
                if a.run != b.run {
                    let before = &runs[a.run].0[a.range.clone()];
                    let after = &runs[b.run].0[b.range.clone()];
                    let glue = !shaping::can_break_between(before, after);
                    if let InlineItem::Word(a) = &mut items[i - 1] {
                        a.glue = glue;
                    }
                }
            }
        }
        items
    }

    /// Lays out styled text runs the way pdfmake's `LineBreaker` does: the text is split into
    /// inlines (UAX #14 segments: a word with its trailing spaces, per run), lines are filled
    /// greedily, trailing spaces of a line's last inline and leading spaces of its first one do
    /// not count (`trailingCut` / `leadingCut`), inlines joined across runs without a break
    /// opportunity stay together (`noNewLine`), and justified lines spread the free width
    /// between inlines. `blank_if_empty`: an empty text still takes one line.
    fn layout_inline_runs(
        &mut self,
        runs: &[(String, ResolvedStyle)],
        para_style: &ResolvedStyle,
        blank_if_empty: bool,
    ) -> Result<(), PdfMakeError> {
        if runs.is_empty() {
            return Ok(());
        }
        let sized;
        let runs = match sized_runs(runs) {
            Some(r) => {
                sized = r;
                &sized[..]
            }
            None => runs,
        };
        let fonts = runs
            .iter()
            .map(|(_, s)| self.font_for(s))
            .collect::<Result<Vec<_>, _>>()?;
        let metrics = runs
            .iter()
            .map(|(_, s)| self.measure_run("", s).map(|(_, h, a)| (h, a)))
            .collect::<Result<Vec<_>, _>>()?;

        // 1. Inlines and forced line ends.
        let mut items = self.inline_items(runs, &fonts);

        // pdfmake reflows the rest of the text after moving to a snaking column.
        let mut start = 0;
        'reflow: loop {
            // 2. Line breaking.
            let max_width = self.area_width;
            let mut lines: Vec<InlineLine> = Vec::new();
            let mut cur: Vec<usize> = Vec::new();
            let (mut cur_w, mut leading_cut, mut force_continue) = (0.0f32, 0.0f32, false);
            let mut last_trailing = 0.0f32;
            let mut i = start;
            let mut line_start = start;
            while i < items.len() {
                match &items[i] {
                    InlineItem::Break(run) => {
                        lines.push(InlineLine {
                            start: line_start,
                            words: std::mem::take(&mut cur),
                            last_in_paragraph: true,
                            blank_run: *run,
                        });
                        line_start = i + 1;
                        cur_w = 0.0;
                        force_continue = false;
                    }
                    InlineItem::Word(w) => {
                        let fits = cur.is_empty() || force_continue || {
                            let (mut iw, mut cut) = (w.width, w.trailing);
                            if w.glue {
                                for next in &items[i + 1..] {
                                    let InlineItem::Word(n) = next else { break };
                                    iw += n.width;
                                    cut += n.trailing;
                                    if !n.glue {
                                        break;
                                    }
                                }
                            }
                            cur_w + iw - leading_cut - cut <= max_width + LINE_WIDTH_EPSILON
                        };
                        if !fits {
                            lines.push(InlineLine {
                                start: line_start,
                                words: std::mem::take(&mut cur),
                                last_in_paragraph: false,
                                blank_run: w.run,
                            });
                            line_start = i;
                            cur_w = 0.0;
                            // The inline starts the next line.
                            continue;
                        }
                        // pdfmake hard wrap against the width left on the line (all of it on an
                        // empty line; an inline glued to the previous one may get less).
                        let used = if cur.is_empty() {
                            0.0
                        } else {
                            cur_w - leading_cut - last_trailing
                        };
                        let hard = self.hard_wrap(runs, &fonts, &mut items, i, max_width - used);
                        let InlineItem::Word(w) = &items[i] else {
                            unreachable!("hard_wrap keeps the word")
                        };
                        if cur.is_empty() {
                            leading_cut = w.leading;
                        }
                        cur.push(i);
                        cur_w += w.width;
                        last_trailing = w.trailing;
                        // pdfmake: `isForceContinue = inline.noNewLine && !isHardWrap`.
                        force_continue = w.glue && !hard;
                    }
                }
                i += 1;
            }
            if !cur.is_empty() {
                lines.push(InlineLine {
                    start: line_start,
                    words: cur,
                    last_in_paragraph: true,
                    blank_run: 0,
                });
            } else if lines.is_empty() && blank_if_empty && start == 0 {
                lines.push(InlineLine {
                    start: 0,
                    words: Vec::new(),
                    last_in_paragraph: true,
                    blank_run: 0,
                });
            }

            // 3. Placement.
            let word = |i: usize| match &items[i] {
                InlineItem::Word(w) => w,
                InlineItem::Break(_) => unreachable!("lines only hold words"),
            };
            for line in &lines {
                if line.words.is_empty() {
                    let (h, asc) = metrics[line.blank_run];
                    let area = (self.area_left, self.area_width);
                    self.ensure_space(h)?;
                    if (self.area_left, self.area_width) != area {
                        start = line.start;
                        continue 'reflow;
                    }
                    let top = self.cursor_y;
                    self.emit_markers(top, asc)?;
                    self.cursor_y += h;
                    continue;
                }
                let words: Vec<&InlineWord> = line.words.iter().map(|&i| word(i)).collect();
                let (line_h, asc) = words.iter().fold((0.0f32, 0.0f32), |(h, a), w| {
                    let (wh, wa) = metrics[w.run];
                    (h.max(wh), a.max(wa))
                });
                let lead = words[0].leading;
                let last = words.len() - 1;
                let line_w =
                    words.iter().map(|w| w.width).sum::<f32>() - lead - words[last].trailing;
                // pdfmake `alignLine`: justification widens the gaps between inlines, except after
                // an inline glued to the next one and after a whitespace-only first inline.
                let first_blank = lead > 0.0
                    && runs[words[0].run].0[words[0].range.clone()]
                        .trim()
                        .is_empty();
                let gap_after: Vec<bool> = (0..words.len())
                    .map(|i| i < last && !words[i].glue && !(i == 0 && first_blank))
                    .collect();
                let gaps = gap_after.iter().filter(|g| **g).count();
                let extra = if para_style.alignment == Alignment::Justify
                    && !line.last_in_paragraph
                    && gaps > 0
                {
                    ((self.area_width - line_w) / gaps as f32).max(0.0)
                } else {
                    0.0
                };
                let gap = |i: usize| if gap_after[i] { extra } else { 0.0 };
                let x0 = match para_style.alignment {
                    Alignment::Left | Alignment::Justify => self.area_left,
                    Alignment::Center => {
                        self.area_left + ((self.area_width - line_w) * 0.5).max(0.0)
                    }
                    Alignment::Right => self.area_left + (self.area_width - line_w).max(0.0),
                } - lead;

                let area = (self.area_left, self.area_width);
                self.ensure_space(line_h)?;
                if (self.area_left, self.area_width) != area {
                    start = line.start;
                    continue 'reflow;
                }
                let line_top = self.cursor_y;
                self.emit_markers(line_top, asc)?;
                let y_baseline = self.cursor_y + asc;

                // One span per group of consecutive inlines from the same run.
                let mut x = x0;
                let mut k = 0;
                while k < words.len() {
                    let run = words[k].run;
                    let mut end = k + 1;
                    while end < words.len() && words[end].run == run {
                        end += 1;
                    }
                    let (text, style) = &runs[run];
                    let font = &fonts[run];
                    let (run_height, run_ascender) = metrics[run];
                    let shift = style.baseline_shift();
                    if k == 0 {
                        // pdfmake: the node's first line is its `id` destination (and outline
                        // entry), at the top of the line's first inline.
                        let y = y_baseline + shift - run_ascender;
                        if let Some(name) = self.pending_destination.take() {
                            self.push_item(PageItem::Destination(NamedDestination {
                                name: name.to_string(),
                                x,
                                y,
                            }));
                        }
                        if let Some(src) = self.pending_outline.take() {
                            self.push_item(PageItem::Outline(OutlineEntry {
                                id: src.id.clone().filter(|id| !id.is_empty()),
                                parent_id: src.outline_parent_id.clone(),
                                title: src.outline_text.clone().unwrap_or_else(|| {
                                    src.text
                                        .as_deref()
                                        .and_then(flatten_text)
                                        .unwrap_or_default()
                                }),
                                expanded: src.outline_expanded == Some(true),
                                x,
                                y,
                            }));
                        }
                    }
                    let span_end = end - 1 == last && !style.preserve_trailing_spaces;
                    let mut span_text = &text[words[k].range.start..words[end - 1].range.end];
                    if span_end {
                        span_text = span_text.trim_end_matches([' ', '\t', '\r']);
                    }
                    let (glyphs, width) = if shaping::has_rtl(span_text) {
                        let run = self.shape_for_style(span_text, style)?;
                        (run.glyphs, run.width)
                    } else {
                        let mut glyphs = Vec::new();
                        let mut width = 0.0f32;
                        for (j, w) in words[k..end].iter().enumerate() {
                            let mut seg = &text[w.range.clone()];
                            if span_end && k + j == last {
                                seg = seg.trim_end_matches([' ', '\t', '\r']);
                            }
                            let shaped = self.shaped_run(seg, style, font);
                            let start = glyphs.len();
                            glyphs.extend_from_slice(&shaped.glyphs);
                            width += shaped.width;
                            let extra = gap(k + j);
                            if extra > 0.0 {
                                // Justification: widen the gap after this inline.
                                if let Some(g) = glyphs[start..].last_mut() {
                                    g.x_advance += extra;
                                }
                                width += extra;
                            }
                        }
                        (glyphs, width)
                    };
                    self.push_item(PageItem::Text(PositionedSpan {
                        x,
                        y_baseline,
                        width,
                        height: line_h,
                        ascender: asc,
                        run_height,
                        run_ascender,
                        text: span_text.to_string(),
                        shaped: glyphs,
                        font_name: style.font.clone(),
                        font_style: style.font_style(),
                        font_size: style.font_size,
                        color: style.color,
                        background: style.background.clone(),
                        decoration: style.decoration,
                        decoration_style: style.decoration_style.unwrap_or(DecorationStyle::Solid),
                        decoration_color: style.decoration_color.unwrap_or(style.color),
                        decoration_thickness: style.decoration_thickness,
                        opacity: style.opacity,
                        baseline_shift: shift,
                        page_ref: style.page_ref.as_ref().map(|target| {
                            Box::new(PageRef {
                                target: target.clone(),
                                style: style.clone(),
                            })
                        }),
                    }));
                    let advance = (k..end).map(|i| words[i].width + gap(i)).sum::<f32>();
                    if let Some(ref targets) = style.links {
                        // pdfkit: from the top of the inline, as tall as the font's line height
                        // without the `lineHeight` factor, and as wide as the inline text including
                        // a trailing space (also at the end of a line).
                        let font_height = run_height / style.line_height.max(f32::EPSILON);
                        self.push_link(
                            [x, y_baseline + shift - run_ascender, advance, font_height],
                            targets.clone(),
                        );
                    }
                    x += advance;
                    k = end;
                }
                self.cursor_y += line_h;
            }
            break;
        }
        Ok(())
    }

    /// pdfmake `addWatermark`: the text centered on the page, rotated by `angle` (default: the
    /// page diagonal), at the biggest font size whose rotated box fits the page unless a size
    /// is given. Only `font`, `bold` and `italics` style the text.
    fn watermark(
        &self,
        w: &Watermark,
        base: &ResolvedStyle,
        size: PageSize,
    ) -> Result<PositionedWatermark, PdfMakeError> {
        let text = w.text.as_deref().unwrap_or_default();
        let mut style = base.clone();
        style.font = w.font.clone().unwrap_or_else(|| base.font.clone());
        style.bold = w.bold.unwrap_or(false);
        style.italics = w.italics.unwrap_or(false);
        style.character_spacing = 0.0;
        style.line_height = 1.0;
        let font = self.font_for(&style)?;
        let angle = w.angle.unwrap_or_else(|| {
            -((size.height as f64).atan2(size.width as f64).to_degrees() as f32)
        });
        let rad = angle as f64 * std::f64::consts::PI / -180.0;
        let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
        let mut measure = |font_size: f64| {
            style.font_size = font_size as f32;
            let width = self.shaped_run(text, &style, &font).width as f64;
            let height = font.metrics.line_height_pt(style.font_size, 1.0) as f64;
            (width, height)
        };
        let font_size = match w.font_size {
            Some(Dimension::Fixed(v)) if v != 0.0 => v as f64,
            _ => {
                let (pw, ph) = (size.width as f64, size.height as f64);
                let (mut a, mut b) = (0.0f64, 1000.0f64);
                let mut c = (a + b) / 2.0;
                while (a - b).abs() > 1.0 {
                    let (tw, th) = measure(c);
                    let (rw, rh) = (th * sin + tw * cos, tw * sin + th * cos);
                    if rw > pw || (rw < pw && rh > ph) {
                        b = c;
                    } else if rw < pw {
                        a = c;
                    } else {
                        break;
                    }
                    c = (a + b) / 2.0;
                }
                c
            }
        };
        let (width, height) = measure(font_size);
        let shaped = self.shaped_run(text, &style, &font);
        let ascender = font.metrics.ascender_pt(style.font_size);
        let top = size.height / 2.0 - height as f32 / 2.0;
        let color = w
            .color
            .as_ref()
            .and_then(ColorSpec::color)
            .unwrap_or(Color::BLACK);
        Ok(PositionedWatermark {
            span: PositionedSpan {
                x: size.width / 2.0 - width as f32 / 2.0,
                y_baseline: top + ascender,
                width: width as f32,
                height: height as f32,
                ascender,
                run_height: height as f32,
                run_ascender: ascender,
                text: text.to_string(),
                shaped: shaped.glyphs.clone(),
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color,
                background: None,
                decoration: None,
                decoration_style: DecorationStyle::Solid,
                decoration_color: color,
                decoration_thickness: None,
                opacity: w.opacity.unwrap_or(0.6).clamp(0.0, 1.0),
                baseline_shift: 0.0,
                page_ref: None,
            },
            angle,
        })
    }

    /// pdfmake 0.3 hard wrap: an inline wider than the (empty) line is split after the most
    /// characters that fit, unless it is `noWrap`. Both parts keep the inline's space cuts and
    /// the second keeps its `noNewLine` glue, as pdfmake's `cloneInline` does.
    fn hard_wrap(
        &self,
        runs: &[(String, ResolvedStyle)],
        fonts: &[Rc<CachedFont<'a>>],
        items: &mut Vec<InlineItem>,
        i: usize,
        max_width: f32,
    ) -> bool {
        let InlineItem::Word(w) = &items[i] else {
            return false;
        };
        let (text, style) = &runs[w.run];
        if style.no_wrap || w.width <= max_width + LINE_WIDTH_EPSILON {
            return false;
        }
        let seg = &text[w.range.clone()];
        let starts: Vec<usize> = seg.char_indices().map(|(b, _)| b).collect();
        if starts.len() < 2 {
            return false;
        }
        let end_of = |n: usize| starts.get(n).copied().unwrap_or(seg.len());
        let width_of = |t: &str| self.shaped_run(t, style, &fonts[w.run]).width;
        let (mut lo, mut hi, mut fit) = (1, starts.len(), 1);
        while lo <= hi {
            let mid = (lo + hi) / 2;
            if width_of(&seg[..end_of(mid)]) <= max_width + LINE_WIDTH_EPSILON {
                fit = mid;
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
        if fit >= starts.len() {
            return false;
        }
        let split = w.range.start + end_of(fit);
        let mut first = w.clone();
        let mut second = w.clone();
        first.range = w.range.start..split;
        first.width = width_of(&text[first.range.clone()]);
        first.glue = false;
        second.range = split..w.range.end;
        second.width = width_of(&text[second.range.clone()]);
        items[i] = InlineItem::Word(first);
        items.insert(i + 1, InlineItem::Word(second));
        true
    }

    /// The font for `style` (see [`FontRegistry::resolve`]). Faces are parsed once per engine.
    fn font_for(&self, style: &ResolvedStyle) -> Result<Rc<CachedFont<'a>>, PdfMakeError> {
        let font_style = style.font_style();
        // Few distinct (family, style) pairs per document: a short list beats resolving the
        // family and VFS file through two string-keyed maps on every measurement.
        if let Some((_, _, f)) = self
            .font_cache
            .borrow()
            .by_style
            .iter()
            .find(|(name, s, _)| *s == font_style && *name == style.font)
        {
            return Ok(f.clone());
        }
        let font = self.resolve_font_uncached(style)?;
        self.font_cache
            .borrow_mut()
            .by_style
            .push((style.font.clone(), font_style, font.clone()));
        Ok(font)
    }

    fn resolve_font_uncached(
        &self,
        style: &ResolvedStyle,
    ) -> Result<Rc<CachedFont<'a>>, PdfMakeError> {
        let source = self
            .fonts
            .resolve(&style.font, style.font_style(), self.vfs)?;
        let id = match source {
            FontSource::File { bytes, .. } => bytes.as_ptr() as usize,
            FontSource::Standard(font) => font as *const StandardFont as usize,
        };
        if let Some(f) = self.font_cache.borrow().faces.get(&id) {
            return Ok(f.clone());
        }
        let (face, metrics) = match source {
            FontSource::File { bytes, .. } => (
                FontFace::TrueType(shaping::ShapingFace::new(bytes)?),
                FontMetrics::parse(bytes)?,
            ),
            FontSource::Standard(font) => (FontFace::Standard(font), font.metrics()),
        };
        let font = Rc::new(CachedFont { id, face, metrics });
        self.font_cache.borrow_mut().faces.insert(id, font.clone());
        Ok(font)
    }

    /// Shapes `text` as one run; runs of short strings (words) are cached.
    fn shaped_run(
        &self,
        text: &str,
        style: &ResolvedStyle,
        font: &Rc<CachedFont<'a>>,
    ) -> Rc<shaping::ShapedRun> {
        let shape = || {
            Rc::new(match &font.face {
                FontFace::TrueType(face) => shape_text_with_features(
                    text,
                    Some(face),
                    style.font_size,
                    style.character_spacing,
                    &style.font_features,
                ),
                FontFace::Standard(standard) => shaping::shape_text_standard(
                    text,
                    standard,
                    style.font_size,
                    style.character_spacing,
                ),
            })
        };
        if text.len() > MAX_CACHED_RUN_LEN {
            return shape();
        }
        let key = (
            font.id,
            style.font_size.to_bits(),
            style.character_spacing.to_bits(),
            style.font_features.clone(),
        );
        if let Some(run) = self
            .font_cache
            .borrow()
            .runs
            .get(&key)
            .and_then(|m| m.get(text))
        {
            return run.clone();
        }
        let run = shape();
        self.font_cache
            .borrow_mut()
            .runs
            .entry(key)
            .or_default()
            .insert(text.into(), run.clone());
        run
    }

    /// Shapes `text` the way pdfmake measures and draws it: word by word (each UAX #14
    /// segment, a word with its trailing spaces, is shaped once and cached). Short text and
    /// text with right-to-left characters (which needs bidi reordering) is shaped whole.
    fn segment_runs(
        &self,
        text: &str,
        style: &ResolvedStyle,
        font: &Rc<CachedFont<'a>>,
    ) -> Vec<Rc<shaping::ShapedRun>> {
        if text.len() <= MAX_CACHED_RUN_LEN || shaping::has_rtl(text) {
            return vec![self.shaped_run(text, style, font)];
        }
        shaping::segments(text)
            .map(|seg| self.shaped_run(seg, style, font))
            .collect()
    }

    fn shape_for_style(
        &self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<shaping::ShapedRun, PdfMakeError> {
        let font = self.font_for(style)?;
        let runs = self.segment_runs(text, style, &font);
        if let [run] = runs.as_slice() {
            return Ok(shaping::ShapedRun::clone(run));
        }
        let mut out = shaping::ShapedRun {
            glyphs: Vec::with_capacity(runs.iter().map(|r| r.glyphs.len()).sum()),
            width: 0.0,
            is_rtl: false,
        };
        for run in &runs {
            out.glyphs.extend_from_slice(&run.glyphs);
            out.width += run.width;
        }
        Ok(out)
    }

    /// `(width, line height, ascender)` of `text` (width: sum of its words, see
    /// [`Self::segment_runs`]).
    fn measure_run(
        &self,
        text: &str,
        style: &ResolvedStyle,
    ) -> Result<(f32, f32, f32), PdfMakeError> {
        let font = self.font_for(style)?;
        let line_h = font
            .metrics
            .line_height_pt(style.font_size, style.line_height);
        let ascender = font.metrics.ascender_pt(style.font_size);
        let width = self
            .segment_runs(text, style, &font)
            .iter()
            .map(|r| r.width)
            .sum();
        Ok((width, line_h, ascender))
    }

    fn layout_text(&mut self, text: &str, style: &ResolvedStyle) -> Result<(), PdfMakeError> {
        self.layout_inline_runs(&[(text.to_string(), style.clone())], style, true)
    }
}

/// An encoded QR code with pdfmake's sizing (`qrEnc.buildCanvas`).
struct QrCode {
    matrix: Vec<Vec<bool>>,
    /// Module size: `floor(fit / modules)`, or 5.
    module: f32,
    /// Quiet zone in modules.
    padding: f32,
    size: f32,
    background: Color,
    foreground: Color,
}

fn qr_code(obj: &ContentObject) -> Result<QrCode, PdfMakeError> {
    let data = obj.qr.as_deref().unwrap_or_default();
    let options = crate::qr::QrOptions {
        version: obj.version,
        ecc_level: obj.ecc_level.as_deref(),
        mode: obj.mode.as_deref(),
        mask: obj.mask,
    };
    let matrix = crate::qr::encode_matrix(data, &options)
        .map_err(|e| PdfMakeError::InvalidDocument(format!("QR code: {e}")))?;
    let n = matrix.len() as f32;
    let module = match obj.fit {
        Some(Fit::Size(fit)) if fit != 0.0 => (fit / n).floor(),
        _ => 5.0,
    };
    let padding = obj.padding.unwrap_or(0.0);
    let white = Color::rgb(255, 255, 255);
    Ok(QrCode {
        size: n * module + module * padding * 2.0,
        module,
        padding,
        matrix,
        background: obj
            .background_color()
            .and_then(Color::parse)
            .unwrap_or(white),
        foreground: obj
            .foreground
            .as_ref()
            .and_then(ColorSpec::color)
            .unwrap_or(Color::BLACK),
    })
}

/// `runs` with `sup` / `sub` font sizes applied (`None`: no run needs it).
fn sized_runs(runs: &[(String, ResolvedStyle)]) -> Option<Vec<(String, ResolvedStyle)>> {
    runs.iter().any(|(_, s)| s.sup || s.sub).then(|| {
        runs.iter()
            .map(|(t, s)| (t.clone(), s.for_run().into_owned()))
            .collect()
    })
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
    if let Some(Fit::Box([fw, fh])) = obj.fit {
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
    // pdfmake measureImageWithDimensions
    let ratio = iw / ih;
    let (nw, nh) = (fixed_dimension(&obj.width), fixed_dimension(&obj.height));
    let mut w = nw.unwrap_or_else(|| nh.map_or(iw, |h| h * ratio));
    let mut h = nh.unwrap_or_else(|| nw.map_or(ih, |w| w / ratio));
    if let Some(max) = obj.max_width.filter(|&m| m < w) {
        w = max;
        h = w / ratio;
    }
    if let Some(max) = obj.max_height.filter(|&m| m < h) {
        h = max;
        w = h * ratio;
    }
    if let Some(min) = obj.min_width.filter(|&m| m > w) {
        w = min;
        h = w / ratio;
    }
    if let Some(min) = obj.min_height.filter(|&m| m > h) {
        h = min;
        w = h * ratio;
    }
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
            } else if o.qr.is_some() {
                "qr"
            } else if o.attachment.is_some() {
                "attachment"
            } else {
                "unknown"
            }
        }
    }
}

/// pdfmake `buildOrderedMarker` text (including the trailing space), or `None` for `none`.
fn ordered_marker_text(
    counter: i32,
    kind: ListType,
    separator: Option<&ListSeparator>,
) -> Option<String> {
    let value = match kind {
        ListType::None => return None,
        ListType::UpperAlpha => alpha_label(counter, true),
        ListType::LowerAlpha => alpha_label(counter, false),
        ListType::UpperRoman if (1..=4999).contains(&counter) => roman_label(counter, true),
        ListType::LowerRoman if (1..=4999).contains(&counter) => roman_label(counter, false),
        _ => counter.to_string(),
    };
    Some(match separator {
        None => format!("{value}. "),
        Some(ListSeparator::Suffix(s)) if s.is_empty() => value,
        Some(ListSeparator::Suffix(s)) => format!("{value}{s} "),
        Some(ListSeparator::Wrap(parts)) => {
            let prefix = parts.first().cloned().flatten().unwrap_or_default();
            let suffix = parts.get(1).cloned().flatten().unwrap_or_default();
            format!("{prefix}{value}{suffix} ")
        }
    })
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
