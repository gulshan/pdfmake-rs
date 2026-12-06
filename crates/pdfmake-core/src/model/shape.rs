//! `Deserialize` for enums whose variant follows from the JSON type of the input (string,
//! number, array, object...).
//!
//! A derived `#[serde(untagged)]` `Deserialize` buffers the input and tries the variants in
//! turn: every failed attempt builds an error, and a bad input only reports "did not match
//! any variant". [`Shape`] picks the variant in one pass and reports the actual problem.
//! `Serialize` stays derived (`untagged` is cheap there).
//!
//! A callback (`{ "__cbId": n }`, written by the TypeScript bridge) is told apart from other
//! objects by its first key.

use serde::de::{
    value::{
        BoolDeserializer, F64Deserializer, MapAccessDeserializer, SeqAccessDeserializer,
        StrDeserializer, StringDeserializer,
    },
    DeserializeOwned, DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Unexpected,
    Visitor,
};
use serde::{Deserialize, Deserializer};

use super::{
    AttachmentRef, CallbackRef, CanvasColor, ColorSpec, ContentInput, ContentNode, CornerRadius,
    Dimension, DynamicContent, Fit, FontFeatures, ImageSource, InfoValue, InheritKeyword,
    Inheritable, LayoutColor, LayoutLineStyle, LayoutNumber, ListSeparator, PageBreakBefore,
    PageMarginsSpec, PageSizeSpec, StyleNames, StyleRef, TableHeights, TableLayoutSpec,
    TableWidths, TocItem, WatermarkSpec,
};

/// An enum read by input type. Each method builds the value from one kind of input; the
/// defaults reject that kind.
pub(crate) trait Shape: Sized {
    /// What the input may be, for error messages.
    const EXPECTING: &'static str;

    fn from_unit<E: Error>() -> Result<Self, E> {
        Err(E::invalid_type(Unexpected::Unit, &Self::EXPECTING))
    }

    fn from_bool<E: Error>(v: bool) -> Result<Self, E> {
        Err(E::invalid_type(Unexpected::Bool(v), &Self::EXPECTING))
    }

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Err(E::invalid_type(Unexpected::Float(v), &Self::EXPECTING))
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Err(E::invalid_type(Unexpected::Str(v), &Self::EXPECTING))
    }

    fn from_string<E: Error>(v: String) -> Result<Self, E> {
        Self::from_str(&v)
    }

    fn from_seq<'de, A: SeqAccess<'de>>(_: A) -> Result<Self, A::Error> {
        Err(A::Error::invalid_type(Unexpected::Seq, &Self::EXPECTING))
    }

    fn from_map<'de, A: MapAccess<'de>>(_: A) -> Result<Self, A::Error> {
        Err(A::Error::invalid_type(Unexpected::Map, &Self::EXPECTING))
    }
}

/// Deserializes a [`Shape`] with `deserialize_any`.
pub(crate) fn deserialize<'de, T: Shape, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    struct V<T>(std::marker::PhantomData<T>);

    impl<'de, T: Shape> Visitor<'de> for V<T> {
        type Value = T;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str(T::EXPECTING)
        }

        fn visit_unit<E: Error>(self) -> Result<T, E> {
            T::from_unit()
        }

        fn visit_none<E: Error>(self) -> Result<T, E> {
            T::from_unit()
        }

        fn visit_bool<E: Error>(self, v: bool) -> Result<T, E> {
            T::from_bool(v)
        }

        fn visit_i64<E: Error>(self, v: i64) -> Result<T, E> {
            T::from_f64(v as f64)
        }

        fn visit_u64<E: Error>(self, v: u64) -> Result<T, E> {
            T::from_f64(v as f64)
        }

        fn visit_f64<E: Error>(self, v: f64) -> Result<T, E> {
            T::from_f64(v)
        }

        fn visit_str<E: Error>(self, v: &str) -> Result<T, E> {
            T::from_str(v)
        }

        fn visit_string<E: Error>(self, v: String) -> Result<T, E> {
            T::from_string(v)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<T, A::Error> {
            T::from_seq(seq)
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::from_map(map)
        }
    }

    d.deserialize_any(V(std::marker::PhantomData))
}

/// Reads the rest of an array as `T` (e.g. a `Vec`).
fn seq<'de, T: Deserialize<'de>, A: SeqAccess<'de>>(seq: A) -> Result<T, A::Error> {
    T::deserialize(SeqAccessDeserializer::new(seq))
}

/// Reads the rest of an object as `T` (a struct).
fn map<'de, T: Deserialize<'de>, A: MapAccess<'de>>(map: A) -> Result<T, A::Error> {
    T::deserialize(MapAccessDeserializer::new(map))
}

/// An object: a callback (`{ "__cbId": n }`) or, read as `T`, anything else.
enum CallbackOr<T> {
    Callback(CallbackRef),
    Other(T),
}

fn callback_or<'de, T: Deserialize<'de>, A: MapAccess<'de>>(
    mut m: A,
) -> Result<CallbackOr<T>, A::Error> {
    let Some(first) = m.next_key::<String>()? else {
        return map(m).map(CallbackOr::Other);
    };
    if first == "__cbId" {
        let cb_id = m.next_value()?;
        if let Some(key) = m.next_key::<String>()? {
            return Err(A::Error::custom(format!(
                "unknown field `{key}` in a callback reference"
            )));
        }
        return Ok(CallbackOr::Callback(CallbackRef { cb_id }));
    }
    T::deserialize(MapAccessDeserializer::new(Replay {
        first: Some(first),
        map: m,
    }))
    .map(CallbackOr::Other)
}

/// Gives back a key already read, then the rest of the map.
struct Replay<A> {
    first: Option<String>,
    map: A,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for Replay<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        match self.first.take() {
            Some(key) => seed.deserialize(StringDeserializer::new(key)).map(Some),
            None => self.map.next_key_seed(seed),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        self.map.next_value_seed(seed)
    }

    fn size_hint(&self) -> Option<usize> {
        self.map
            .size_hint()
            .map(|n| n + usize::from(self.first.is_some()))
    }
}

/// Only a callback: an object with nothing but `__cbId`.
fn callback<'de, A: MapAccess<'de>>(m: A) -> Result<CallbackRef, A::Error> {
    match callback_or::<IgnoredAny, A>(m)? {
        CallbackOr::Callback(cb) => Ok(cb),
        CallbackOr::Other(_) => Err(A::Error::custom("expected a callback")),
    }
}

macro_rules! shape_deserialize {
    ($($t:ty),* $(,)?) => {$(
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                deserialize(d)
            }
        }
    )*};
}

shape_deserialize!(
    AttachmentRef,
    CanvasColor,
    CornerRadius,
    DynamicContent,
    Fit,
    FontFeatures,
    ImageSource,
    InfoValue,
    LayoutColor,
    LayoutLineStyle,
    LayoutNumber,
    ListSeparator,
    PageBreakBefore,
    PageMarginsSpec,
    PageSizeSpec,
    StyleNames,
    StyleRef,
    TableHeights,
    TableLayoutSpec,
    TableWidths,
    TocItem,
    WatermarkSpec,
);

impl Shape for PageMarginsSpec {
    const EXPECTING: &'static str =
        "a number, [horizontal, vertical], [left, top, right, bottom] or { left, top, right, bottom }";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::Uniform(v as f32))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        let v: Vec<f32> = seq(s)?;
        match v[..] {
            [h, v] => Ok(Self::Pair([h, v])),
            [l, t, r, b] => Ok(Self::Quad([l, t, r, b])),
            _ => Err(A::Error::invalid_length(v.len(), &Self::EXPECTING)),
        }
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Sides {
            #[serde(default)]
            left: f32,
            #[serde(default)]
            top: f32,
            #[serde(default)]
            right: f32,
            #[serde(default)]
            bottom: f32,
        }
        let Sides {
            left,
            top,
            right,
            bottom,
        } = map(m)?;
        Ok(Self::Object {
            left,
            top,
            right,
            bottom,
        })
    }
}

impl Shape for StyleRef {
    const EXPECTING: &'static str = "a style name, a style object or an array of them";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Single(v.to_owned()))
    }

    fn from_string<E: Error>(v: String) -> Result<Self, E> {
        Ok(Self::Single(v))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::Multiple)
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        map(m).map(Self::Inline)
    }
}

impl Shape for Fit {
    const EXPECTING: &'static str = "a size or [width, height]";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::Size(v as f32))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::Box)
    }
}

impl Shape for TableWidths {
    const EXPECTING: &'static str = "a width or an array of widths";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::All(Dimension::Fixed(v as f32)))
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Dimension::deserialize(StrDeserializer::new(v)).map(Self::All)
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::PerColumn)
    }
}

impl Shape for TableHeights {
    const EXPECTING: &'static str = "a height, an array of heights or a callback";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::Uniform(v as f32))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::PerRow)
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        callback(m).map(Self::Callback)
    }
}

impl Shape for TableLayoutSpec {
    const EXPECTING: &'static str = "a layout name or a layout object";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Name(v.to_owned()))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        map(m).map(Self::Inline)
    }
}

impl Shape for LayoutNumber {
    const EXPECTING: &'static str = "a number or a callback";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::Static(v as f32))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        callback(m).map(Self::Callback)
    }
}

impl Shape for LayoutColor {
    const EXPECTING: &'static str = "a color, null or a callback";

    fn from_unit<E: Error>() -> Result<Self, E> {
        Ok(Self::Static(None))
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        ColorSpec::parse_strict(v)
            .map(|c| Self::Static(Some(c)))
            .map_err(E::custom)
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        ColorSpec::deserialize(SeqAccessDeserializer::new(s)).map(|c| Self::Static(Some(c)))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        callback(m).map(Self::Callback)
    }
}

impl Shape for LayoutLineStyle {
    const EXPECTING: &'static str = "a line style object, null or a callback";

    fn from_unit<E: Error>() -> Result<Self, E> {
        Ok(Self::Static(None))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        Ok(match callback_or(m)? {
            CallbackOr::Callback(cb) => Self::Callback(cb),
            CallbackOr::Other(style) => Self::Static(Some(style)),
        })
    }
}

impl Shape for PageBreakBefore {
    const EXPECTING: &'static str = "a callback";

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        callback(m).map(Self::Callback)
    }
}

/// Header, footer and background: content (as `ContentInput` reads it) or a callback.
impl Shape for DynamicContent {
    const EXPECTING: &'static str = "content or a callback";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::Static(ContentInput::Single(Box::new(
            ContentNode::Number(v),
        ))))
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Static(ContentInput::Single(Box::new(v.into()))))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(|nodes| Self::Static(ContentInput::List(nodes)))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        Ok(match callback_or(m)? {
            CallbackOr::Callback(cb) => Self::Callback(cb),
            CallbackOr::Other(obj) => Self::Static(ContentInput::Single(Box::new(
                ContentNode::Object(Box::new(obj)),
            ))),
        })
    }
}

impl Shape for TocItem {
    const EXPECTING: &'static str = "a boolean, a toc id or an array of them";

    fn from_bool<E: Error>(v: bool) -> Result<Self, E> {
        Ok(Self::Flag(v))
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Id(v.to_owned()))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::List)
    }
}

impl Shape for FontFeatures {
    const EXPECTING: &'static str = "an array of feature tags or { tag: boolean }";

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::List)
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        map(m).map(Self::Map)
    }
}

impl Shape for StyleNames {
    const EXPECTING: &'static str = "a style name or an array of style names";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::One(v.to_owned()))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::Many)
    }
}

impl Shape for InfoValue {
    const EXPECTING: &'static str = "a boolean, a number or a string";

    fn from_bool<E: Error>(v: bool) -> Result<Self, E> {
        Ok(Self::Bool(v))
    }

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::Number(v))
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Text(v.to_owned()))
    }
}

impl Shape for CanvasColor {
    const EXPECTING: &'static str = "a color or a gradient (an array of colors)";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        ColorSpec::parse_strict(v)
            .map(Self::Color)
            .map_err(E::custom)
    }

    /// Two strings are a pattern color (as `ColorSpec` reads them); other arrays are kept.
    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        let mut v: Vec<String> = seq(s)?;
        Ok(if v.len() == 2 {
            let color = v.pop().unwrap_or_default();
            let name = v.pop().unwrap_or_default();
            ColorSpec::parse_strict(&color).map_err(A::Error::custom)?;
            Self::Color(ColorSpec::Pattern { name, color })
        } else {
            Self::Pattern(v)
        })
    }
}

impl Shape for CornerRadius {
    const EXPECTING: &'static str = "a radius or an array of radii";

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        Ok(Self::All(v as f32))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::Corners)
    }
}

impl Shape for ListSeparator {
    const EXPECTING: &'static str = "a suffix or [prefix, suffix]";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Suffix(v.to_owned()))
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::Wrap)
    }
}

impl Shape for AttachmentRef {
    const EXPECTING: &'static str = "an attachment name or a file object";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Name(v.to_owned()))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        map(m).map(Self::File)
    }
}

impl Shape for WatermarkSpec {
    const EXPECTING: &'static str = "a watermark text or a watermark object";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Text(v.to_owned()))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        map(m).map(Self::Options)
    }
}

impl Shape for ImageSource {
    const EXPECTING: &'static str = "a URL or { url, headers }";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Url(v.to_owned()))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Object {
            url: String,
            #[serde(default)]
            headers: Option<std::collections::HashMap<String, String>>,
        }
        let Object { url, headers } = map(m)?;
        Ok(Self::Object { url, headers })
    }
}

impl Shape for PageSizeSpec {
    const EXPECTING: &'static str = "a page size name or { width, height }";

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        Ok(Self::Name(v.to_owned()))
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Custom {
            width: f32,
            height: Option<f32>,
        }
        let Custom { width, height } = map(m)?;
        Ok(Self::Custom { width, height })
    }
}

/// `"inherit"`, or anything else read as `T`.
impl<T: DeserializeOwned> Shape for Inheritable<T> {
    const EXPECTING: &'static str = "\"inherit\" or a value";

    fn from_bool<E: Error>(v: bool) -> Result<Self, E> {
        T::deserialize(BoolDeserializer::new(v)).map(Self::Value)
    }

    fn from_f64<E: Error>(v: f64) -> Result<Self, E> {
        T::deserialize(F64Deserializer::new(v)).map(Self::Value)
    }

    fn from_str<E: Error>(v: &str) -> Result<Self, E> {
        if v == "inherit" {
            return Ok(Self::Inherit(InheritKeyword::Inherit));
        }
        T::deserialize(StrDeserializer::new(v)).map(Self::Value)
    }

    fn from_seq<'de, A: SeqAccess<'de>>(s: A) -> Result<Self, A::Error> {
        seq(s).map(Self::Value)
    }

    fn from_map<'de, A: MapAccess<'de>>(m: A) -> Result<Self, A::Error> {
        map(m).map(Self::Value)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Inheritable<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        deserialize(d)
    }
}
