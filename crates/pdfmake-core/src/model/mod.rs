use std::collections::HashMap;
use std::sync::Arc;

#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer, Serialize};

use crate::callbacks::{PageBreakContext, PageInfo, TableNodeInfo};

/// Distinguishes an absent property (`None`) from an explicit `null` (`Some(None)`).
#[cfg(feature = "serde")]
fn double_option<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// A Rust closure in a document: `header`/`footer`/`background` content, `pageBreakBefore`
/// and table layout functions. Closures are never serialized; JSON documents use
/// `{ "__cbId": n }` placeholders that a [`crate::CallbackResolver`] answers instead.
pub struct Func<F: ?Sized>(pub Arc<F>);

impl<F: ?Sized> Clone for Func<F> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<F: ?Sized> std::fmt::Debug for Func<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Func(..)")
    }
}

impl<F: ?Sized> std::ops::Deref for Func<F> {
    type Target = F;
    fn deref(&self) -> &F {
        &self.0
    }
}

/// `header` / `footer` / `background` closure: the content for one page (`None` for nothing).
pub type PageContentFn = dyn Fn(&PageInfo) -> Option<ContentNode> + Send + Sync;
/// `pageBreakBefore` closure: `true` inserts a page break before the current node.
pub type PageBreakFn = dyn for<'a> Fn(&PageBreakContext<'a>) -> bool + Send + Sync;
/// Numeric table layout closure: `(index, table, column)`; `column` is set for cell values
/// (`fillOpacity`).
pub type TableNumberFn = dyn Fn(usize, &TableNodeInfo, Option<usize>) -> f32 + Send + Sync;
/// Color table layout closure: `(index, table, column)`; `None` draws nothing.
pub type TableColorFn = dyn Fn(usize, &TableNodeInfo, Option<usize>) -> Option<Color> + Send + Sync;
/// Table line style closure (`hLineStyle` / `vLineStyle`): `(index, table)`.
pub type TableLineStyleFn = dyn Fn(usize, &TableNodeInfo) -> Option<LineStyle> + Send + Sync;

/// Declares a pdfmake keyword enum: (de)serialized as its string, with `Other` standing for
/// any value pdfmake does not know (pdfmake ignores those, but they still replace an
/// inherited value).
macro_rules! keyword_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $s:literal,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)*
            /// A value pdfmake does not know (drawn like the default).
            Other,
        }

        impl $name {
            /// The pdfmake keyword (empty for `Other`).
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $s,)*
                    Self::Other => "",
                }
            }

            pub fn from_keyword(s: &str) -> Self {
                match s {
                    $($s => Self::$variant,)*
                    _ => Self::Other,
                }
            }
        }

        #[cfg(feature = "serde")]
        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        #[cfg(feature = "serde")]
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = std::borrow::Cow::<str>::deserialize(d)?;
                Ok(Self::from_keyword(&s))
            }
        }
    };
}

keyword_enum! {
    /// Text `decoration`.
    Decoration {
        Underline = "underline",
        LineThrough = "lineThrough",
        Overline = "overline",
    }
}

keyword_enum! {
    /// `decorationStyle` (`Other` draws as `solid`).
    DecorationStyle {
        Solid = "solid",
        Double = "double",
        Dashed = "dashed",
        Dotted = "dotted",
        Wavy = "wavy",
    }
}

keyword_enum! {
    /// `wordBreak`: `break-all` breaks lines between any two characters.
    WordBreak {
        Normal = "normal",
        BreakAll = "break-all",
    }
}

keyword_enum! {
    /// Table cell `verticalAlignment`.
    VerticalAlignment {
        Top = "top",
        Middle = "middle",
        Bottom = "bottom",
    }
}

keyword_enum! {
    /// List marker `type`: `disc`, `circle`, `square` (`ul`), `decimal`, `lower-alpha`,
    /// `upper-alpha`, `lower-roman`, `upper-roman` (`ol`), or `none`.
    ListType {
        Disc = "disc",
        Circle = "circle",
        Square = "square",
        Decimal = "decimal",
        LowerAlpha = "lower-alpha",
        UpperAlpha = "upper-alpha",
        LowerRoman = "lower-roman",
        UpperRoman = "upper-roman",
        None = "none",
    }
}

keyword_enum! {
    /// Canvas vector `type`.
    CanvasKind {
        Rect = "rect",
        Ellipse = "ellipse",
        Line = "line",
        Polyline = "polyline",
        Path = "path",
    }
}

impl Default for CanvasKind {
    fn default() -> Self {
        Self::Other
    }
}

keyword_enum! {
    /// Canvas `lineJoin` (`Other` draws as `miter`).
    LineJoin {
        Miter = "miter",
        Round = "round",
        Bevel = "bevel",
    }
}

keyword_enum! {
    /// Canvas `lineCap` (`Other` draws as `butt`).
    LineCap {
        Butt = "butt",
        Round = "round",
        Square = "square",
    }
}

/// A color property: parsed when the document is read or built. A string that is not a
/// color is kept as written, because pdfmake treats an invalid color differently per
/// property (ignored, black, or no fill).
#[derive(Debug, Clone, PartialEq)]
pub enum ColorSpec {
    Rgb(Color),
    Raw(String),
    /// `[patternName, color]`: a document `patterns` entry painted in a color (canvas
    /// `color`, text `background`, cell `fillColor` and `overlayPattern`).
    Pattern {
        name: String,
        color: String,
    },
}

impl ColorSpec {
    pub fn parse(s: &str) -> Self {
        Color::parse(s).map_or_else(|| Self::Raw(s.to_owned()), Self::Rgb)
    }

    /// The color, or `None` when the value is not a color.
    pub fn color(&self) -> Option<Color> {
        match self {
            Self::Rgb(c) => Some(*c),
            Self::Raw(_) | Self::Pattern { .. } => None,
        }
    }

    /// A pattern fill: the pattern name and its color (`None` for an invalid color).
    pub fn pattern(&self) -> Option<(&str, Color)> {
        match self {
            Self::Pattern { name, color } => Some((name, Color::parse(color)?)),
            _ => None,
        }
    }

    /// A pattern fill `[name, color]`.
    pub fn pattern_fill(name: impl Into<String>, color: impl Into<String>) -> Self {
        Self::Pattern {
            name: name.into(),
            color: color.into(),
        }
    }

    /// An empty string (pdfmake treats it like an absent color in some places).
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Raw(s) if s.is_empty())
    }

    /// The value as pdfmake would read it: `#rrggbb` for colors, else the original string.
    pub fn to_css(&self) -> String {
        match self {
            Self::Rgb(c) => c.to_hex(),
            Self::Raw(s) => s.clone(),
            Self::Pattern { color, .. } => color.clone(),
        }
    }
}

impl From<Color> for ColorSpec {
    fn from(c: Color) -> Self {
        Self::Rgb(c)
    }
}

impl From<&str> for ColorSpec {
    fn from(s: &str) -> Self {
        Self::parse(s)
    }
}

impl From<String> for ColorSpec {
    fn from(s: String) -> Self {
        match Color::parse(&s) {
            Some(c) => Self::Rgb(c),
            None => Self::Raw(s),
        }
    }
}

#[cfg(feature = "serde")]
impl Serialize for ColorSpec {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Pattern { name, color } => [name, color].serialize(s),
            _ => s.serialize_str(&self.to_css()),
        }
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for ColorSpec {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'v> serde::de::Visitor<'v> for V {
            type Value = ColorSpec;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a color string or [pattern name, color]")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<ColorSpec, E> {
                Ok(ColorSpec::parse(v))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<ColorSpec, E> {
                Ok(ColorSpec::from(v))
            }
            fn visit_seq<A: serde::de::SeqAccess<'v>>(
                self,
                mut seq: A,
            ) -> Result<ColorSpec, A::Error> {
                use serde::de::Error;
                let name: String = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(0, &self))?;
                let color: String = seq
                    .next_element()?
                    .ok_or_else(|| A::Error::invalid_length(1, &self))?;
                if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(A::Error::invalid_length(3, &self));
                }
                Ok(ColorSpec::Pattern { name, color })
            }
        }
        d.deserialize_any(V)
    }
}

/// The `"inherit"` keyword used by `section` nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum InheritKeyword {
    #[cfg_attr(feature = "serde", serde(rename = "inherit"))]
    Inherit,
}

/// A section property that is either `"inherit"` or a concrete value.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CallbackId(pub u32);

/// Callback placeholder object serialized by the TypeScript `callbackMap` bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CallbackRef {
    #[cfg_attr(feature = "serde", serde(rename = "__cbId"))]
    pub cb_id: u32,
}

/// Policy when an `unbreakable` block exceeds a single page's available height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub enum UnbreakableOverflowPolicy {
    #[default]
    AllowBreak,
    Error,
}

/// Top-level `pdfmake` document definition.
///
/// Sections use pdfmake 0.3 syntax: root-level `{ section: [...], pageSize, pageOrientation,
/// pageMargins, header, footer, background }` content nodes.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct DocumentDefinition {
    #[cfg_attr(feature = "serde", serde(default))]
    pub content: ContentInput,
    #[cfg_attr(feature = "serde", serde(default))]
    pub styles: Option<HashMap<String, Style>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub default_style: Option<Style>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_size: Option<PageSizeSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_orientation: Option<PageOrientation>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_margins: Option<PageMarginsSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub info: Option<DocumentInfo>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub header: Option<DynamicContent>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub footer: Option<DynamicContent>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub background: Option<DynamicContent>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_break_before: Option<PageBreakBefore>,
    /// Named images: `name -> data URL | VFS name | URL | { url, headers }`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub images: Option<HashMap<String, ImageSource>>,
    /// Named tiling patterns, used as `[name, color]` fills.
    #[cfg_attr(feature = "serde", serde(default))]
    pub patterns: Option<HashMap<String, PatternDefinition>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub user_password: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub owner_password: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub permissions: Option<PdfPermissions>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub compress: Option<bool>,
    /// PDF version: `"1.3"` (the default), `"1.4"`, `"1.5"`, `"1.6"`, `"1.7"` or `"1.7ext3"`.
    /// Versions other than 1.3 add XMP metadata.
    #[cfg_attr(feature = "serde", serde(default))]
    pub version: Option<String>,
    /// `"PDF/A-1"`, `"PDF/A-1a"`, `"PDF/A-1b"`, `"PDF/A-2"`, … `"PDF/A-3b"` or `"PDF/UA"`:
    /// the identification metadata (and for PDF/A, an sRGB output intent).
    #[cfg_attr(feature = "serde", serde(default))]
    pub subset: Option<String>,
    /// Marks the PDF as tagged (an empty structure tree; content is not tagged).
    #[cfg_attr(feature = "serde", serde(default))]
    pub tagged: Option<bool>,
    /// Viewers show `info.title` instead of the file name.
    #[cfg_attr(feature = "serde", serde(default))]
    pub display_title: Option<bool>,
    /// Document language, such as `"en-US"`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub language: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub unbreakable_overflow: Option<UnbreakableOverflowPolicy>,
    /// Text drawn diagonally across every page (sections may override it).
    #[cfg_attr(feature = "serde", serde(default))]
    pub watermark: Option<WatermarkSpec>,
    /// Files embedded in the PDF (listed in the viewer's attachments), in order.
    #[cfg_attr(feature = "serde", serde(default))]
    pub files: Option<NamedList<FileSpec>>,
    /// Named files for `attachment` nodes and `linkToFile`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub attachments: Option<NamedList<FileSpec>>,
}

/// A JSON object kept in key order (embedded files are written in that order).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NamedList<T>(pub Vec<(String, T)>);

impl<T> NamedList<T> {
    pub fn get(&self, name: &str) -> Option<&T> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }
}

#[cfg(feature = "serde")]
impl<T: Serialize> Serialize for NamedList<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

#[cfg(feature = "serde")]
impl<'de, T: Deserialize<'de>> Deserialize<'de> for NamedList<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Visitor<T> {
            type Value = NamedList<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(NamedList(entries))
            }
        }
        d.deserialize_map(Visitor(std::marker::PhantomData))
    }
}

/// An embedded file: `{ src, name, description, hidden, relationship, type }`.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct FileSpec {
    /// A data URL, a VFS name, a URL (loaded into the VFS beforehand) or `{ url, headers }`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub src: Option<ImageSource>,
    /// File name shown in the viewer (default: the `files` key, or `src`).
    #[cfg_attr(feature = "serde", serde(default))]
    pub name: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub description: Option<String>,
    /// Not listed in the document's attachments (only reachable from an annotation).
    #[cfg_attr(feature = "serde", serde(default))]
    pub hidden: Option<bool>,
    /// `AFRelationship`: `Source`, `Data`, `Alternative`, `Supplement` or `Unspecified` (default).
    #[cfg_attr(feature = "serde", serde(default))]
    pub relationship: Option<String>,
    /// MIME type (default: the data URL's).
    #[cfg_attr(feature = "serde", serde(default, rename = "type"))]
    pub mime_type: Option<String>,
}

/// An attachment by name (from `attachments`) or given directly.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum AttachmentRef {
    Name(String),
    File(Box<FileSpec>),
}

/// `watermark`: the text, or the text with its options.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum WatermarkSpec {
    Text(String),
    Options(Watermark),
}

impl WatermarkSpec {
    /// Options with pdfmake's defaults left unset; `None` when there is no text.
    pub fn options(&self) -> Option<Watermark> {
        let w = match self {
            Self::Text(text) => Watermark {
                text: Some(text.clone()),
                ..Default::default()
            },
            Self::Options(w) => w.clone(),
        };
        w.text
            .as_deref()
            .is_some_and(|t| !t.is_empty())
            .then_some(w)
    }

    pub(crate) fn is_inherit(&self) -> bool {
        matches!(self, Self::Text(t) if t == "inherit")
    }
}

/// Watermark options. Defaults: the document's default font, black, opacity 0.6, the
/// angle of the page diagonal and the biggest font size that fits the page.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Watermark {
    #[cfg_attr(feature = "serde", serde(default))]
    pub text: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub font: Option<String>,
    /// A size in points, or `"auto"` (the default).
    #[cfg_attr(feature = "serde", serde(default))]
    pub font_size: Option<Dimension>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub opacity: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub bold: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub italics: Option<bool>,
    /// Degrees, clockwise on the page.
    #[cfg_attr(feature = "serde", serde(default))]
    pub angle: Option<f32>,
}

/// Allows `content` to be a single node or an array of nodes.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum ContentInput {
    // An array is a `List` (never `Single(ContentNode::Array)`), so root-level nodes such
    // as `section` stay visible.
    List(Vec<ContentNode>),
    Single(Box<ContentNode>),
}

#[cfg(feature = "serde")]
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

    pub fn as_mut_slice(&mut self) -> Vec<&mut ContentNode> {
        match self {
            Self::Single(node) => vec![node.as_mut()],
            Self::List(nodes) => nodes.iter_mut().collect(),
        }
    }
}

/// Either static content, a callback reference (JSON) or a Rust closure.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum DynamicContent {
    Callback(CallbackRef),
    Static(ContentInput),
    #[cfg_attr(feature = "serde", serde(skip))]
    Fn(Func<PageContentFn>),
}

impl DynamicContent {
    /// A closure called for every page.
    pub fn func(f: impl Fn(&PageInfo) -> Option<ContentNode> + Send + Sync + 'static) -> Self {
        Self::Fn(Func(Arc::new(f)))
    }
}

/// `pageBreakBefore`: a callback reference (JSON) or a Rust closure.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum PageBreakBefore {
    Callback(CallbackRef),
    #[cfg_attr(feature = "serde", serde(skip))]
    Fn(Func<PageBreakFn>),
}

impl PageBreakBefore {
    pub fn func(f: impl for<'a> Fn(&PageBreakContext<'a>) -> bool + Send + Sync + 'static) -> Self {
        Self::Fn(Func(Arc::new(f)))
    }
}

/// A node in the `pdfmake` content tree.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum ContentNode {
    Text(String),
    Number(f64),
    Array(Vec<ContentNode>),
    Object(Box<ContentObject>),
}

impl ContentNode {
    /// A node that renders nothing.
    pub fn empty() -> Self {
        Self::Array(Vec::new())
    }
}

impl From<&str> for ContentNode {
    fn from(s: &str) -> Self {
        Self::Text(s.to_owned())
    }
}

impl From<String> for ContentNode {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}

impl From<&String> for ContentNode {
    fn from(s: &String) -> Self {
        Self::Text(s.clone())
    }
}

macro_rules! node_from_number {
    ($($t:ty),*) => {$(
        impl From<$t> for ContentNode {
            fn from(v: $t) -> Self {
                Self::Number(v as f64)
            }
        }
    )*};
}
node_from_number!(f64, f32, i32, u32, i64, u64, usize);

impl From<ContentObject> for ContentNode {
    fn from(o: ContentObject) -> Self {
        Self::Object(Box::new(o))
    }
}

impl<T: Into<ContentNode>> From<Vec<T>> for ContentNode {
    fn from(v: Vec<T>) -> Self {
        Self::Array(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<ContentNode>, const N: usize> From<[T; N]> for ContentNode {
    fn from(v: [T; N]) -> Self {
        Self::Array(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<ContentNode>> FromIterator<T> for ContentInput {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::List(iter.into_iter().map(Into::into).collect())
    }
}

/// Picks the variant from the input type in one pass. A derived untagged `Deserialize` would
/// buffer every subtree and try the variants in turn, which is slow (each failed attempt
/// builds an error; with `serde-wasm-bindgen` that is a JS `Error`) and hides the real error
/// behind "did not match any variant".
#[cfg(feature = "serde")]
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
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct ContentObject {
    #[cfg_attr(feature = "serde", serde(default))]
    pub text: Option<Box<ContentNode>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub stack: Option<Vec<ContentNode>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub columns: Option<Vec<ContentNode>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub ul: Option<Vec<ContentNode>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub ol: Option<Vec<ContentNode>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub table: Option<TableDefinition>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub layout: Option<TableLayoutSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub image: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub svg: Option<String>,
    /// Vector drawing: rectangles, ellipses, lines, polylines and SVG paths.
    #[cfg_attr(feature = "serde", serde(default))]
    pub canvas: Option<Vec<CanvasVector>>,
    /// Link annotations: a URL, a page number (1-based) or a named destination. Text inherits
    /// them from enclosing nodes and styles; images and SVGs use their own.
    #[cfg_attr(feature = "serde", serde(default))]
    pub link: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub link_to_page: Option<f64>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub link_to_destination: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub width: Option<Dimension>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub height: Option<Dimension>,
    /// Image/SVG: scale to fit inside `[width, height]` keeping aspect ratio. QR code: the
    /// size to fit in (a number).
    #[cfg_attr(feature = "serde", serde(default))]
    pub fit: Option<Fit>,
    /// Image/SVG: scale to cover the box and clip.
    #[cfg_attr(feature = "serde", serde(default))]
    pub cover: Option<ImageCover>,
    /// Image/SVG size constraints (aspect ratio is kept).
    #[cfg_attr(feature = "serde", serde(default))]
    pub max_width: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub max_height: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub min_width: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub min_height: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub column_gap: Option<f32>,
    /// Columns: the first column's content flows into the next columns, then onto the next
    /// page (newspaper style); the other columns only give their widths.
    #[cfg_attr(feature = "serde", serde(default))]
    pub snaking_columns: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default, rename = "type"))]
    pub list_type: Option<ListType>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub marker_color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub start: Option<i32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub reversed: Option<bool>,
    /// Ordered list separator: `"."` (default), or `[prefix, suffix]` e.g. `["(", ")"]`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub separator: Option<ListSeparator>,
    /// List item: overrides the list's marker type (`listType`).
    #[cfg_attr(feature = "serde", serde(default, rename = "listType"))]
    pub item_list_type: Option<ListType>,
    /// Ordered list item: explicit counter value.
    #[cfg_attr(feature = "serde", serde(default))]
    pub counter: Option<i32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_break: Option<PageBreak>,
    /// With `pageBreak`: orientation of the following pages. On `section`: page orientation.
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_orientation: Option<Inheritable<PageOrientation>>,

    // Positioning
    /// Places the node at these page coordinates (a missing `x` or `y` is 0), outside the
    /// flow: it takes no space, and its margins are ignored.
    #[cfg_attr(feature = "serde", serde(default))]
    pub absolute_position: Option<Position>,
    /// Moves the node by this offset from where it would be, outside the flow: it takes no
    /// space, and its margins are ignored.
    #[cfg_attr(feature = "serde", serde(default))]
    pub relative_position: Option<Position>,

    // Root-level `section` node (pdfmake 0.3)
    #[cfg_attr(feature = "serde", serde(default))]
    pub section: Option<Box<ContentNode>>,
    /// Section page size (`"inherit"` keeps the current page size).
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_size: Option<PageSizeSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_margins: Option<Inheritable<PageMarginsSpec>>,
    /// Section header: absent = document header, `null` = none, `"inherit"` = previous section's.
    #[cfg_attr(
        feature = "serde",
        serde(
            default,
            deserialize_with = "double_option",
            skip_serializing_if = "Option::is_none"
        )
    )]
    pub header: Option<Option<DynamicContent>>,
    #[cfg_attr(
        feature = "serde",
        serde(
            default,
            deserialize_with = "double_option",
            skip_serializing_if = "Option::is_none"
        )
    )]
    pub footer: Option<Option<DynamicContent>>,
    /// Section watermark: absent = document watermark, `null` = none, `"inherit"` =
    /// previous section's.
    #[cfg_attr(
        feature = "serde",
        serde(
            default,
            deserialize_with = "double_option",
            skip_serializing_if = "Option::is_none"
        )
    )]
    pub watermark: Option<Option<WatermarkSpec>>,

    // Attachments
    /// A file attachment icon (`width` 7 and `height` 18 by default).
    #[cfg_attr(feature = "serde", serde(default))]
    pub attachment: Option<AttachmentRef>,
    /// Attachment icon: `GraphPushPin`, `PaperclipTag`, `Paperclip`, `Graph`, `PushPin` or `Tag`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub icon: Option<String>,
    /// Image: opens this attachment when clicked.
    #[cfg_attr(feature = "serde", serde(default))]
    pub link_to_file: Option<AttachmentRef>,

    // QR codes
    /// QR code of this text (`background` and `foreground` color it, `fit` sizes it).
    #[cfg_attr(feature = "serde", serde(default))]
    pub qr: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub foreground: Option<ColorSpec>,
    /// QR code: quiet zone around the code, in modules (default 0).
    #[cfg_attr(feature = "serde", serde(default))]
    pub padding: Option<f32>,
    /// QR code version 1..=40 (default: the smallest that fits).
    #[cfg_attr(feature = "serde", serde(default))]
    pub version: Option<i32>,
    /// QR code error correction: `L` (default), `M`, `Q` or `H`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub ecc_level: Option<String>,
    /// QR code mode: `numeric`, `alphanumeric` or `octet` (default: the smallest).
    #[cfg_attr(feature = "serde", serde(default))]
    pub mode: Option<String>,
    /// QR code mask 0..=7 (default: the best).
    #[cfg_attr(feature = "serde", serde(default))]
    pub mask: Option<i32>,

    // Tables of contents and references
    /// A table of contents of the text nodes marked with `tocItem`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub toc: Option<Box<Toc>>,
    /// Lists this text node in the table of contents (`true`), the one with this id, or several.
    #[cfg_attr(feature = "serde", serde(default))]
    pub toc_item: Option<TocItem>,
    /// Style, margin and number style of this node's table of contents entry.
    #[cfg_attr(feature = "serde", serde(default))]
    pub toc_style: Option<StyleRef>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub toc_margin: Option<PageMarginsSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub toc_number_style: Option<StyleRef>,

    // Outlines (bookmarks)
    /// Text: adds the node's first line to the PDF outline.
    #[cfg_attr(feature = "serde", serde(default))]
    pub outline: Option<bool>,
    /// Title of the outline entry (default: the node's text).
    #[cfg_attr(feature = "serde", serde(default))]
    pub outline_text: Option<String>,
    /// Shows the entry's children when the document opens.
    #[cfg_attr(feature = "serde", serde(default))]
    pub outline_expanded: Option<bool>,
    /// `id` of the outline entry this one is nested in (an entry laid out before it).
    #[cfg_attr(feature = "serde", serde(default))]
    pub outline_parent_id: Option<String>,
    /// Text: the page number of the text node with this id (a link to it).
    #[cfg_attr(feature = "serde", serde(default))]
    pub page_reference: Option<String>,
    /// Text: the text of the text node with this id (a link to it).
    #[cfg_attr(feature = "serde", serde(default))]
    pub text_reference: Option<String>,

    #[cfg_attr(feature = "serde", serde(default))]
    pub style: Option<StyleRef>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin: Option<PageMarginsSpec>,
    /// Single sides; `margin` takes precedence (see [`MarginSides`]).
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_left: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_top: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_right: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_bottom: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub unbreakable: Option<bool>,
    /// Node id (`pageBreakBefore` node info; on text, the first line becomes the named
    /// destination for `linkToDestination`).
    #[cfg_attr(feature = "serde", serde(default))]
    pub id: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub headline_level: Option<u32>,

    // Inline style overrides
    #[cfg_attr(feature = "serde", serde(default))]
    pub font: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub font_size: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub bold: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub italics: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub color: Option<ColorSpec>,
    /// Text background color, or (on a `section`) the section background content.
    #[cfg_attr(
        feature = "serde",
        serde(
            default,
            deserialize_with = "double_option",
            skip_serializing_if = "Option::is_none"
        )
    )]
    pub background: Option<Option<DynamicContent>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub alignment: Option<Alignment>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub line_height: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub character_spacing: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub opacity: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration: Option<Decoration>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub leading_indent: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub preserve_leading_spaces: Option<bool>,
    /// Superscript / subscript: 58% of the font size, raised or lowered.
    #[cfg_attr(feature = "serde", serde(default))]
    pub sup: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub sub: Option<bool>,
    /// Keep the text on one line (no wrapping, no breaking of long words).
    #[cfg_attr(feature = "serde", serde(default))]
    pub no_wrap: Option<bool>,
    /// `"break-all"`: lines may break between any two characters.
    #[cfg_attr(feature = "serde", serde(default))]
    pub word_break: Option<WordBreak>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub preserve_trailing_spaces: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration_style: Option<DecorationStyle>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration_color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration_thickness: Option<f32>,
    /// OpenType features: `["smcp", "onum"]`, or `{ "liga": false }` to turn one off.
    #[cfg_attr(feature = "serde", serde(default))]
    pub font_features: Option<FontFeatures>,

    // Table cell properties
    /// Table cell: `top` (default), `middle` or `bottom` within its row.
    #[cfg_attr(feature = "serde", serde(default))]
    pub vertical_alignment: Option<VerticalAlignment>,
    /// Table: position of a table narrower than the available width.
    #[cfg_attr(feature = "serde", serde(default))]
    pub table_alignment: Option<Alignment>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub col_span: Option<usize>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub row_span: Option<usize>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub fill_color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub fill_opacity: Option<f32>,
    /// Table cell: a pattern fill `[name, color]` painted over the cell and its content.
    #[cfg_attr(feature = "serde", serde(default))]
    pub overlay_pattern: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub overlay_opacity: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub border: Option<[bool; 4]>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub border_color: Option<[Option<ColorSpec>; 4]>,
}

/// Ordered list separator.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum ListSeparator {
    Suffix(String),
    Wrap(Vec<Option<String>>),
}

/// Entry of the document-level `images` dictionary.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum ImageSource {
    Url(String),
    Object {
        url: String,
        #[cfg_attr(feature = "serde", serde(default))]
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
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct ImageCover {
    #[cfg_attr(feature = "serde", serde(default))]
    pub width: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub height: Option<f32>,
    /// `top`, `center` (default) or `bottom`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub valign: Option<String>,
    /// `left`, `center` (default) or `right`.
    #[cfg_attr(feature = "serde", serde(default))]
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

    /// Text `background`: a color, or a pattern fill `[name, color]`.
    pub fn background_fill(&self) -> Option<ColorSpec> {
        match self.background.as_ref()?.as_ref()? {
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
}

/// A tiling pattern (pdfkit `doc.pattern`): a content stream drawn in the color of each
/// fill that uses it, repeated every `xStep` / `yStep` points.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct PatternDefinition {
    /// `[left, bottom, right, top]` of one cell, in pattern space.
    pub bounding_box: [f32; 4],
    pub x_step: f32,
    pub y_step: f32,
    /// PDF path operators, such as `"1 w 0 1 m 4 5 l s"`.
    pub pattern: String,
    /// Accepted for pdfmake compatibility; patterns always take the fill's color.
    #[cfg_attr(feature = "serde", serde(default))]
    pub colored: Option<bool>,
}

/// `fit`: `[width, height]` for images and SVGs, a size for QR codes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum Fit {
    Box([f32; 2]),
    Size(f32),
}

/// Table definition (`table` property on `ContentObject`).
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct TableDefinition {
    #[cfg_attr(feature = "serde", serde(default))]
    pub body: Vec<Vec<ContentNode>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub widths: Option<TableWidths>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub heights: Option<TableHeights>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub header_rows: Option<usize>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub dont_break_rows: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub keep_with_header_rows: Option<usize>,
    /// Extension (not in pdfmake): the alignment of each column's cells. A cell's own
    /// `alignment` or style wins; `null` or a missing entry keeps the inherited alignment.
    #[cfg_attr(feature = "serde", serde(default))]
    pub column_alignments: Option<Vec<Option<Alignment>>>,
}

/// Table column widths: one spec per column, or a single spec applied to every column.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum TableWidths {
    PerColumn(Vec<Dimension>),
    All(Dimension),
}

/// Table row height specification.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum TableHeights {
    Uniform(f32),
    PerRow(Vec<f32>),
    Callback(CallbackRef),
    /// `(row, table, None)`: the row's minimum height.
    #[cfg_attr(feature = "serde", serde(skip))]
    Fn(Func<TableNumberFn>),
}

/// Table layout reference: either a named preset/registered layout or an inline custom layout.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum TableLayoutSpec {
    Name(String),
    Inline(Box<InlineTableLayout>),
}

/// Value in an inline table layout: static value or JS callback reference.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum LayoutNumber {
    Static(f32),
    Callback(CallbackRef),
    #[cfg_attr(feature = "serde", serde(skip))]
    Fn(Func<TableNumberFn>),
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum LayoutColor {
    Callback(CallbackRef),
    Static(Option<ColorSpec>),
    #[cfg_attr(feature = "serde", serde(skip))]
    Fn(Func<TableColorFn>),
}

/// Inline/custom table layout definition (can contain static values or `{ __cbId }` callbacks).
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct InlineTableLayout {
    #[cfg_attr(feature = "serde", serde(default))]
    pub h_line_width: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub v_line_width: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub h_line_color: Option<LayoutColor>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub v_line_color: Option<LayoutColor>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub padding_left: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub padding_right: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub padding_top: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub padding_bottom: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub fill_color: Option<LayoutColor>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub fill_opacity: Option<LayoutNumber>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub default_border: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub h_line_style: Option<LayoutLineStyle>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub v_line_style: Option<LayoutLineStyle>,
}

/// A table line style: `{ dash: { length, space } }`, or `null` for a solid line.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct LineStyle {
    #[cfg_attr(feature = "serde", serde(default))]
    pub dash: Option<CanvasDash>,
}

impl LineStyle {
    /// A dashed line: `length` on, `space` off.
    pub fn dashed(length: f32, space: f32) -> Self {
        Self {
            dash: Some(CanvasDash {
                length,
                space: Some(space),
                phase: None,
            }),
        }
    }
}

/// `hLineStyle` / `vLineStyle` of a table layout.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum LayoutLineStyle {
    Callback(CallbackRef),
    Static(Option<LineStyle>),
    #[cfg_attr(feature = "serde", serde(skip))]
    Fn(Func<TableLineStyleFn>),
}

/// Width or height: a number, `"auto"`, `"*"` or a percentage such as `"35%"`. Like
/// pdfmake, any other string reads as `"*"`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dimension {
    /// A size in points.
    Fixed(f32),
    /// `"auto"`: sized to the content.
    Auto,
    /// `"*"`: an equal share of the space the other columns leave.
    Fill,
    /// `"35%"`: a percentage of the available space.
    Percent(f32),
}

impl Dimension {
    pub fn from_keyword(k: &str) -> Self {
        let k = k.trim();
        if k == "auto" {
            Self::Auto
        } else if let Some(p) = k.strip_suffix('%') {
            Self::Percent(p.trim().parse().unwrap_or(0.0))
        } else {
            Self::Fill
        }
    }
}

impl From<f32> for Dimension {
    fn from(v: f32) -> Self {
        Self::Fixed(v)
    }
}

#[cfg(feature = "serde")]
impl Serialize for Dimension {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Fixed(v) => s.serialize_f32(*v),
            Self::Auto => s.serialize_str("auto"),
            Self::Fill => s.serialize_str("*"),
            Self::Percent(p) => s.serialize_str(&format!("{p}%")),
        }
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for Dimension {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = Dimension;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a number, \"auto\", \"*\" or a percentage")
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Dimension, E> {
                Ok(Dimension::Fixed(v as f32))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Dimension, E> {
                Ok(Dimension::Fixed(v as f32))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Dimension, E> {
                Ok(Dimension::Fixed(v as f32))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Dimension, E> {
                Ok(Dimension::from_keyword(v))
            }
        }
        d.deserialize_any(V)
    }
}

/// Reference to one or more named styles.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum StyleRef {
    Single(String),
    /// Several, applied in order (names and style objects).
    Multiple(Vec<StyleRef>),
    /// Style properties given directly (`style: { bold: true }`).
    Inline(Box<Style>),
}

/// `absolutePosition` / `relativePosition` coordinates, in points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Position {
    #[cfg_attr(feature = "serde", serde(default))]
    pub x: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub y: Option<f32>,
}

/// `toc`: a table of contents (a title and a borderless table of entries and page numbers).
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Toc {
    /// Matches `tocItem` ids (default: `tocItem: true` items).
    #[cfg_attr(feature = "serde", serde(default))]
    pub id: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub title: Option<Box<ContentNode>>,
    /// Style of the entry texts (and of the page numbers without `numberStyle`).
    #[cfg_attr(feature = "serde", serde(default))]
    pub text_style: Option<StyleRef>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub number_style: Option<StyleRef>,
    /// Margin of each entry (default `[0, 0, 0, 0]`).
    #[cfg_attr(feature = "serde", serde(default))]
    pub text_margin: Option<PageMarginsSpec>,
    /// `"title"` sorts the entries by their text (default: document order).
    #[cfg_attr(feature = "serde", serde(default))]
    pub sort_by: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub sort_locale: Option<String>,
    /// Also adds the entries to the PDF outline.
    #[cfg_attr(feature = "serde", serde(default))]
    pub outlines: Option<bool>,
    /// Without entries, leave out the title too.
    #[cfg_attr(feature = "serde", serde(default))]
    pub hide_empty: Option<bool>,
}

/// `tocItem`: `true` (the default table of contents), a table of contents id, or several.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum TocItem {
    Flag(bool),
    Id(String),
    List(Vec<TocItem>),
}

impl TocItem {
    /// The table of contents ids (pdfmake: anything but a string is the default one).
    pub fn ids(&self) -> Vec<&str> {
        match self {
            Self::Flag(false) => Vec::new(),
            Self::List(items) => items
                .iter()
                .map(|i| match i {
                    Self::Id(id) => id.as_str(),
                    _ => DEFAULT_TOC_ID,
                })
                .collect(),
            Self::Id(id) => vec![id.as_str()],
            Self::Flag(true) => vec![DEFAULT_TOC_ID],
        }
    }
}

/// Id of the table of contents without an `id`.
pub const DEFAULT_TOC_ID: &str = "_default_";

/// Reusable style definition.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct Style {
    /// Named styles this style is based on (its own properties win, then later names).
    #[cfg_attr(feature = "serde", serde(default))]
    pub extends: Option<StyleNames>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub font: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub font_size: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub bold: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub italics: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub background: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub alignment: Option<Alignment>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub line_height: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub character_spacing: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin: Option<PageMarginsSpec>,
    /// Single sides; `margin` takes precedence (see [`MarginSides`]).
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_left: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_top: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_right: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub margin_bottom: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub column_gap: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration: Option<Decoration>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub link: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub link_to_page: Option<f64>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub link_to_destination: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub opacity: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub leading_indent: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub preserve_leading_spaces: Option<bool>,
    /// Superscript / subscript: 58% of the font size, raised or lowered.
    #[cfg_attr(feature = "serde", serde(default))]
    pub sup: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub sub: Option<bool>,
    /// Keep the text on one line (no wrapping, no breaking of long words).
    #[cfg_attr(feature = "serde", serde(default))]
    pub no_wrap: Option<bool>,
    /// `"break-all"`: lines may break between any two characters.
    #[cfg_attr(feature = "serde", serde(default))]
    pub word_break: Option<WordBreak>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub preserve_trailing_spaces: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration_style: Option<DecorationStyle>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration_color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub decoration_thickness: Option<f32>,
    /// OpenType features: `["smcp", "onum"]`, or `{ "liga": false }` to turn one off.
    #[cfg_attr(feature = "serde", serde(default))]
    pub font_features: Option<FontFeatures>,
}

/// Link targets of a node or style (any of them may be set; each makes its own annotation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkTargets {
    pub url: Option<std::rc::Rc<str>>,
    /// 1-based page number.
    pub page: Option<u32>,
    pub destination: Option<std::rc::Rc<str>>,
}

impl LinkTargets {
    /// `base` with the targets in `link`, `link_to_page` and `link_to_destination` replaced;
    /// `None` when nothing changes.
    pub fn merge(
        base: Option<&std::rc::Rc<Self>>,
        link: Option<&String>,
        page: Option<f64>,
        destination: Option<&String>,
    ) -> Option<std::rc::Rc<Self>> {
        if link.is_none() && page.is_none() && destination.is_none() {
            return None;
        }
        let mut out = base.map(|b| (**b).clone()).unwrap_or_default();
        if let Some(url) = link {
            out.url = Some(url.as_str().into());
        }
        if let Some(page) = page {
            out.page = (page.is_finite() && page >= 1.0).then_some(page as u32);
        }
        if let Some(name) = destination {
            out.destination = Some(name.as_str().into());
        }
        Some(std::rc::Rc::new(out))
    }

    pub fn is_empty(&self) -> bool {
        self.url.is_none() && self.page.is_none() && self.destination.is_none()
    }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum Alignment {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

/// Page break directive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum PageBreak {
    Before,
    After,
}

/// Page orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum PageOrientation {
    #[default]
    Portrait,
    Landscape,
}

/// Page size in PDF points (1/72 inch).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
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
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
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
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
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
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum PageMarginsSpec {
    Uniform(f32),
    Pair([f32; 2]),
    Quad([f32; 4]),
    Object {
        #[cfg_attr(feature = "serde", serde(default))]
        left: f32,
        #[cfg_attr(feature = "serde", serde(default))]
        top: f32,
        #[cfg_attr(feature = "serde", serde(default))]
        right: f32,
        #[cfg_attr(feature = "serde", serde(default))]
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

/// OpenType features of a font (`fontFeatures`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum FontFeatures {
    /// Features to turn on: `["smcp", "onum"]` (`"-liga"` turns one off).
    List(Vec<String>),
    /// Features on (`true`) or off (`false`): `{ "liga": false }`.
    Map(NamedList<bool>),
}

impl FontFeatures {
    /// The features as `tag` (on) and `-tag` (off), in order.
    pub fn settings(&self) -> Vec<String> {
        match self {
            Self::List(tags) => tags.clone(),
            Self::Map(map) => map
                .0
                .iter()
                .map(|(tag, on)| if *on { tag.clone() } else { format!("-{tag}") })
                .collect(),
        }
    }
}

/// `extends` of a named style: the names of the styles it is based on.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum StyleNames {
    One(String),
    Many(Vec<String>),
}

impl StyleNames {
    pub fn names(&self) -> &[String] {
        match self {
            Self::One(name) => std::slice::from_ref(name),
            Self::Many(names) => names,
        }
    }
}

/// A custom `info` value.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum InfoValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// PDF document metadata.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct DocumentInfo {
    #[cfg_attr(feature = "serde", serde(default))]
    pub title: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub author: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub subject: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub keywords: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub creator: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub producer: Option<String>,
    /// A PDF date, `D:YYYYMMDDHHmmssZ` (the TS package converts `Date` objects).
    #[cfg_attr(feature = "serde", serde(default))]
    pub creation_date: Option<String>,
    /// A PDF date, `D:YYYYMMDDHHmmssZ` (the TS package converts `Date` objects).
    #[cfg_attr(feature = "serde", serde(default))]
    pub mod_date: Option<String>,
    /// `"True"`, `"False"` or `"Unknown"`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub trapped: Option<String>,
    /// Other entries, written as given (spaces removed from the keys); empty values are
    /// skipped.
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub custom: std::collections::BTreeMap<String, Option<InfoValue>>,
}

/// PDF encryption permissions.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct PdfPermissions {
    #[cfg_attr(feature = "serde", serde(default))]
    pub printing: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub modifying: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub copying: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub annotating: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub filling_forms: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub content_accessibility: Option<bool>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub document_assembly: Option<bool>,
}

/// One element of a `canvas` node (pdfmake's vector types). Coordinates are relative to the
/// canvas's top-left corner, except `path`, which pdfmake draws in page coordinates.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "camelCase"))]
pub struct CanvasVector {
    /// `rect`, `ellipse`, `line`, `polyline` or `path`.
    #[cfg_attr(feature = "serde", serde(rename = "type"))]
    pub kind: CanvasKind,
    // rect / ellipse
    #[cfg_attr(feature = "serde", serde(default))]
    pub x: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub y: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub w: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub h: Option<f32>,
    /// Corner radius: one value or `[topLeft, topRight, bottomRight, bottomLeft]`.
    #[cfg_attr(feature = "serde", serde(default))]
    pub r: Option<CornerRadius>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub r1: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub r2: Option<f32>,
    // line
    #[cfg_attr(feature = "serde", serde(default))]
    pub x1: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub y1: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub x2: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub y2: Option<f32>,
    // polyline
    #[cfg_attr(feature = "serde", serde(default))]
    pub points: Option<Vec<CanvasPoint>>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub close_path: Option<bool>,
    // path
    #[cfg_attr(feature = "serde", serde(default))]
    pub d: Option<String>,
    // painting
    #[cfg_attr(feature = "serde", serde(default))]
    pub color: Option<CanvasColor>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub line_color: Option<ColorSpec>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub line_width: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub fill_opacity: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub stroke_opacity: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub dash: Option<CanvasDash>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub line_join: Option<LineJoin>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub line_cap: Option<LineCap>,
    /// Horizontal gradient colors for `rect` and `ellipse` (evenly spaced stops).
    #[cfg_attr(feature = "serde", serde(default))]
    pub linear_gradient: Option<Vec<ColorSpec>>,
}

#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CanvasPoint {
    #[cfg_attr(feature = "serde", serde(default))]
    pub x: f32,
    #[cfg_attr(feature = "serde", serde(default))]
    pub y: f32,
}

/// `dash: { length, space, phase }` (`space` defaults to `length`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct CanvasDash {
    #[cfg_attr(feature = "serde", serde(default))]
    pub length: f32,
    #[cfg_attr(feature = "serde", serde(default))]
    pub space: Option<f32>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub phase: Option<f32>,
}

/// Canvas fill: a color, or a pattern fill `[patternName, color]` (`Color`; `Pattern` holds
/// other arrays, painted with their second item).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum CanvasColor {
    Color(ColorSpec),
    Pattern(Vec<String>),
}

impl CanvasColor {
    /// The fill color: `None` for an empty value, which pdfmake treats as unset; black for a
    /// string that is not a color.
    pub fn fill(&self) -> Option<Color> {
        let spec = match self {
            Self::Color(ColorSpec::Pattern { color, .. }) => ColorSpec::parse(color),
            Self::Color(c) => c.clone(),
            Self::Pattern(p) => ColorSpec::parse(p.get(1)?),
        };
        (!spec.is_empty()).then(|| spec.color().unwrap_or(Color::BLACK))
    }

    /// The pattern of a pattern fill.
    pub fn pattern_name(&self) -> Option<&str> {
        match self {
            Self::Color(ColorSpec::Pattern { name, .. }) => Some(name),
            _ => None,
        }
    }
}

impl From<ColorSpec> for CanvasColor {
    fn from(c: ColorSpec) -> Self {
        Self::Color(c)
    }
}

impl From<Color> for CanvasColor {
    fn from(c: Color) -> Self {
        Self::Color(c.into())
    }
}

impl From<&str> for CanvasColor {
    fn from(c: &str) -> Self {
        Self::Color(c.into())
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum CornerRadius {
    All(f32),
    Corners(Vec<f32>),
}

/// CSS named colors (pdfkit's `namedColors`), sorted by name.
#[rustfmt::skip]
const NAMED_COLORS: &[(&str, [u8; 3])] = &[
    ("aliceblue", [240, 248, 255]),
    ("antiquewhite", [250, 235, 215]),
    ("aqua", [0, 255, 255]),
    ("aquamarine", [127, 255, 212]),
    ("azure", [240, 255, 255]),
    ("beige", [245, 245, 220]),
    ("bisque", [255, 228, 196]),
    ("black", [0, 0, 0]),
    ("blanchedalmond", [255, 235, 205]),
    ("blue", [0, 0, 255]),
    ("blueviolet", [138, 43, 226]),
    ("brown", [165, 42, 42]),
    ("burlywood", [222, 184, 135]),
    ("cadetblue", [95, 158, 160]),
    ("chartreuse", [127, 255, 0]),
    ("chocolate", [210, 105, 30]),
    ("coral", [255, 127, 80]),
    ("cornflowerblue", [100, 149, 237]),
    ("cornsilk", [255, 248, 220]),
    ("crimson", [220, 20, 60]),
    ("cyan", [0, 255, 255]),
    ("darkblue", [0, 0, 139]),
    ("darkcyan", [0, 139, 139]),
    ("darkgoldenrod", [184, 134, 11]),
    ("darkgray", [169, 169, 169]),
    ("darkgreen", [0, 100, 0]),
    ("darkgrey", [169, 169, 169]),
    ("darkkhaki", [189, 183, 107]),
    ("darkmagenta", [139, 0, 139]),
    ("darkolivegreen", [85, 107, 47]),
    ("darkorange", [255, 140, 0]),
    ("darkorchid", [153, 50, 204]),
    ("darkred", [139, 0, 0]),
    ("darksalmon", [233, 150, 122]),
    ("darkseagreen", [143, 188, 143]),
    ("darkslateblue", [72, 61, 139]),
    ("darkslategray", [47, 79, 79]),
    ("darkslategrey", [47, 79, 79]),
    ("darkturquoise", [0, 206, 209]),
    ("darkviolet", [148, 0, 211]),
    ("deeppink", [255, 20, 147]),
    ("deepskyblue", [0, 191, 255]),
    ("dimgray", [105, 105, 105]),
    ("dimgrey", [105, 105, 105]),
    ("dodgerblue", [30, 144, 255]),
    ("firebrick", [178, 34, 34]),
    ("floralwhite", [255, 250, 240]),
    ("forestgreen", [34, 139, 34]),
    ("fuchsia", [255, 0, 255]),
    ("gainsboro", [220, 220, 220]),
    ("ghostwhite", [248, 248, 255]),
    ("gold", [255, 215, 0]),
    ("goldenrod", [218, 165, 32]),
    ("gray", [128, 128, 128]),
    ("green", [0, 128, 0]),
    ("greenyellow", [173, 255, 47]),
    ("grey", [128, 128, 128]),
    ("honeydew", [240, 255, 240]),
    ("hotpink", [255, 105, 180]),
    ("indianred", [205, 92, 92]),
    ("indigo", [75, 0, 130]),
    ("ivory", [255, 255, 240]),
    ("khaki", [240, 230, 140]),
    ("lavender", [230, 230, 250]),
    ("lavenderblush", [255, 240, 245]),
    ("lawngreen", [124, 252, 0]),
    ("lemonchiffon", [255, 250, 205]),
    ("lightblue", [173, 216, 230]),
    ("lightcoral", [240, 128, 128]),
    ("lightcyan", [224, 255, 255]),
    ("lightgoldenrodyellow", [250, 250, 210]),
    ("lightgray", [211, 211, 211]),
    ("lightgreen", [144, 238, 144]),
    ("lightgrey", [211, 211, 211]),
    ("lightpink", [255, 182, 193]),
    ("lightsalmon", [255, 160, 122]),
    ("lightseagreen", [32, 178, 170]),
    ("lightskyblue", [135, 206, 250]),
    ("lightslategray", [119, 136, 153]),
    ("lightslategrey", [119, 136, 153]),
    ("lightsteelblue", [176, 196, 222]),
    ("lightyellow", [255, 255, 224]),
    ("lime", [0, 255, 0]),
    ("limegreen", [50, 205, 50]),
    ("linen", [250, 240, 230]),
    ("magenta", [255, 0, 255]),
    ("maroon", [128, 0, 0]),
    ("mediumaquamarine", [102, 205, 170]),
    ("mediumblue", [0, 0, 205]),
    ("mediumorchid", [186, 85, 211]),
    ("mediumpurple", [147, 112, 219]),
    ("mediumseagreen", [60, 179, 113]),
    ("mediumslateblue", [123, 104, 238]),
    ("mediumspringgreen", [0, 250, 154]),
    ("mediumturquoise", [72, 209, 204]),
    ("mediumvioletred", [199, 21, 133]),
    ("midnightblue", [25, 25, 112]),
    ("mintcream", [245, 255, 250]),
    ("mistyrose", [255, 228, 225]),
    ("moccasin", [255, 228, 181]),
    ("navajowhite", [255, 222, 173]),
    ("navy", [0, 0, 128]),
    ("oldlace", [253, 245, 230]),
    ("olive", [128, 128, 0]),
    ("olivedrab", [107, 142, 35]),
    ("orange", [255, 165, 0]),
    ("orangered", [255, 69, 0]),
    ("orchid", [218, 112, 214]),
    ("palegoldenrod", [238, 232, 170]),
    ("palegreen", [152, 251, 152]),
    ("paleturquoise", [175, 238, 238]),
    ("palevioletred", [219, 112, 147]),
    ("papayawhip", [255, 239, 213]),
    ("peachpuff", [255, 218, 185]),
    ("peru", [205, 133, 63]),
    ("pink", [255, 192, 203]),
    ("plum", [221, 160, 221]),
    ("powderblue", [176, 224, 230]),
    ("purple", [128, 0, 128]),
    ("red", [255, 0, 0]),
    ("rosybrown", [188, 143, 143]),
    ("royalblue", [65, 105, 225]),
    ("saddlebrown", [139, 69, 19]),
    ("salmon", [250, 128, 114]),
    ("sandybrown", [244, 164, 96]),
    ("seagreen", [46, 139, 87]),
    ("seashell", [255, 245, 238]),
    ("sienna", [160, 82, 45]),
    ("silver", [192, 192, 192]),
    ("skyblue", [135, 206, 235]),
    ("slateblue", [106, 90, 205]),
    ("slategray", [112, 128, 144]),
    ("slategrey", [112, 128, 144]),
    ("snow", [255, 250, 250]),
    ("springgreen", [0, 255, 127]),
    ("steelblue", [70, 130, 180]),
    ("tan", [210, 180, 140]),
    ("teal", [0, 128, 128]),
    ("thistle", [216, 191, 216]),
    ("tomato", [255, 99, 71]),
    ("turquoise", [64, 224, 208]),
    ("violet", [238, 130, 238]),
    ("wheat", [245, 222, 179]),
    ("white", [255, 255, 255]),
    ("whitesmoke", [245, 245, 245]),
    ("yellow", [255, 255, 0]),
    ("yellowgreen", [154, 205, 50]),
];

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

    /// From 8-bit channels.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
        }
    }

    /// From `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// `#rrggbb`.
    pub fn to_hex(&self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
    }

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
        let name = s.to_ascii_lowercase();
        let i = NAMED_COLORS
            .binary_search_by(|(n, _)| (*n).cmp(name.as_str()))
            .ok()?;
        let [r, g, b] = NAMED_COLORS[i].1;
        Some(Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
        })
    }
}

/// Deserializes a document definition and returns the paths of the properties the model does
/// not know (`content[2].fontFeatures`, `styles.header.fontSze`), in the order the deserializer visits
/// them (key order for `serde_json` values). Properties inside
/// values that can take several shapes (such as `header` objects) are not reported.
#[cfg(feature = "serde")]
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
#[cfg(feature = "serde")]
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
