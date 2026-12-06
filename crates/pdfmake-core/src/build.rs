//! Typed builders for writing documents in Rust, without JSON.
//!
//! They produce the same [`DocumentDefinition`] that a JSON document deserializes to, so
//! layout and output are identical either way. Lists of nodes of different types (content,
//! stacks, columns, table rows, text spans) are written with [`nodes!`].
//!
//! ```
//! use pdfmake_core::build::*;
//!
//! let doc = DocumentDefinition::new()
//!     .page_size(PageSize::A4)
//!     .default_style(Style::new().font_size(10.0))
//!     .footer_fn(|p| {
//!         text(format!("Page {} of {}", p.current_page, p.page_count))
//!             .center()
//!             .font_size(8.0)
//!     })
//!     .content(nodes![
//!         text("Invoice").font_size(18.0).bold(),
//!         text(nodes!["Due ", text("2026-08-16").bold()]).color(Color::hex(0x646464)),
//!         table([Dimension::Fill, Dimension::Auto])
//!             .header_row(["Item", "Amount"].map(|h| text(h).bold()))
//!             .row(nodes!["Consulting", text("120.00").right()])
//!             .layout(TableLayoutSpec::light_horizontal_lines())
//!             .margin_top(12.0),
//!     ]);
//! # let pdf = pdfmake_core::PdfMake::new().render(&doc).unwrap();
//! # assert_eq!(pdf.page_count(), 1);
//! ```
use std::sync::Arc;

pub use crate::callbacks::{PageBreakContext, PageInfo, TableNodeInfo};
pub use crate::model::{
    Alignment, AttachmentNode, AttachmentRef, CanvasColor, CanvasDash, CanvasKind, CanvasPoint,
    CanvasVector, CellProps, Color, ColorSpec, ColumnsNode, ContentInput, ContentNode,
    ContentObject, CornerRadius, Decoration, DecorationStyle, Dimension, DocumentDefinition,
    DocumentInfo, DynamicContent, FileSpec, Fit, Func, ImageContent, ImageCover, ImageNode,
    ImageSource, InlineTableLayout, LayoutColor, LayoutLineStyle, LayoutNumber, LineCap, LineJoin,
    LineStyle, ListNode, ListSeparator, ListType, NamedList, NodeKind, NodeProps, PageBreak,
    PageBreakBefore, PageMarginsSpec, PageOrientation, PageSize, PageSizeSpec, PatternDefinition,
    PdfPermissions, QrNode, SectionNode, Style, StyleRef, TableDefinition, TableHeights,
    TableLayoutSpec, TableNode, TableWidths, Toc, TocItem, VerticalAlignment, Watermark,
    WatermarkSpec, WordBreak,
};
pub use crate::{nodes, row};

/// `vec![ContentNode::from(a), ContentNode::from(b), ...]`: a list of nodes of different types
/// (a table row, text spans, stack items).
#[macro_export]
macro_rules! nodes {
    ($($x:expr),* $(,)?) => {
        ::std::vec![$($crate::model::ContentNode::from($x)),*]
    };
}

/// Same as [`nodes!`], for table rows.
#[macro_export]
macro_rules! row {
    ($($x:expr),* $(,)?) => {
        $crate::nodes![$($x),*]
    };
}

/// A content object under construction. Converts into [`ContentNode`].
#[derive(Debug, Clone, Default)]
pub struct Node(pub Box<ContentObject>);

/// A table under construction. Converts into [`ContentNode`].
#[derive(Debug, Clone)]
pub struct Table {
    node: Node,
}

fn collect<T: Into<ContentNode>>(items: impl IntoIterator<Item = T>) -> Vec<ContentNode> {
    items.into_iter().map(Into::into).collect()
}

fn node(kind: NodeKind) -> Node {
    Node(Box::new(ContentObject::new(kind)))
}

fn list(ordered: bool, items: Vec<ContentNode>) -> Node {
    node(NodeKind::List(Box::new(ListNode {
        ordered,
        items,
        ..Default::default()
    })))
}

/// Text: a string, a number, or spans (`nodes!["plain ", text("bold").bold()]`).
pub fn text(content: impl Into<ContentNode>) -> Node {
    node(NodeKind::Text(Box::new(content.into())))
}

/// Nodes one below the other.
pub fn stack<T: Into<ContentNode>>(items: impl IntoIterator<Item = T>) -> Node {
    node(NodeKind::Stack(collect(items)))
}

/// Nodes side by side (set each column's `width`; the default is `*`).
pub fn columns<T: Into<ContentNode>>(items: impl IntoIterator<Item = T>) -> Node {
    node(NodeKind::Columns(ColumnsNode {
        columns: collect(items),
        snaking: None,
    }))
}

/// Bulleted list.
pub fn ul<T: Into<ContentNode>>(items: impl IntoIterator<Item = T>) -> Node {
    list(false, collect(items))
}

/// Numbered list.
pub fn ol<T: Into<ContentNode>>(items: impl IntoIterator<Item = T>) -> Node {
    list(true, collect(items))
}

/// Image: a data URL, a VFS file name, or a name from the document's `images`.
pub fn image(src: impl Into<String>) -> Node {
    node(NodeKind::Image(Box::new(ImageNode::new(
        ImageContent::Raster(src.into()),
    ))))
}

/// SVG markup.
pub fn svg(markup: impl Into<String>) -> Node {
    node(NodeKind::Image(Box::new(ImageNode::new(
        ImageContent::Svg(markup.into()),
    ))))
}

/// Vector drawing (see [`CanvasVector::rect`] and the other constructors).
pub fn canvas(vectors: impl IntoIterator<Item = CanvasVector>) -> Node {
    node(NodeKind::Canvas(vectors.into_iter().collect()))
}

/// A table with these column widths; add rows with [`Table::row`].
pub fn table<D: Into<Dimension>>(widths: impl IntoIterator<Item = D>) -> Table {
    Table {
        node: node(NodeKind::Table(Box::new(TableNode {
            table: TableDefinition {
                widths: Some(TableWidths::PerColumn(
                    widths.into_iter().map(Into::into).collect(),
                )),
                ..Default::default()
            },
            ..Default::default()
        }))),
    }
}

/// Empty text with a page break after it.
pub fn page_break() -> Node {
    text("").page_break_after()
}

/// A file attachment icon (7 x 18 points unless sized with [`Styled::width`] /
/// [`Styled::height`]): a name from [`DocumentDefinition::attachment`] or a [`FileSpec`].
pub fn attachment(file: impl Into<AttachmentRef>) -> Node {
    node(NodeKind::Attachment(Box::new(AttachmentNode {
        file: file.into(),
        icon: None,
    })))
}

/// A QR code of `data` (5 points per module unless [`Node::qr_fit`]; colored with
/// [`Styled::background`] and [`Node::foreground`]).
pub fn qr(data: impl Into<String>) -> Node {
    node(NodeKind::Qr(Box::new(QrNode {
        data: data.into(),
        ..Default::default()
    })))
}

/// A table of contents of the text nodes marked with [`Styled::toc_item`].
pub fn toc(toc: Toc) -> Node {
    node(NodeKind::Toc(Box::new(toc)))
}

/// The page number of the text node with this [`id`](Styled::id), linking to it.
pub fn page_reference(id: impl Into<String>) -> Node {
    node(NodeKind::PageReference(id.into()))
}

/// The text of the text node with this [`id`](Styled::id), linking to it.
pub fn text_reference(id: impl Into<String>) -> Node {
    node(NodeKind::TextReference(id.into()))
}

/// Table of contents builder: `Toc::new().title(text("Contents").bold())`.
impl Toc {
    pub fn new() -> Self {
        Self::default()
    }
    /// Lists the items marked with [`Styled::toc_item_in`] this id.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn title(mut self, title: impl Into<ContentNode>) -> Self {
        self.title = Some(Box::new(title.into()));
        self
    }
    /// Style of the entries (and of their page numbers without [`Self::number_style`]).
    pub fn text_style(mut self, style: impl Into<StyleRef>) -> Self {
        self.text_style = Some(style.into());
        self
    }
    pub fn number_style(mut self, style: impl Into<StyleRef>) -> Self {
        self.number_style = Some(style.into());
        self
    }
    pub fn text_margin(mut self, margin: impl Into<PageMarginsSpec>) -> Self {
        self.text_margin = Some(margin.into());
        self
    }
    /// Sorts the entries by their text instead of document order.
    pub fn sort_by_title(mut self) -> Self {
        self.sort_by = Some("title".into());
        self
    }
    /// Without entries, leaves out the title too.
    /// Also adds the entries to the PDF outline.
    pub fn outlines(mut self) -> Self {
        self.outlines = Some(true);
        self
    }
    pub fn hide_empty(mut self) -> Self {
        self.hide_empty = Some(true);
        self
    }
}

/// Embedded file builder: `FileSpec::bytes(csv, "text/csv").name("data.csv")`.
impl FileSpec {
    /// A file from a data URL or a VFS name.
    pub fn new(src: impl Into<String>) -> Self {
        Self {
            src: Some(ImageSource::Url(src.into())),
            ..Default::default()
        }
    }
    /// A file from its bytes (stored as a data URL) with this MIME type (`""` for none).
    pub fn bytes(data: impl AsRef<[u8]>, mime_type: &str) -> Self {
        use base64::Engine as _;
        let encoded = base64::engine::general_purpose::STANDARD.encode(data.as_ref());
        Self::new(format!("data:{mime_type};base64,{encoded}"))
    }
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    /// `true`: not listed in the document's attachments.
    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = Some(hidden);
        self
    }
    /// `AFRelationship`: `"Source"`, `"Data"`, `"Alternative"`, `"Supplement"` or
    /// `"Unspecified"` (default).
    pub fn relationship(mut self, relationship: impl Into<String>) -> Self {
        self.relationship = Some(relationship.into());
        self
    }
    pub fn mime_type(mut self, mime_type: impl Into<String>) -> Self {
        self.mime_type = Some(mime_type.into());
        self
    }
}

impl From<&str> for AttachmentRef {
    fn from(name: &str) -> Self {
        Self::Name(name.to_string())
    }
}

impl From<String> for AttachmentRef {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<FileSpec> for AttachmentRef {
    fn from(file: FileSpec) -> Self {
        Self::File(Box::new(file))
    }
}

impl From<&str> for StyleRef {
    fn from(name: &str) -> Self {
        Self::Single(name.to_string())
    }
}

impl From<String> for StyleRef {
    fn from(name: String) -> Self {
        Self::Single(name)
    }
}

impl From<Style> for StyleRef {
    fn from(style: Style) -> Self {
        Self::Inline(Box::new(style))
    }
}

impl From<Node> for ContentNode {
    fn from(n: Node) -> Self {
        ContentNode::Object(n.0)
    }
}

impl From<Table> for ContentNode {
    fn from(t: Table) -> Self {
        t.node.into()
    }
}

/// Style and node properties shared by [`Node`] and [`Table`].
pub trait Styled: Sized {
    fn object_mut(&mut self) -> &mut ContentObject;

    /// Sets any property directly.
    fn with(mut self, f: impl FnOnce(&mut ContentObject)) -> Self {
        f(self.object_mut());
        self
    }

    /// Adds a named style (from the document's `styles`).
    fn style(self, name: impl Into<String>) -> Self {
        self.with(|o| {
            let name = name.into();
            o.props.style = Some(match o.props.style.take() {
                None => StyleRef::Single(name),
                Some(StyleRef::Multiple(mut styles)) => {
                    styles.push(StyleRef::Single(name));
                    StyleRef::Multiple(styles)
                }
                Some(other) => StyleRef::Multiple(vec![other, StyleRef::Single(name)]),
            })
        })
    }
    fn font(self, family: impl Into<String>) -> Self {
        self.with(|o| o.props.inline.font = Some(family.into()))
    }
    fn font_size(self, size: f32) -> Self {
        self.with(|o| o.props.inline.font_size = Some(size))
    }
    fn bold(self) -> Self {
        self.with(|o| o.props.inline.bold = Some(true))
    }
    fn italics(self) -> Self {
        self.with(|o| o.props.inline.italics = Some(true))
    }
    fn color(self, color: impl Into<ColorSpec>) -> Self {
        self.with(|o| o.props.inline.color = Some(color.into()))
    }
    /// Text background color.
    fn background(self, color: impl Into<ColorSpec>) -> Self {
        self.with(|o| o.props.inline.background = Some(color.into()))
    }
    fn alignment(self, alignment: Alignment) -> Self {
        self.with(|o| o.props.inline.alignment = Some(alignment))
    }
    fn left(self) -> Self {
        self.alignment(Alignment::Left)
    }
    fn center(self) -> Self {
        self.alignment(Alignment::Center)
    }
    fn right(self) -> Self {
        self.alignment(Alignment::Right)
    }
    fn justify(self) -> Self {
        self.alignment(Alignment::Justify)
    }
    fn line_height(self, factor: f32) -> Self {
        self.with(|o| o.props.inline.line_height = Some(factor))
    }
    fn character_spacing(self, spacing: f32) -> Self {
        self.with(|o| o.props.inline.character_spacing = Some(spacing))
    }
    fn opacity(self, opacity: f32) -> Self {
        self.with(|o| o.props.inline.opacity = Some(opacity))
    }
    fn decoration(self, decoration: Decoration) -> Self {
        self.with(|o| o.props.inline.decoration = Some(decoration))
    }
    fn underline(self) -> Self {
        self.decoration(Decoration::Underline)
    }
    fn line_through(self) -> Self {
        self.decoration(Decoration::LineThrough)
    }
    fn overline(self) -> Self {
        self.decoration(Decoration::Overline)
    }
    fn leading_indent(self, indent: f32) -> Self {
        self.with(|o| o.props.inline.leading_indent = Some(indent))
    }
    fn preserve_leading_spaces(self) -> Self {
        self.with(|o| o.props.inline.preserve_leading_spaces = Some(true))
    }
    /// Trailing spaces count for alignment instead of being cut at line ends.
    fn preserve_trailing_spaces(self) -> Self {
        self.with(|o| o.props.inline.preserve_trailing_spaces = Some(true))
    }
    /// Superscript: 58% of the font size, raised.
    fn sup(self) -> Self {
        self.with(|o| o.props.inline.sup = Some(true))
    }
    /// Subscript: 58% of the font size, lowered.
    fn sub(self) -> Self {
        self.with(|o| o.props.inline.sub = Some(true))
    }
    /// Keeps the text on one line: no wrapping, and long words are not broken.
    fn no_wrap(self) -> Self {
        self.with(|o| o.props.inline.no_wrap = Some(true))
    }
    /// `WordBreak::BreakAll`: lines may break between any two characters.
    fn word_break(self, word_break: WordBreak) -> Self {
        self.with(|o| o.props.inline.word_break = Some(word_break))
    }
    fn decoration_style(self, style: DecorationStyle) -> Self {
        self.with(|o| o.props.inline.decoration_style = Some(style))
    }
    /// Decoration color (default: the text color).
    fn decoration_color(self, color: impl Into<ColorSpec>) -> Self {
        self.with(|o| o.props.inline.decoration_color = Some(color.into()))
    }
    fn decoration_thickness(self, thickness: f32) -> Self {
        self.with(|o| o.props.inline.decoration_thickness = Some(thickness))
    }
    /// OpenType features to turn on, such as `["smcp", "onum"]` (`"-liga"` turns one off).
    fn font_features<S: Into<String>>(self, features: impl IntoIterator<Item = S>) -> Self {
        let list = features.into_iter().map(Into::into).collect();
        self.with(|o| o.props.inline.font_features = Some(crate::model::FontFeatures::List(list)))
    }

    /// `margin`: one value, `[horizontal, vertical]` or `[left, top, right, bottom]`.
    fn margin(self, margin: impl Into<PageMarginsSpec>) -> Self {
        self.with(|o| o.props.inline.margin = Some(margin.into()))
    }
    fn margin_left(self, v: f32) -> Self {
        self.with(|o| o.props.inline.margin_left = Some(v))
    }
    fn margin_top(self, v: f32) -> Self {
        self.with(|o| o.props.inline.margin_top = Some(v))
    }
    fn margin_right(self, v: f32) -> Self {
        self.with(|o| o.props.inline.margin_right = Some(v))
    }
    fn margin_bottom(self, v: f32) -> Self {
        self.with(|o| o.props.inline.margin_bottom = Some(v))
    }

    /// Column width, or image/SVG width.
    fn width(self, width: impl Into<Dimension>) -> Self {
        self.with(|o| o.props.width = Some(width.into()))
    }
    fn height(self, height: impl Into<Dimension>) -> Self {
        self.with(|o| o.props.height = Some(height.into()))
    }

    fn page_break_before(self) -> Self {
        self.with(|o| o.props.page_break = Some(PageBreak::Before))
    }
    fn page_break_after(self) -> Self {
        self.with(|o| o.props.page_break = Some(PageBreak::After))
    }
    /// Keeps the node on one page when it fits.
    fn unbreakable(self) -> Self {
        self.with(|o| o.props.unbreakable = Some(true))
    }
    /// pdfmake's `absolutePosition`: places the node at page coordinates `(x, y)`, outside
    /// the flow (it takes no space, and its margins are ignored).
    fn absolute_position(self, x: f32, y: f32) -> Self {
        let p = crate::model::Position {
            x: Some(x),
            y: Some(y),
        };
        self.with(|o| o.props.absolute_position = Some(p))
    }
    /// pdfmake's `relativePosition`: moves the node by `(x, y)` from where it would be,
    /// outside the flow (it takes no space, and its margins are ignored).
    fn relative_position(self, x: f32, y: f32) -> Self {
        let p = crate::model::Position {
            x: Some(x),
            y: Some(y),
        };
        self.with(|o| o.props.relative_position = Some(p))
    }
    /// Node id: `pageBreakBefore` node info, and the target of `link_to_destination`.
    fn id(self, id: impl Into<String>) -> Self {
        self.with(|o| o.props.id = Some(id.into()))
    }
    fn headline_level(self, level: u32) -> Self {
        self.with(|o| o.props.headline_level = Some(level))
    }

    fn link(self, url: impl Into<String>) -> Self {
        self.with(|o| o.props.inline.link = Some(url.into()))
    }
    /// Link to a page (1-based).
    fn link_to_page(self, page: u32) -> Self {
        self.with(|o| o.props.inline.link_to_page = Some(page as f64))
    }
    /// Link to the node with this [`id`](Styled::id).
    fn link_to_destination(self, id: impl Into<String>) -> Self {
        self.with(|o| o.props.inline.link_to_destination = Some(id.into()))
    }

    // Table cell properties
    fn col_span(self, n: usize) -> Self {
        self.with(|o| o.props.cell.col_span = Some(n))
    }
    fn row_span(self, n: usize) -> Self {
        self.with(|o| o.props.cell.row_span = Some(n))
    }
    fn fill_color(self, color: impl Into<ColorSpec>) -> Self {
        self.with(|o| o.props.inline.fill_color = Some(color.into()))
    }
    fn fill_opacity(self, opacity: f32) -> Self {
        self.with(|o| o.props.inline.fill_opacity = Some(opacity))
    }
    /// Table cell: the document pattern `name` in `color`, painted over the cell.
    fn overlay_pattern(self, name: impl Into<String>, color: impl Into<String>) -> Self {
        self.with(|o| o.props.cell.overlay_pattern = Some(ColorSpec::pattern_fill(name, color)))
    }
    fn overlay_opacity(self, opacity: f32) -> Self {
        self.with(|o| o.props.cell.overlay_opacity = Some(opacity))
    }
    /// Cell borders: `[left, top, right, bottom]`.
    fn border(self, sides: [bool; 4]) -> Self {
        self.with(|o| o.props.cell.border = Some(sides))
    }
    /// Cell border colors: `[left, top, right, bottom]`.
    fn border_color(self, colors: [Option<ColorSpec>; 4]) -> Self {
        self.with(|o| o.props.cell.border_color = Some(colors))
    }
    /// Adds this text node's first line to the PDF outline (bookmarks).
    fn outline(self) -> Self {
        self.with(|o| o.props.outline = Some(true))
    }
    /// Title of the outline entry (default: the node's text).
    fn outline_text(self, title: impl Into<String>) -> Self {
        self.with(|o| o.props.outline_text = Some(title.into()))
    }
    /// Shows the outline entry's children when the document opens.
    fn outline_expanded(self) -> Self {
        self.with(|o| o.props.outline_expanded = Some(true))
    }
    /// Nests the outline entry in the one of the node with this `id`.
    fn outline_parent_id(self, id: impl Into<String>) -> Self {
        self.with(|o| o.props.outline_parent_id = Some(id.into()))
    }
    /// Lists this text node in the default table of contents.
    fn toc_item(self) -> Self {
        self.with(|o| o.props.toc_item = Some(TocItem::Flag(true)))
    }
    /// Lists this text node in the table of contents with this id (call again for more).
    fn toc_item_in(self, toc: impl Into<String>) -> Self {
        self.with(|o| {
            let toc = TocItem::Id(toc.into());
            o.props.toc_item = Some(match o.props.toc_item.take() {
                None | Some(TocItem::Flag(false)) => toc,
                Some(TocItem::List(mut items)) => {
                    items.push(toc);
                    TocItem::List(items)
                }
                Some(first) => TocItem::List(vec![first, toc]),
            })
        })
    }
    /// Style of this node's table of contents entry.
    fn toc_style(self, style: impl Into<StyleRef>) -> Self {
        self.with(|o| o.props.toc_style = Some(style.into()))
    }
    fn toc_number_style(self, style: impl Into<StyleRef>) -> Self {
        self.with(|o| o.props.toc_number_style = Some(style.into()))
    }
    fn toc_margin(self, margin: impl Into<PageMarginsSpec>) -> Self {
        self.with(|o| o.props.toc_margin = Some(margin.into()))
    }

    /// Cell content position within its row (content that stays on one page).
    fn vertical_alignment(self, alignment: VerticalAlignment) -> Self {
        self.with(|o| o.props.cell.vertical_alignment = Some(alignment))
    }
}

impl Styled for Node {
    fn object_mut(&mut self) -> &mut ContentObject {
        &mut self.0
    }
}

impl Styled for Table {
    fn object_mut(&mut self) -> &mut ContentObject {
        &mut self.node.0
    }
}

/// Properties of particular node kinds (ignored on other kinds).
impl Node {
    pub fn into_node(self) -> ContentNode {
        self.into()
    }

    fn edit_kind(self, f: impl FnOnce(&mut NodeKind)) -> Self {
        self.with(|o| f(&mut o.kind))
    }

    /// Columns: space between columns.
    pub fn column_gap(self, gap: f32) -> Self {
        self.with(|o| o.props.inline.column_gap = Some(gap))
    }

    /// Columns: the first column's content flows into the next columns, then onto the next
    /// page; the other columns only give their widths.
    pub fn snaking_columns(self) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Columns(n) = k {
                n.snaking = Some(true);
            }
        })
    }

    /// Lists: marker type (on a list item: that item's marker).
    pub fn list_type(self, kind: ListType) -> Self {
        self.with(|o| match o.kind {
            NodeKind::List(ref mut l) => l.list_type = Some(kind),
            _ => o.props.item_list_type = Some(kind),
        })
    }
    pub fn marker_color(self, color: impl Into<ColorSpec>) -> Self {
        self.with(|o| o.props.inline.marker_color = Some(color.into()))
    }
    /// Numbered lists: first number.
    pub fn start(self, start: i32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::List(n) = k {
                n.start = Some(start);
            }
        })
    }
    pub fn reversed(self) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::List(n) = k {
                n.reversed = Some(true);
            }
        })
    }
    /// Numbered lists: text after the number (`"."` by default), or `(prefix, suffix)`.
    pub fn separator(self, separator: ListSeparator) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::List(n) = k {
                n.separator = Some(separator);
            }
        })
    }
    /// Numbered list item: its number.
    pub fn counter(self, n: i32) -> Self {
        self.with(|o| o.props.counter = Some(n))
    }

    /// Attachment icon: `"PushPin"` (the viewer's default), `"Paperclip"`, `"Tag"`, `"Graph"`, …
    pub fn icon(self, icon: impl Into<String>) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Attachment(n) = k {
                n.icon = Some(icon.into());
            }
        })
    }
    /// Image: clicking it opens this attachment.
    pub fn link_to_file(self, file: impl Into<AttachmentRef>) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.link_to_file = Some(file.into());
            }
        })
    }

    /// QR code: module size `floor(size / modules)`, so the code is at most `size` wide.
    pub fn qr_fit(self, size: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.fit = Some(Fit::Size(size));
            }
        })
    }
    /// QR code module color (default black).
    pub fn foreground(self, color: impl Into<ColorSpec>) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.foreground = Some(color.into());
            }
        })
    }
    /// QR code quiet zone, in modules (default 0).
    pub fn qr_padding(self, modules: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.padding = Some(modules);
            }
        })
    }
    /// QR code version 1..=40 (default: the smallest that fits).
    pub fn qr_version(self, version: i32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.version = Some(version);
            }
        })
    }
    /// QR code error correction: `"L"` (default), `"M"`, `"Q"` or `"H"`.
    pub fn ecc_level(self, level: impl Into<String>) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.ecc_level = Some(level.into());
            }
        })
    }
    /// QR code mode: `"numeric"`, `"alphanumeric"` or `"octet"` (default: the smallest).
    pub fn qr_mode(self, mode: impl Into<String>) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.mode = Some(mode.into());
            }
        })
    }
    /// QR code mask 0..=7 (default: the best).
    pub fn qr_mask(self, mask: i32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Qr(n) = k {
                n.mask = Some(mask);
            }
        })
    }

    /// Images and SVGs: fit inside `width` x `height`, keeping the aspect ratio.
    pub fn fit(self, width: f32, height: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.fit = Some(Fit::Box([width, height]));
            }
        })
    }
    /// Images and SVGs: fill `width` x `height` and clip.
    pub fn cover(self, width: f32, height: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.cover = Some(ImageCover {
                    width: Some(width),
                    height: Some(height),
                    ..Default::default()
                });
            }
        })
    }
    pub fn max_width(self, v: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.max_width = Some(v);
            }
        })
    }
    pub fn max_height(self, v: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.max_height = Some(v);
            }
        })
    }
    pub fn min_width(self, v: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.min_width = Some(v);
            }
        })
    }
    pub fn min_height(self, v: f32) -> Self {
        self.edit_kind(|k| {
            if let NodeKind::Image(n) = k {
                n.min_height = Some(v);
            }
        })
    }
}

impl Table {
    fn table_node(&mut self) -> &mut TableNode {
        let kind = &mut self.node.0.kind;
        if !matches!(kind, NodeKind::Table(_)) {
            *kind = NodeKind::Table(Box::default());
        }
        match kind {
            NodeKind::Table(t) => t,
            _ => unreachable!(),
        }
    }

    fn def(&mut self) -> &mut TableDefinition {
        &mut self.table_node().table
    }

    /// Position of the table when it is narrower than the available width
    /// (`tableAlignment`); `alignment` (via [`Styled`]) aligns the cells' text instead.
    pub fn table_alignment(mut self, alignment: Alignment) -> Self {
        self.table_node().alignment = Some(alignment);
        self
    }

    /// Alignment of every cell in each column (header rows included), like Typst's
    /// per-column `align` (`columnAlignments` in JSON). A cell's own `alignment` or style
    /// wins. Columns past the list keep the inherited alignment.
    pub fn column_alignments(self, alignments: impl IntoIterator<Item = Alignment>) -> Self {
        self.edit(|t| t.column_alignments = Some(alignments.into_iter().map(Some).collect()))
    }

    /// Alignment of every cell in column `col` (0-based); see [`Self::column_alignments`].
    pub fn align_column(self, col: usize, alignment: Alignment) -> Self {
        self.edit(|t| {
            let cols = t.column_alignments.get_or_insert_with(Vec::new);
            if cols.len() <= col {
                cols.resize(col + 1, None);
            }
            cols[col] = Some(alignment);
        })
    }

    fn edit(mut self, f: impl FnOnce(&mut TableDefinition)) -> Self {
        f(self.def());
        self
    }

    /// Adds a row and counts it as a header row (repeated on every page).
    pub fn header_row<T: Into<ContentNode>>(self, cells: impl IntoIterator<Item = T>) -> Self {
        self.edit(|t| {
            t.body.push(collect(cells));
            t.header_rows = Some(t.header_rows.unwrap_or(0) + 1);
        })
    }

    pub fn row<T: Into<ContentNode>>(self, cells: impl IntoIterator<Item = T>) -> Self {
        self.edit(|t| t.body.push(collect(cells)))
    }

    pub fn rows<R, T>(self, rows: impl IntoIterator<Item = R>) -> Self
    where
        R: IntoIterator<Item = T>,
        T: Into<ContentNode>,
    {
        self.edit(|t| t.body.extend(rows.into_iter().map(collect)))
    }

    pub fn header_rows(self, n: usize) -> Self {
        self.edit(|t| t.header_rows = Some(n))
    }
    pub fn keep_with_header_rows(self, n: usize) -> Self {
        self.edit(|t| t.keep_with_header_rows = Some(n))
    }
    pub fn dont_break_rows(self) -> Self {
        self.edit(|t| t.dont_break_rows = Some(true))
    }
    /// Minimum row heights.
    pub fn heights(self, heights: TableHeights) -> Self {
        self.edit(|t| t.heights = Some(heights))
    }
    /// Minimum height of each row from a closure `(row, table)`.
    pub fn heights_fn(
        self,
        f: impl Fn(usize, &TableNodeInfo) -> f32 + Send + Sync + 'static,
    ) -> Self {
        self.heights(TableHeights::Fn(Func(Arc::new(move |r, t, _| f(r, t)))))
    }

    /// Lines and paddings: a built-in or registered layout name, or an inline layout.
    pub fn layout(mut self, layout: impl Into<TableLayoutSpec>) -> Self {
        self.table_node().layout = Some(layout.into());
        self
    }
}

impl TableLayoutSpec {
    pub fn named(name: impl Into<String>) -> Self {
        Self::Name(name.into())
    }
    pub fn no_borders() -> Self {
        Self::named("noBorders")
    }
    pub fn header_line_only() -> Self {
        Self::named("headerLineOnly")
    }
    pub fn light_horizontal_lines() -> Self {
        Self::named("lightHorizontalLines")
    }
}

impl From<&str> for TableLayoutSpec {
    fn from(name: &str) -> Self {
        Self::named(name)
    }
}

impl From<InlineTableLayout> for TableLayoutSpec {
    fn from(layout: InlineTableLayout) -> Self {
        Self::Inline(Box::new(layout))
    }
}

impl From<f32> for LayoutNumber {
    fn from(v: f32) -> Self {
        Self::Static(v)
    }
}

impl LayoutNumber {
    /// `(index, table, column)`; `column` is set only for `fillOpacity`.
    pub fn func(
        f: impl Fn(usize, &TableNodeInfo, Option<usize>) -> f32 + Send + Sync + 'static,
    ) -> Self {
        Self::Fn(Func(Arc::new(f)))
    }
}

impl From<ColorSpec> for LayoutColor {
    fn from(c: ColorSpec) -> Self {
        Self::Static(Some(c))
    }
}

impl From<Color> for LayoutColor {
    fn from(c: Color) -> Self {
        Self::Static(Some(c.into()))
    }
}

impl From<&str> for LayoutColor {
    fn from(c: &str) -> Self {
        Self::Static(Some(c.into()))
    }
}

impl LayoutColor {
    /// No line or fill.
    pub fn none() -> Self {
        Self::Static(None)
    }

    /// `(index, table, column)`; `column` is set only for `fillColor`.
    pub fn func(
        f: impl Fn(usize, &TableNodeInfo, Option<usize>) -> Option<Color> + Send + Sync + 'static,
    ) -> Self {
        Self::Fn(Func(Arc::new(f)))
    }
}

/// Inline table layout: `InlineTableLayout::new().h_line_width(0.5).padding_left(LayoutNumber::func(...))`.
impl InlineTableLayout {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn h_line_width(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.h_line_width = Some(v.into());
        self
    }
    pub fn v_line_width(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.v_line_width = Some(v.into());
        self
    }
    pub fn h_line_color(mut self, v: impl Into<LayoutColor>) -> Self {
        self.h_line_color = Some(v.into());
        self
    }
    pub fn v_line_color(mut self, v: impl Into<LayoutColor>) -> Self {
        self.v_line_color = Some(v.into());
        self
    }
    pub fn padding_left(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.padding_left = Some(v.into());
        self
    }
    pub fn padding_right(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.padding_right = Some(v.into());
        self
    }
    pub fn padding_top(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.padding_top = Some(v.into());
        self
    }
    pub fn padding_bottom(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.padding_bottom = Some(v.into());
        self
    }
    /// All four paddings.
    pub fn padding(self, v: f32) -> Self {
        self.padding_left(v)
            .padding_right(v)
            .padding_top(v)
            .padding_bottom(v)
    }
    pub fn fill_color(mut self, v: impl Into<LayoutColor>) -> Self {
        self.fill_color = Some(v.into());
        self
    }
    pub fn fill_opacity(mut self, v: impl Into<LayoutNumber>) -> Self {
        self.fill_opacity = Some(v.into());
        self
    }
    pub fn default_border(mut self, on: bool) -> Self {
        self.default_border = Some(on);
        self
    }
    /// Dash style of horizontal lines (`hLineStyle`).
    pub fn h_line_style(mut self, v: impl Into<LayoutLineStyle>) -> Self {
        self.h_line_style = Some(v.into());
        self
    }
    /// Dash style of vertical lines (`vLineStyle`).
    pub fn v_line_style(mut self, v: impl Into<LayoutLineStyle>) -> Self {
        self.v_line_style = Some(v.into());
        self
    }
}

impl From<LineStyle> for LayoutLineStyle {
    fn from(s: LineStyle) -> Self {
        Self::Static(Some(s))
    }
}

impl LayoutLineStyle {
    /// `(index, table)`; `None` draws a solid line.
    pub fn func(
        f: impl Fn(usize, &TableNodeInfo) -> Option<LineStyle> + Send + Sync + 'static,
    ) -> Self {
        Self::Fn(Func(Arc::new(f)))
    }
}

impl From<&str> for WatermarkSpec {
    fn from(text: &str) -> Self {
        Self::Text(text.to_string())
    }
}

impl From<String> for WatermarkSpec {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<Watermark> for WatermarkSpec {
    fn from(w: Watermark) -> Self {
        Self::Options(w)
    }
}

/// Watermark builder: `Watermark::new("DRAFT").color(Color::hex(0xcc0000)).opacity(0.2)`.
impl Watermark {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: Some(text.into()),
            ..Default::default()
        }
    }
    pub fn font(mut self, family: impl Into<String>) -> Self {
        self.font = Some(family.into());
        self
    }
    /// Fixed font size (default: the biggest that fits the page).
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = Some(Dimension::Fixed(size));
        self
    }
    pub fn color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.color = Some(color.into());
        self
    }
    /// Default 0.6.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = Some(opacity);
        self
    }
    pub fn bold(mut self) -> Self {
        self.bold = Some(true);
        self
    }
    pub fn italics(mut self) -> Self {
        self.italics = Some(true);
        self
    }
    /// Degrees, clockwise (default: along the diagonal from bottom left to top right).
    pub fn angle(mut self, degrees: f32) -> Self {
        self.angle = Some(degrees);
        self
    }
}

impl Dimension {
    /// A percentage of the available width.
    pub fn percent(p: f32) -> Self {
        Self::Percent(p)
    }
}

impl From<f32> for PageMarginsSpec {
    fn from(v: f32) -> Self {
        Self::Uniform(v)
    }
}

impl From<[f32; 2]> for PageMarginsSpec {
    fn from(v: [f32; 2]) -> Self {
        Self::Pair(v)
    }
}

impl From<[f32; 4]> for PageMarginsSpec {
    fn from(v: [f32; 4]) -> Self {
        Self::Quad(v)
    }
}

impl From<PageSize> for PageSizeSpec {
    fn from(s: PageSize) -> Self {
        Self::Custom {
            width: s.width,
            height: Some(s.height),
        }
    }
}

impl From<&str> for PageSizeSpec {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

impl PageSize {
    pub const A3: Self = Self {
        width: 841.89,
        height: 1190.55,
    };
    pub const A4: Self = Self::a4();
    pub const A5: Self = Self {
        width: 419.53,
        height: 595.28,
    };
    pub const LETTER: Self = Self::letter();
    pub const LEGAL: Self = Self {
        width: 612.0,
        height: 1008.0,
    };
    pub const TABLOID: Self = Self {
        width: 792.0,
        height: 1224.0,
    };
}

/// Header, footer and background closures may return a node, an `Option` of one, or text.
pub trait IntoPageContent {
    fn into_page_content(self) -> Option<ContentNode>;
}

impl<T: Into<ContentNode>> IntoPageContent for T {
    fn into_page_content(self) -> Option<ContentNode> {
        Some(self.into())
    }
}

impl<T: Into<ContentNode>> IntoPageContent for Option<T> {
    fn into_page_content(self) -> Option<ContentNode> {
        self.map(Into::into)
    }
}

fn page_fn<N: IntoPageContent>(
    f: impl Fn(&PageInfo) -> N + Send + Sync + 'static,
) -> Option<DynamicContent> {
    Some(DynamicContent::func(move |p| f(p).into_page_content()))
}

fn page_static(content: impl Into<ContentNode>) -> Option<DynamicContent> {
    Some(DynamicContent::Static(ContentInput::Single(Box::new(
        content.into(),
    ))))
}

/// Document builder: `DocumentDefinition::new().page_size(PageSize::A4).content([...])`.
impl DocumentDefinition {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the content.
    pub fn content<T: Into<ContentNode>>(mut self, nodes: impl IntoIterator<Item = T>) -> Self {
        self.content = nodes.into_iter().collect();
        self
    }

    /// Appends one node to the content.
    pub fn push(mut self, node: impl Into<ContentNode>) -> Self {
        let node = node.into();
        match &mut self.content {
            ContentInput::List(nodes) => nodes.push(node),
            ContentInput::Single(first) => {
                let first = std::mem::replace(first.as_mut(), ContentNode::empty());
                self.content = ContentInput::List(vec![first, node]);
            }
        }
        self
    }

    /// A [`PageSize`] constant, a custom `PageSize { width, height }`, or a name like `"A4"`.
    pub fn page_size(mut self, size: impl Into<PageSizeSpec>) -> Self {
        self.page_size = Some(size.into());
        self
    }
    pub fn page_orientation(mut self, orientation: PageOrientation) -> Self {
        self.page_orientation = Some(orientation);
        self
    }
    pub fn landscape(self) -> Self {
        self.page_orientation(PageOrientation::Landscape)
    }
    /// One value, `[horizontal, vertical]` or `[left, top, right, bottom]`.
    pub fn page_margins(mut self, margins: impl Into<PageMarginsSpec>) -> Self {
        self.page_margins = Some(margins.into());
        self
    }
    pub fn default_style(mut self, style: Style) -> Self {
        self.default_style = Some(style);
        self
    }
    /// A named style, used with [`Styled::style`].
    pub fn style(mut self, name: impl Into<String>, style: Style) -> Self {
        self.styles
            .get_or_insert_with(Default::default)
            .insert(name.into(), style);
        self
    }
    /// A named image, used with [`image`]: a data URL, a VFS file name, or a URL.
    pub fn image(mut self, name: impl Into<String>, src: impl Into<String>) -> Self {
        self.images
            .get_or_insert_with(Default::default)
            .insert(name.into(), ImageSource::Url(src.into()));
        self
    }

    /// A tiling pattern, used as `ColorSpec::pattern_fill(name, color)`.
    pub fn pattern(mut self, name: impl Into<String>, pattern: PatternDefinition) -> Self {
        self.patterns
            .get_or_insert_with(Default::default)
            .insert(name.into(), pattern);
        self
    }

    /// The same header on every page.
    pub fn header(mut self, content: impl Into<ContentNode>) -> Self {
        self.header = page_static(content);
        self
    }
    /// A header made for each page.
    pub fn header_fn<N: IntoPageContent>(
        mut self,
        f: impl Fn(&PageInfo) -> N + Send + Sync + 'static,
    ) -> Self {
        self.header = page_fn(f);
        self
    }
    pub fn footer(mut self, content: impl Into<ContentNode>) -> Self {
        self.footer = page_static(content);
        self
    }
    /// A footer made for each page, e.g. page numbers.
    pub fn footer_fn<N: IntoPageContent>(
        mut self,
        f: impl Fn(&PageInfo) -> N + Send + Sync + 'static,
    ) -> Self {
        self.footer = page_fn(f);
        self
    }
    pub fn background(mut self, content: impl Into<ContentNode>) -> Self {
        self.background = page_static(content);
        self
    }
    pub fn background_fn<N: IntoPageContent>(
        mut self,
        f: impl Fn(&PageInfo) -> N + Send + Sync + 'static,
    ) -> Self {
        self.background = page_fn(f);
        self
    }
    /// pdfmake's `pageBreakBefore`: `true` puts the current node on a new page.
    pub fn page_break_before_fn(
        mut self,
        f: impl for<'a> Fn(&PageBreakContext<'a>) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.page_break_before = Some(PageBreakBefore::func(f));
        self
    }

    pub fn info(mut self, info: DocumentInfo) -> Self {
        self.info = Some(info);
        self
    }
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.info.get_or_insert_with(Default::default).title = Some(title.into());
        self
    }
    pub fn author(mut self, author: impl Into<String>) -> Self {
        self.info.get_or_insert_with(Default::default).author = Some(author.into());
        self
    }
    pub fn compress(mut self, on: bool) -> Self {
        self.compress = Some(on);
        self
    }
    /// PDF version: `"1.4"` … `"1.7"`, `"1.7ext3"` (other than `"1.3"`: with XMP metadata).
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }
    /// `"PDF/A-1b"`, `"PDF/A-2"`, `"PDF/A-3a"`, … or `"PDF/UA"` identification (use with
    /// [`Self::version`] for the XMP metadata).
    pub fn subset(mut self, subset: impl Into<String>) -> Self {
        self.subset = Some(subset.into());
        self
    }
    /// Marks the PDF as tagged (its content is not tagged).
    pub fn tagged(mut self, on: bool) -> Self {
        self.tagged = Some(on);
        self
    }
    /// Viewers show the title instead of the file name.
    pub fn display_title(mut self, on: bool) -> Self {
        self.display_title = Some(on);
        self
    }
    /// Document language, such as `"en-US"`.
    pub fn language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }
    /// Embeds a file, listed in the viewer's attachments under its name (default `key`).
    pub fn file(mut self, key: impl Into<String>, file: FileSpec) -> Self {
        self.files
            .get_or_insert_with(NamedList::default)
            .0
            .push((key.into(), file));
        self
    }
    /// A named file for [`attachment`] nodes and [`Node::link_to_file`].
    pub fn attachment(mut self, name: impl Into<String>, file: FileSpec) -> Self {
        self.attachments
            .get_or_insert_with(NamedList::default)
            .0
            .push((name.into(), file));
        self
    }
    /// Text drawn across every page: `"DRAFT"` or a [`Watermark`].
    pub fn watermark(mut self, watermark: impl Into<WatermarkSpec>) -> Self {
        self.watermark = Some(watermark.into());
        self
    }
    /// Encrypts the PDF; viewers ask for this password.
    pub fn user_password(mut self, password: impl Into<String>) -> Self {
        self.user_password = Some(password.into());
        self
    }
    pub fn owner_password(mut self, password: impl Into<String>) -> Self {
        self.owner_password = Some(password.into());
        self
    }
    pub fn permissions(mut self, permissions: PdfPermissions) -> Self {
        self.permissions = Some(permissions);
        self
    }
}

/// Style builder: `Style::new().font_size(10.0).bold()`.
impl Style {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn font(mut self, family: impl Into<String>) -> Self {
        self.font = Some(family.into());
        self
    }
    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = Some(size);
        self
    }
    pub fn bold(mut self) -> Self {
        self.bold = Some(true);
        self
    }
    pub fn italics(mut self) -> Self {
        self.italics = Some(true);
        self
    }
    pub fn color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.color = Some(color.into());
        self
    }
    pub fn background(mut self, color: impl Into<ColorSpec>) -> Self {
        self.background = Some(color.into());
        self
    }
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }
    pub fn line_height(mut self, factor: f32) -> Self {
        self.line_height = Some(factor);
        self
    }
    pub fn character_spacing(mut self, spacing: f32) -> Self {
        self.character_spacing = Some(spacing);
        self
    }
    pub fn margin(mut self, margin: impl Into<PageMarginsSpec>) -> Self {
        self.margin = Some(margin.into());
        self
    }
    pub fn margin_left(mut self, v: f32) -> Self {
        self.margin_left = Some(v);
        self
    }
    pub fn margin_top(mut self, v: f32) -> Self {
        self.margin_top = Some(v);
        self
    }
    pub fn margin_right(mut self, v: f32) -> Self {
        self.margin_right = Some(v);
        self
    }
    pub fn margin_bottom(mut self, v: f32) -> Self {
        self.margin_bottom = Some(v);
        self
    }
    pub fn column_gap(mut self, gap: f32) -> Self {
        self.column_gap = Some(gap);
        self
    }
    pub fn decoration(mut self, decoration: Decoration) -> Self {
        self.decoration = Some(decoration);
        self
    }
    pub fn link(mut self, url: impl Into<String>) -> Self {
        self.link = Some(url.into());
        self
    }
    pub fn opacity(mut self, v: f32) -> Self {
        self.opacity = Some(v);
        self
    }
    pub fn sup(mut self) -> Self {
        self.sup = Some(true);
        self
    }
    pub fn sub(mut self) -> Self {
        self.sub = Some(true);
        self
    }
    pub fn no_wrap(mut self) -> Self {
        self.no_wrap = Some(true);
        self
    }
    pub fn word_break(mut self, v: WordBreak) -> Self {
        self.word_break = Some(v);
        self
    }
    pub fn leading_indent(mut self, v: f32) -> Self {
        self.leading_indent = Some(v);
        self
    }
    pub fn preserve_leading_spaces(mut self) -> Self {
        self.preserve_leading_spaces = Some(true);
        self
    }
    pub fn preserve_trailing_spaces(mut self) -> Self {
        self.preserve_trailing_spaces = Some(true);
        self
    }
    pub fn decoration_style(mut self, v: DecorationStyle) -> Self {
        self.decoration_style = Some(v);
        self
    }
    pub fn decoration_color(mut self, v: impl Into<ColorSpec>) -> Self {
        self.decoration_color = Some(v.into());
        self
    }
    pub fn decoration_thickness(mut self, v: f32) -> Self {
        self.decoration_thickness = Some(v);
        self
    }
    /// OpenType features to turn on, such as `["smcp", "onum"]` (`"-liga"` turns one off).
    pub fn font_features<S: Into<String>>(mut self, features: impl IntoIterator<Item = S>) -> Self {
        let list = features.into_iter().map(Into::into).collect();
        self.font_features = Some(crate::model::FontFeatures::List(list));
        self
    }
    /// Named styles this one is based on (its own properties win, then later names).
    pub fn extends<S: Into<String>>(mut self, names: impl IntoIterator<Item = S>) -> Self {
        let names = names.into_iter().map(Into::into).collect();
        self.extends = Some(crate::model::StyleNames::Many(names));
        self
    }
}

/// Canvas vectors: `CanvasVector::rect(0.0, 0.0, 100.0, 20.0).color(Color::hex(0xeeeeee))`.
impl CanvasVector {
    fn new(kind: CanvasKind) -> Self {
        Self {
            kind,
            ..Default::default()
        }
    }
    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x: Some(x),
            y: Some(y),
            w: Some(w),
            h: Some(h),
            ..Self::new(CanvasKind::Rect)
        }
    }
    /// Centre `(x, y)` and radii.
    pub fn ellipse(x: f32, y: f32, r1: f32, r2: f32) -> Self {
        Self {
            x: Some(x),
            y: Some(y),
            r1: Some(r1),
            r2: Some(r2),
            ..Self::new(CanvasKind::Ellipse)
        }
    }
    pub fn line(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self {
            x1: Some(x1),
            y1: Some(y1),
            x2: Some(x2),
            y2: Some(y2),
            ..Self::new(CanvasKind::Line)
        }
    }
    pub fn polyline(points: impl IntoIterator<Item = (f32, f32)>) -> Self {
        Self {
            points: Some(
                points
                    .into_iter()
                    .map(|(x, y)| CanvasPoint { x, y })
                    .collect(),
            ),
            ..Self::new(CanvasKind::Polyline)
        }
    }
    /// SVG path data, in page coordinates (like pdfmake).
    pub fn path(d: impl Into<String>) -> Self {
        Self {
            d: Some(d.into()),
            ..Self::new(CanvasKind::Path)
        }
    }

    /// Rect corner radius.
    pub fn radius(mut self, r: f32) -> Self {
        self.r = Some(CornerRadius::All(r));
        self
    }
    /// Polyline: close the shape.
    pub fn closed(mut self) -> Self {
        self.close_path = Some(true);
        self
    }
    /// Fill color.
    pub fn color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.color = Some(CanvasColor::Color(color.into()));
        self
    }
    /// Stroke color.
    pub fn line_color(mut self, color: impl Into<ColorSpec>) -> Self {
        self.line_color = Some(color.into());
        self
    }
    pub fn line_width(mut self, width: f32) -> Self {
        self.line_width = Some(width);
        self
    }
    pub fn fill_opacity(mut self, opacity: f32) -> Self {
        self.fill_opacity = Some(opacity);
        self
    }
    pub fn stroke_opacity(mut self, opacity: f32) -> Self {
        self.stroke_opacity = Some(opacity);
        self
    }
    /// Dashed stroke: dash length and gap.
    pub fn dash(mut self, length: f32, space: f32) -> Self {
        self.dash = Some(CanvasDash {
            length,
            space: Some(space),
            phase: None,
        });
        self
    }
    pub fn line_join(mut self, join: LineJoin) -> Self {
        self.line_join = Some(join);
        self
    }
    pub fn line_cap(mut self, cap: LineCap) -> Self {
        self.line_cap = Some(cap);
        self
    }
    /// Horizontal gradient (rect and ellipse), evenly spaced stops.
    pub fn linear_gradient<C: Into<ColorSpec>>(
        mut self,
        colors: impl IntoIterator<Item = C>,
    ) -> Self {
        self.linear_gradient = Some(colors.into_iter().map(Into::into).collect());
        self
    }
}
