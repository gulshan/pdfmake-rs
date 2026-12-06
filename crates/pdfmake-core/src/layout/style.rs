//! Resolved (inherited) text and box style of a node.

use std::collections::HashMap;
use std::rc::Rc;

use crate::fonts::{FontRegistry, FontStyle};
use crate::model::{
    Alignment, Color, ColorSpec, ContentObject, Decoration, DecorationStyle, DocumentDefinition,
    LinkTargets, PageMargins, Style, StyleRef, WordBreak,
};

use super::canvas::Fill;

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

pub(super) const ZERO_MARGINS: PageMargins = PageMargins {
    left: 0.0,
    top: 0.0,
    right: 0.0,
    bottom: 0.0,
};

impl ResolvedStyle {
    pub fn font_style(&self) -> FontStyle {
        FontStyle::from_flags(self.bold, self.italics)
    }

    pub(super) fn apply_style(&mut self, style: &Style) {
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
    pub(super) fn for_run(&self) -> std::borrow::Cow<'_, Self> {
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
    pub(super) fn baseline_shift(&self) -> f32 {
        let mut shift = 0.0;
        if self.sup {
            shift -= self.font_size * 0.75;
        }
        if self.sub {
            shift += self.font_size * 0.35;
        }
        shift
    }

    pub(super) fn apply_style_ref(
        &mut self,
        style: &StyleRef,
        named: Option<&HashMap<String, Style>>,
    ) {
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
    pub(super) fn apply_named_style<'s>(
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

    pub(super) fn apply_object(
        &mut self,
        obj: &ContentObject,
        named_styles: Option<&HashMap<String, Style>>,
    ) {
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

pub(super) fn base_style(doc: &DocumentDefinition, fonts: &FontRegistry) -> ResolvedStyle {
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
