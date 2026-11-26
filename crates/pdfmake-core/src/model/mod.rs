use std::collections::HashMap;

use serde::{Deserialize, Deserializer, Serialize};

/// Distinguishes an absent property (`None`) from an explicit `null` (`Some(None)`).
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// The `"inherit"` keyword used by `section` nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InheritKeyword {
    #[serde(rename = "inherit")]
    Inherit,
}

/// A section property that is either `"inherit"` or a concrete value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Inheritable<T> {
    Inherit(InheritKeyword),
    Value(T),
}

impl<T: Copy> Inheritable<T> {
    pub fn value(&self) -> Option<T> {
        match self {
            Self::Inherit(_) => None,
            Self::Value(v) => Some(*v),
        }
    }
}

/// Opaque identifier for a registered JS or Rust callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CallbackId(pub u32);

/// Callback placeholder object serialized by the TypeScript `callbackMap` bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallbackRef {
    #[serde(rename = "__cbId")]
    pub cb_id: u32,
}

/// Policy when an `unbreakable` block exceeds a single page's available height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum UnbreakableOverflowPolicy {
    #[default]
    AllowBreak,
    Error,
}

/// Top-level `pdfmake` document definition.
///
/// Sections use pdfmake 0.3 syntax: root-level `{ section: [...], pageSize, pageOrientation,
/// pageMargins, header, footer, background }` content nodes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDefinition {
    #[serde(default)]
    pub content: ContentInput,
    #[serde(default)]
    pub styles: Option<HashMap<String, Style>>,
    #[serde(default)]
    pub default_style: Option<Style>,
    #[serde(default)]
    pub page_size: Option<PageSizeSpec>,
    #[serde(default)]
    pub page_orientation: Option<PageOrientation>,
    #[serde(default)]
    pub page_margins: Option<PageMarginsSpec>,
    #[serde(default)]
    pub info: Option<DocumentInfo>,
    #[serde(default)]
    pub header: Option<DynamicContent>,
    #[serde(default)]
    pub footer: Option<DynamicContent>,
    #[serde(default)]
    pub background: Option<DynamicContent>,
    #[serde(default)]
    pub page_break_before: Option<CallbackRef>,
    /// Named images: `name -> data URL | VFS name | URL | { url, headers }`.
    #[serde(default)]
    pub images: Option<HashMap<String, ImageSource>>,
    #[serde(default)]
    pub user_password: Option<String>,
    #[serde(default)]
    pub owner_password: Option<String>,
    #[serde(default)]
    pub permissions: Option<PdfPermissions>,
    #[serde(default)]
    pub compress: Option<bool>,
    #[serde(default)]
    pub unbreakable_overflow: Option<UnbreakableOverflowPolicy>,
}

/// Allows `content` to be a single node or an array of nodes.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum ContentInput {
    // An array is a `List` (never `Single(ContentNode::Array)`), so root-level nodes such
    // as `section` stay visible.
    List(Vec<ContentNode>),
    Single(Box<ContentNode>),
}

impl<'de> Deserialize<'de> for ContentInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match ContentNode::deserialize(deserializer)? {
            ContentNode::Array(nodes) => Self::List(nodes),
            node => Self::Single(Box::new(node)),
        })
    }
}

impl Default for ContentInput {
    fn default() -> Self {
        Self::List(Vec::new())
    }
}

impl ContentInput {
    pub fn as_slice(&self) -> Vec<&ContentNode> {
        match self {
            Self::Single(node) => vec![node.as_ref()],
            Self::List(nodes) => nodes.iter().collect(),
        }
    }
}

/// Either static content or a dynamic callback reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DynamicContent {
    Callback(CallbackRef),
    Static(ContentInput),
}

/// A node in the `pdfmake` content tree.
#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum ContentNode {
    Text(String),
    Number(f64),
    Array(Vec<ContentNode>),
    Object(Box<ContentObject>),
}

/// Picks the variant from the input type in one pass. A derived untagged `Deserialize` would
/// buffer every subtree and try the variants in turn, which is slow (each failed attempt
/// builds an error; with `serde-wasm-bindgen` that is a JS `Error`) and hides the real error
/// behind "did not match any variant".
impl<'de> Deserialize<'de> for ContentNode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{self, MapAccess, SeqAccess, Visitor};

        struct NodeVisitor;

        impl<'de> Visitor<'de> for NodeVisitor {
            type Value = ContentNode;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a content node (string, number, array or object)")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<ContentNode, E> {
                Ok(ContentNode::Text(v.to_owned()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<ContentNode, E> {
                Ok(ContentNode::Text(v))
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<ContentNode, E> {
                Ok(ContentNode::Number(v as f64))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<ContentNode, E> {
                Ok(ContentNode::Number(v as f64))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<ContentNode, E> {
                Ok(ContentNode::Number(v))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ContentNode, A::Error> {
                let mut nodes = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(1024));
                while let Some(node) = seq.next_element()? {
                    nodes.push(node);
                }
                Ok(ContentNode::Array(nodes))
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<ContentNode, A::Error> {
                ContentObject::deserialize(de::value::MapAccessDeserializer::new(map))
                    .map(|obj| ContentNode::Object(Box::new(obj)))
            }
        }

        deserializer.deserialize_any(NodeVisitor)
    }
}

/// Object-form content node supporting text, stacks, columns, lists, tables, media, etc.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentObject {
    #[serde(default)]
    pub text: Option<Box<ContentNode>>,
    #[serde(default)]
    pub stack: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub columns: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub ul: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub ol: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub table: Option<TableDefinition>,
    #[serde(default)]
    pub layout: Option<TableLayoutSpec>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub svg: Option<String>,
    #[serde(default)]
    pub width: Option<Dimension>,
    #[serde(default)]
    pub height: Option<Dimension>,
    /// Image/SVG: scale to fit inside `[width, height]` keeping aspect ratio.
    #[serde(default)]
    pub fit: Option<[f32; 2]>,
    /// Image/SVG: scale to cover the box and clip.
    #[serde(default)]
    pub cover: Option<ImageCover>,
    /// Image/SVG size constraints (aspect ratio is kept).
    #[serde(default)]
    pub max_width: Option<f32>,
    #[serde(default)]
    pub max_height: Option<f32>,
    #[serde(default)]
    pub min_width: Option<f32>,
    #[serde(default)]
    pub min_height: Option<f32>,
    #[serde(default)]
    pub column_gap: Option<f32>,
    #[serde(default, rename = "type")]
    pub list_type: Option<String>,
    #[serde(default)]
    pub marker_color: Option<String>,
    #[serde(default)]
    pub start: Option<i32>,
    #[serde(default)]
    pub reversed: Option<bool>,
    /// Ordered list separator: `"."` (default), or `[prefix, suffix]` e.g. `["(", ")"]`.
    #[serde(default)]
    pub separator: Option<ListSeparator>,
    /// List item: overrides the list's marker type (`listType`).
    #[serde(default, rename = "listType")]
    pub item_list_type: Option<String>,
    /// Ordered list item: explicit counter value.
    #[serde(default)]
    pub counter: Option<i32>,
    #[serde(default)]
    pub page_break: Option<PageBreak>,
    /// With `pageBreak`: orientation of the following pages. On `section`: page orientation.
    #[serde(default)]
    pub page_orientation: Option<Inheritable<PageOrientation>>,

    // Root-level `section` node (pdfmake 0.3)
    #[serde(default)]
    pub section: Option<Box<ContentNode>>,
    /// Section page size (`"inherit"` keeps the current page size).
    #[serde(default)]
    pub page_size: Option<PageSizeSpec>,
    #[serde(default)]
    pub page_margins: Option<Inheritable<PageMarginsSpec>>,
    /// Section header: absent = document header, `null` = none, `"inherit"` = previous section's.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub header: Option<Option<DynamicContent>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub footer: Option<Option<DynamicContent>>,

    #[serde(default)]
    pub style: Option<StyleRef>,
    #[serde(default)]
    pub margin: Option<PageMarginsSpec>,
    /// Single sides; `margin` takes precedence (see [`MarginSides`]).
    #[serde(default)]
    pub margin_left: Option<f32>,
    #[serde(default)]
    pub margin_top: Option<f32>,
    #[serde(default)]
    pub margin_right: Option<f32>,
    #[serde(default)]
    pub margin_bottom: Option<f32>,
    #[serde(default)]
    pub unbreakable: Option<bool>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub headline_level: Option<u32>,

    // Inline style overrides
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub bold: Option<bool>,
    #[serde(default)]
    pub italics: Option<bool>,
    #[serde(default)]
    pub color: Option<String>,
    /// Text background color, or (on a `section`) the section background content.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub background: Option<Option<DynamicContent>>,
    #[serde(default)]
    pub alignment: Option<Alignment>,
    #[serde(default)]
    pub line_height: Option<f32>,
    #[serde(default)]
    pub character_spacing: Option<f32>,
    #[serde(default)]
    pub opacity: Option<f32>,
    #[serde(default)]
    pub decoration: Option<String>,
    #[serde(default)]
    pub leading_indent: Option<f32>,
    #[serde(default)]
    pub preserve_leading_spaces: Option<bool>,

    // Table cell properties
    #[serde(default)]
    pub col_span: Option<usize>,
    #[serde(default)]
    pub row_span: Option<usize>,
    #[serde(default)]
    pub fill_color: Option<String>,
    #[serde(default)]
    pub fill_opacity: Option<f32>,
    #[serde(default)]
    pub border: Option<[bool; 4]>,
    #[serde(default)]
    pub border_color: Option<[Option<String>; 4]>,
}

/// Ordered list separator.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ListSeparator {
    Suffix(String),
    Wrap(Vec<Option<String>>),
}

/// Entry of the document-level `images` dictionary.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ImageSource {
    Url(String),
    Object {
        url: String,
        #[serde(default)]
        headers: Option<HashMap<String, String>>,
    },
}

impl ImageSource {
    pub fn url(&self) -> &str {
        match self {
            Self::Url(u) | Self::Object { url: u, .. } => u,
        }
    }
}

/// Image `cover` box: the image is scaled to fill it and clipped.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageCover {
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    /// `top`, `center` (default) or `bottom`.
    #[serde(default)]
    pub valign: Option<String>,
    /// `left`, `center` (default) or `right`.
    #[serde(default)]
    pub align: Option<String>,
}

impl DynamicContent {
    /// The plain string of a static single-string value (e.g. `"inherit"` or a color).
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Static(ContentInput::Single(node)) => match node.as_ref() {
                ContentNode::Text(s) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }
}

impl ContentObject {
    /// Text background color (`background: "<color>"` on text nodes).
    pub fn background_color(&self) -> Option<&str> {
        self.background.as_ref()?.as_ref()?.as_str()
    }
}

/// Table definition (`table` property on `ContentObject`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableDefinition {
    #[serde(default)]
    pub body: Vec<Vec<ContentNode>>,
    #[serde(default)]
    pub widths: Option<TableWidths>,
    #[serde(default)]
    pub heights: Option<TableHeights>,
    #[serde(default)]
    pub header_rows: Option<usize>,
    #[serde(default)]
    pub dont_break_rows: Option<bool>,
    #[serde(default)]
    pub keep_with_header_rows: Option<usize>,
}

/// Table column widths: one spec per column, or a single spec applied to every column.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TableWidths {
    PerColumn(Vec<Dimension>),
    All(Dimension),
}

/// Table row height specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TableHeights {
    Uniform(f32),
    PerRow(Vec<f32>),
    Callback(CallbackRef),
}

/// Table layout reference: either a named preset/registered layout or an inline custom layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TableLayoutSpec {
    Name(String),
    Inline(Box<InlineTableLayout>),
}

/// Value in an inline table layout: static value or JS callback reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LayoutNumber {
    Static(f32),
    Callback(CallbackRef),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LayoutColor {
    Callback(CallbackRef),
    Static(Option<String>),
}

/// Inline/custom table layout definition (can contain static values or `{ __cbId }` callbacks).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InlineTableLayout {
    #[serde(default)]
    pub h_line_width: Option<LayoutNumber>,
    #[serde(default)]
    pub v_line_width: Option<LayoutNumber>,
    #[serde(default)]
    pub h_line_color: Option<LayoutColor>,
    #[serde(default)]
    pub v_line_color: Option<LayoutColor>,
    #[serde(default)]
    pub padding_left: Option<LayoutNumber>,
    #[serde(default)]
    pub padding_right: Option<LayoutNumber>,
    #[serde(default)]
    pub padding_top: Option<LayoutNumber>,
    #[serde(default)]
    pub padding_bottom: Option<LayoutNumber>,
    #[serde(default)]
    pub fill_color: Option<LayoutColor>,
    #[serde(default)]
    pub fill_opacity: Option<LayoutNumber>,
    #[serde(default)]
    pub default_border: Option<bool>,
}

/// Dimension value (`number`, `"*"`, `"auto"`, or percentage).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dimension {
    Fixed(f32),
    Keyword(String),
}

/// Reference to one or more named styles.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StyleRef {
    Single(String),
    Multiple(Vec<String>),
}

/// Reusable style definition.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub font_size: Option<f32>,
    #[serde(default)]
    pub bold: Option<bool>,
    #[serde(default)]
    pub italics: Option<bool>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub alignment: Option<Alignment>,
    #[serde(default)]
    pub line_height: Option<f32>,
    #[serde(default)]
    pub character_spacing: Option<f32>,
    #[serde(default)]
    pub margin: Option<PageMarginsSpec>,
    /// Single sides; `margin` takes precedence (see [`MarginSides`]).
    #[serde(default)]
    pub margin_left: Option<f32>,
    #[serde(default)]
    pub margin_top: Option<f32>,
    #[serde(default)]
    pub margin_right: Option<f32>,
    #[serde(default)]
    pub margin_bottom: Option<f32>,
    #[serde(default)]
    pub column_gap: Option<f32>,
    #[serde(default)]
    pub decoration: Option<String>,
}

/// pdfmake's `marginLeft`, `marginTop`, `marginRight` and `marginBottom` of a node or style.
#[derive(Debug, Clone, Copy, Default)]
pub struct MarginSides {
    pub left: Option<f32>,
    pub top: Option<f32>,
    pub right: Option<f32>,
    pub bottom: Option<f32>,
}

impl MarginSides {
    /// Overrides the sides that are set (pdfmake's `processSingleMargins`).
    pub fn apply_to(&self, m: &mut PageMargins) {
        if let Some(v) = self.left {
            m.left = v;
        }
        if let Some(v) = self.top {
            m.top = v;
        }
        if let Some(v) = self.right {
            m.right = v;
        }
        if let Some(v) = self.bottom {
            m.bottom = v;
        }
    }
}

impl Style {
    pub fn margin_sides(&self) -> MarginSides {
        MarginSides {
            left: self.margin_left,
            top: self.margin_top,
            right: self.margin_right,
            bottom: self.margin_bottom,
        }
    }
}

impl ContentObject {
    pub fn margin_sides(&self) -> MarginSides {
        MarginSides {
            left: self.margin_left,
            top: self.margin_top,
            right: self.margin_right,
            bottom: self.margin_bottom,
        }
    }
}

/// Text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

/// Page break directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PageBreak {
    Before,
    After,
}

/// Page orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PageOrientation {
    #[default]
    Portrait,
    Landscape,
}

/// Page size in PDF points (1/72 inch).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

impl Default for PageSize {
    fn default() -> Self {
        Self::a4()
    }
}

impl PageSize {
    pub const fn a4() -> Self {
        Self {
            width: 595.28,
            height: 841.89,
        }
    }

    pub const fn letter() -> Self {
        Self {
            width: 612.0,
            height: 792.0,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_uppercase().as_str() {
            "A3" => Some(Self {
                width: 841.89,
                height: 1190.55,
            }),
            "A4" => Some(Self::a4()),
            "A5" => Some(Self {
                width: 419.53,
                height: 595.28,
            }),
            "LETTER" => Some(Self::letter()),
            "LEGAL" => Some(Self {
                width: 612.0,
                height: 1008.0,
            }),
            "TABLOID" => Some(Self {
                width: 792.0,
                height: 1224.0,
            }),
            _ => None,
        }
    }

    pub fn oriented(self, orientation: PageOrientation) -> Self {
        match orientation {
            PageOrientation::Portrait => self,
            PageOrientation::Landscape => Self {
                width: self.height,
                height: self.width,
            },
        }
    }
}

/// Input specification for `pageSize`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PageSizeSpec {
    Name(String),
    Custom { width: f32, height: Option<f32> },
}

impl PageSizeSpec {
    pub fn resolve(&self, orientation: PageOrientation) -> PageSize {
        let base = match self {
            Self::Name(name) => PageSize::from_name(name).unwrap_or_else(PageSize::a4),
            Self::Custom { width, height } => PageSize {
                width: *width,
                height: height.unwrap_or(f32::INFINITY),
            },
        };
        base.oriented(orientation)
    }
}

/// Resolved 4-sided margins in PDF points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageMargins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Default for PageMargins {
    fn default() -> Self {
        Self {
            left: 40.0,
            top: 40.0,
            right: 40.0,
            bottom: 40.0,
        }
    }
}

/// Input specification for `pageMargins` or `margin`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PageMarginsSpec {
    Uniform(f32),
    Pair([f32; 2]),
    Quad([f32; 4]),
    Object {
        #[serde(default)]
        left: f32,
        #[serde(default)]
        top: f32,
        #[serde(default)]
        right: f32,
        #[serde(default)]
        bottom: f32,
    },
}

impl PageMarginsSpec {
    pub fn resolve(&self) -> PageMargins {
        match self {
            Self::Uniform(v) => PageMargins {
                left: *v,
                top: *v,
                right: *v,
                bottom: *v,
            },
            Self::Pair([h, v]) => PageMargins {
                left: *h,
                top: *v,
                right: *h,
                bottom: *v,
            },
            Self::Quad([l, t, r, b]) => PageMargins {
                left: *l,
                top: *t,
                right: *r,
                bottom: *b,
            },
            Self::Object {
                left,
                top,
                right,
                bottom,
            } => PageMargins {
                left: *left,
                top: *top,
                right: *right,
                bottom: *bottom,
            },
        }
    }
}

/// PDF document metadata.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInfo {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub keywords: Option<String>,
    #[serde(default)]
    pub creator: Option<String>,
    #[serde(default)]
    pub producer: Option<String>,
}

/// PDF encryption permissions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPermissions {
    #[serde(default)]
    pub printing: Option<String>,
    #[serde(default)]
    pub modifying: Option<bool>,
    #[serde(default)]
    pub copying: Option<bool>,
    #[serde(default)]
    pub annotating: Option<bool>,
    #[serde(default)]
    pub filling_forms: Option<bool>,
    #[serde(default)]
    pub content_accessibility: Option<bool>,
    #[serde(default)]
    pub document_assembly: Option<bool>,
}

/// Normalized RGB color in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
    };

    /// Parses `#RGB`, `#RRGGBB`, or common CSS color names.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(hex) = s.strip_prefix('#') {
            if hex.len() == 6 {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                return Some(Self {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                });
            } else if hex.len() == 3 {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                return Some(Self {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                });
            }
            return None;
        }
        match s.to_ascii_lowercase().as_str() {
            "black" => Some(Self::BLACK),
            "white" => Some(Self::WHITE),
            "red" => Some(Self {
                r: 1.0,
                g: 0.0,
                b: 0.0,
            }),
            "green" => Some(Self {
                r: 0.0,
                g: 0.502,
                b: 0.0,
            }),
            "blue" => Some(Self {
                r: 0.0,
                g: 0.0,
                b: 1.0,
            }),
            "gray" | "grey" => Some(Self {
                r: 0.502,
                g: 0.502,
                b: 0.502,
            }),
            _ => None,
        }
    }
}

/// Deserializes a document definition and returns the paths of the properties the model does
/// not know (`content[2].qr`, `styles.header.fontSze`), in the order the deserializer visits
/// them (key order for `serde_json` values). Properties inside
/// values that can take several shapes (such as `header` objects) are not reported.
pub fn unknown_properties<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let mut found = Vec::new();
    serde_ignored::deserialize::<_, _, DocumentDefinition>(deserializer, |path| {
        found.push(property_path(&path));
    })?;
    Ok(found)
}

/// JavaScript-style path: `a.b[2].c`.
fn property_path(path: &serde_ignored::Path<'_>) -> String {
    use serde_ignored::Path;
    match path {
        Path::Root => String::new(),
        Path::Seq { parent, index } => format!("{}[{index}]", property_path(parent)),
        Path::Map { parent, key } => {
            let parent = property_path(parent);
            if parent.is_empty() {
                key.clone()
            } else {
                format!("{parent}.{key}")
            }
        }
        Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => property_path(parent),
    }
}
