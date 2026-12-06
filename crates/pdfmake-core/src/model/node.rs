//! Object-form content nodes: what the node is ([`NodeKind`]) and the properties any node can
//! carry ([`NodeProps`]).
//!
//! A JSON object may set several type keys (`{ text, stack }`); pdfmake picks one in a fixed
//! order and ignores the others. [`ContentObject`] makes that choice once, when the object is
//! read (see [`NodeKind`]), so layout matches on the kind instead of probing fields.

use super::{
    Alignment, AttachmentRef, CanvasVector, ColorSpec, ContentInput, ContentNode, Dimension,
    DynamicContent, Fit, ImageCover, Inheritable, ListSeparator, ListType, MarginSides, PageBreak,
    PageMarginsSpec, PageOrientation, PageSizeSpec, Position, Style, StyleRef, TableDefinition,
    TableLayoutSpec, Toc, TocItem, VerticalAlignment, WatermarkSpec,
};

/// Object-form content node.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "super::RawObject", into = "super::RawObject")
)]
pub struct ContentObject {
    pub kind: NodeKind,
    pub props: NodeProps,
}

/// What a node is. When an object sets several type keys, the first in this order wins, as
/// in pdfmake's `DocPreprocessor` and `DocMeasure`.
#[derive(Debug, Clone, Default)]
pub enum NodeKind {
    /// `section`: a root-level node with its own page setup.
    Section(Box<SectionNode>),
    Columns(ColumnsNode),
    Stack(Vec<ContentNode>),
    /// `ul` or `ol`.
    List(Box<ListNode>),
    Table(Box<TableNode>),
    Text(Box<ContentNode>),
    /// A table of contents of the text nodes marked with `tocItem`.
    Toc(Box<Toc>),
    /// `image` or `svg`.
    Image(Box<ImageNode>),
    /// Vector drawing: rectangles, ellipses, lines, polylines and SVG paths.
    Canvas(Vec<CanvasVector>),
    Qr(Box<QrNode>),
    /// A file attachment icon (`width` 7 and `height` 18 by default).
    Attachment(Box<AttachmentNode>),
    /// `pageReference`: the page number of the text node with this id (a link to it). Before
    /// layout the id is replaced by the destination whose page is shown.
    PageReference(String),
    /// `textReference`: the text of the text node with this id (a link to it).
    TextReference(String),
    /// None of the type keys: renders nothing.
    #[default]
    Empty,
}

impl NodeKind {
    /// The pdfmake node type name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Section(_) => "section",
            Self::Columns(_) => "columns",
            Self::Stack(_) => "stack",
            Self::List(l) if l.ordered => "ol",
            Self::List(_) => "ul",
            Self::Table(_) => "table",
            Self::Text(_) | Self::PageReference(_) | Self::TextReference(_) => "text",
            Self::Toc(_) => "toc",
            Self::Image(i) => match i.content {
                ImageContent::Raster(_) => "image",
                ImageContent::Svg(_) => "svg",
            },
            Self::Canvas(_) => "canvas",
            Self::Qr(_) => "qr",
            Self::Attachment(_) => "attachment",
            Self::Empty => "unknown",
        }
    }

    /// The text of a text node.
    pub fn text(&self) -> Option<&ContentNode> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }

    /// Text nodes, including page and text references (pdfmake treats those as text).
    pub fn is_text(&self) -> bool {
        matches!(
            self,
            Self::Text(_) | Self::PageReference(_) | Self::TextReference(_)
        )
    }

    /// Leaf nodes laid out as one box (pdfmake moves these to the next page as a whole).
    pub fn is_box(&self) -> bool {
        matches!(
            self,
            Self::Image(_) | Self::Canvas(_) | Self::Qr(_) | Self::Attachment(_)
        )
    }
}

/// Root-level `section` node (pdfmake 0.3).
#[derive(Debug, Clone)]
pub struct SectionNode {
    pub content: ContentNode,
    /// Page size (`"inherit"` keeps the current page size).
    pub page_size: Option<PageSizeSpec>,
    pub page_margins: Option<Inheritable<PageMarginsSpec>>,
    /// Header: absent = document header, `null` = none, `"inherit"` = previous section's.
    pub header: Option<Option<DynamicContent>>,
    pub footer: Option<Option<DynamicContent>>,
    /// Watermark: absent = document watermark, `null` = none, `"inherit"` = previous
    /// section's.
    pub watermark: Option<Option<WatermarkSpec>>,
    /// Background content: absent = document background, `null` = none, `"inherit"` =
    /// previous section's.
    pub background: Option<Option<DynamicContent>>,
}

#[derive(Debug, Clone, Default)]
pub struct ColumnsNode {
    pub columns: Vec<ContentNode>,
    /// The first column's content flows into the next columns, then onto the next page
    /// (newspaper style); the other columns only give their widths.
    pub snaking: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct ListNode {
    /// `ol` (numbered) rather than `ul`.
    pub ordered: bool,
    pub items: Vec<ContentNode>,
    pub list_type: Option<ListType>,
    pub start: Option<i32>,
    pub reversed: Option<bool>,
    /// Ordered list separator: `"."` (default), or `[prefix, suffix]` e.g. `["(", ")"]`.
    pub separator: Option<ListSeparator>,
}

#[derive(Debug, Clone, Default)]
pub struct TableNode {
    pub table: TableDefinition,
    pub layout: Option<TableLayoutSpec>,
    /// Position of a table narrower than the available width (`tableAlignment`).
    pub alignment: Option<Alignment>,
}

/// The picture of an image node.
#[derive(Debug, Clone)]
pub enum ImageContent {
    /// `image`: a data URL, URL, file name or `images` dictionary key.
    Raster(String),
    /// `svg`: SVG markup.
    Svg(String),
}

#[derive(Debug, Clone)]
pub struct ImageNode {
    pub content: ImageContent,
    /// Scale to fit inside `[width, height]` keeping the aspect ratio.
    pub fit: Option<Fit>,
    /// Scale to cover the box and clip.
    pub cover: Option<ImageCover>,
    /// Size constraints (the aspect ratio is kept).
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
    /// Opens this attachment when clicked.
    pub link_to_file: Option<AttachmentRef>,
}

impl ImageNode {
    pub fn new(content: ImageContent) -> Self {
        Self {
            content,
            fit: None,
            cover: None,
            max_width: None,
            max_height: None,
            min_width: None,
            min_height: None,
            link_to_file: None,
        }
    }
}

/// QR code of `data` (the node's `background` colors the light modules).
#[derive(Debug, Clone, Default)]
pub struct QrNode {
    pub data: String,
    pub foreground: Option<ColorSpec>,
    /// The size to fit in (`Fit::Size`).
    pub fit: Option<Fit>,
    /// Quiet zone around the code, in modules (default 0).
    pub padding: Option<f32>,
    /// Version 1..=40 (default: the smallest that fits).
    pub version: Option<i32>,
    /// Error correction: `L` (default), `M`, `Q` or `H`.
    pub ecc_level: Option<String>,
    /// `numeric`, `alphanumeric` or `octet` (default: the smallest).
    pub mode: Option<String>,
    /// Mask 0..=7 (default: the best).
    pub mask: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct AttachmentNode {
    pub file: AttachmentRef,
    /// `GraphPushPin`, `PaperclipTag`, `Paperclip`, `Graph`, `PushPin` or `Tag`.
    pub icon: Option<String>,
}

/// Properties any node can carry.
#[derive(Debug, Clone, Default)]
pub struct NodeProps {
    /// Named or inline styles, applied before [`NodeProps::inline`].
    pub style: Option<StyleRef>,
    /// The node's own style properties (`font`, `margin`, `link`, `columnGap`, …; `extends`
    /// is unused). `background` is the text background.
    pub inline: Style,
    pub width: Option<Dimension>,
    pub height: Option<Dimension>,
    pub page_break: Option<PageBreak>,
    /// With `pageBreak`: orientation of the following pages. On `section`: page orientation.
    pub page_orientation: Option<Inheritable<PageOrientation>>,
    /// Places the node at these page coordinates (a missing `x` or `y` is 0), outside the
    /// flow: it takes no space, and its margins are ignored.
    pub absolute_position: Option<Position>,
    /// Moves the node by this offset from where it would be, outside the flow: it takes no
    /// space, and its margins are ignored.
    pub relative_position: Option<Position>,
    pub unbreakable: Option<bool>,
    /// Node id (`pageBreakBefore` node info; on text, the first line becomes the named
    /// destination for `linkToDestination`).
    pub id: Option<String>,
    pub headline_level: Option<u32>,

    /// Lists this text node in the table of contents (`true`), the one with this id, or
    /// several.
    pub toc_item: Option<TocItem>,
    /// Style, margin and number style of this node's table of contents entry.
    pub toc_style: Option<StyleRef>,
    pub toc_margin: Option<PageMarginsSpec>,
    pub toc_number_style: Option<StyleRef>,

    /// Text: adds the node's first line to the PDF outline.
    pub outline: Option<bool>,
    /// Title of the outline entry (default: the node's text).
    pub outline_text: Option<String>,
    /// Shows the entry's children when the document opens.
    pub outline_expanded: Option<bool>,
    /// `id` of the outline entry this one is nested in (an entry laid out before it).
    pub outline_parent_id: Option<String>,

    /// List item: overrides the list's marker type (`listType`).
    pub item_list_type: Option<ListType>,
    /// Ordered list item: explicit counter value.
    pub counter: Option<i32>,
    /// List or list item: marker color.
    pub marker_color: Option<ColorSpec>,

    pub cell: CellProps,
}

/// Table cell properties.
#[derive(Debug, Clone, Default)]
pub struct CellProps {
    /// `top` (default), `middle` or `bottom` within its row.
    pub vertical_alignment: Option<VerticalAlignment>,
    pub col_span: Option<usize>,
    pub row_span: Option<usize>,
    pub fill_color: Option<ColorSpec>,
    pub fill_opacity: Option<f32>,
    /// A pattern fill `[name, color]` painted over the cell and its content.
    pub overlay_pattern: Option<ColorSpec>,
    pub overlay_opacity: Option<f32>,
    pub border: Option<[bool; 4]>,
    pub border_color: Option<[Option<ColorSpec>; 4]>,
}

impl ContentObject {
    pub fn new(kind: NodeKind) -> Self {
        Self {
            kind,
            props: NodeProps::default(),
        }
    }

    pub fn margin_sides(&self) -> MarginSides {
        self.props.inline.margin_sides()
    }
}

impl From<NodeKind> for ContentObject {
    fn from(kind: NodeKind) -> Self {
        Self::new(kind)
    }
}

/// Text `background`: a color, or a pattern fill `[name, color]`.
#[cfg_attr(not(feature = "serde"), allow(dead_code))]
pub(super) fn background_fill(bg: &DynamicContent) -> Option<ColorSpec> {
    match bg {
        DynamicContent::Static(ContentInput::Single(node)) => match node.as_ref() {
            ContentNode::Text(s) => Some(ColorSpec::parse(s)),
            _ => None,
        },
        DynamicContent::Static(ContentInput::List(items)) => match items.as_slice() {
            [ContentNode::Text(name), ContentNode::Text(color)] => {
                Some(ColorSpec::pattern_fill(name.clone(), color.clone()))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The JSON form of a text `background`.
#[cfg_attr(not(feature = "serde"), allow(dead_code))]
pub(super) fn background_value(c: &ColorSpec) -> DynamicContent {
    let input = match c {
        ColorSpec::Rgb(c) => ContentInput::Single(Box::new(ContentNode::Text(c.to_hex()))),
        ColorSpec::Raw(s) => ContentInput::Single(Box::new(ContentNode::Text(s.clone()))),
        ColorSpec::Pattern { name, color } => ContentInput::List(vec![
            ContentNode::Text(name.clone()),
            ContentNode::Text(color.clone()),
        ]),
    };
    DynamicContent::Static(input)
}
