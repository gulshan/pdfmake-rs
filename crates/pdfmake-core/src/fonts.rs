use std::collections::HashMap;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};
use ttf_parser::Face;

use crate::standard_fonts::StandardFont;
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// A font family mapping style variants to VFS file names (or paths).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct FontFamily {
    #[cfg_attr(feature = "serde", serde(default))]
    pub normal: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub bold: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub italics: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub bolditalics: Option<String>,
}

impl FontFamily {
    /// Creates a `FontFamily` with only a `normal` variant.
    pub fn from_normal(normal: impl Into<String>) -> Self {
        Self {
            normal: Some(normal.into()),
            ..Default::default()
        }
    }

    /// Resolves the VFS file name for the requested style, falling back to `normal`.
    pub fn resolve(&self, style: FontStyle) -> Option<&str> {
        match style {
            FontStyle::Normal => self.normal.as_deref(),
            FontStyle::Bold => self.bold.as_deref().or(self.normal.as_deref()),
            FontStyle::Italics => self.italics.as_deref().or(self.normal.as_deref()),
            FontStyle::BoldItalics => self
                .bolditalics
                .as_deref()
                .or(self.bold.as_deref())
                .or(self.italics.as_deref())
                .or(self.normal.as_deref()),
        }
    }
}

/// Font weight/slant style selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStyle {
    #[default]
    Normal,
    Bold,
    Italics,
    BoldItalics,
}

impl FontStyle {
    /// Constructs a `FontStyle` from `bold` and `italics` flags.
    pub fn from_flags(bold: bool, italics: bool) -> Self {
        match (bold, italics) {
            (false, false) => Self::Normal,
            (true, false) => Self::Bold,
            (false, true) => Self::Italics,
            (true, true) => Self::BoldItalics,
        }
    }
}

/// Parsed OpenType/TrueType font metrics used for layout and PDF font descriptors.
#[derive(Debug, Clone)]
pub struct FontMetrics {
    pub units_per_em: u16,
    pub ascender: i16,
    pub descender: i16,
    pub line_gap: i16,
    pub cap_height: i16,
    pub bbox: [i16; 4],
    pub italic_angle: f32,
    pub postscript_name: String,
}

impl FontMetrics {
    /// Parses metrics from raw TTF/OTF bytes using `ttf-parser`.
    pub fn parse(bytes: &[u8]) -> Result<Self, PdfMakeError> {
        let face = Face::parse(bytes, 0)
            .map_err(|e| PdfMakeError::InvalidFont(format!("failed to parse font: {e}")))?;

        let bbox = face.global_bounding_box();
        let cap_height = face.capital_height().unwrap_or(face.ascender());
        let postscript_name = face
            .names()
            .into_iter()
            .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
            .and_then(|n| n.to_string())
            .unwrap_or_else(|| "CustomFont".to_string());

        // Vertical metrics as fontkit (pdfmake's font engine) reads them: the OS/2 typographic
        // values when USE_TYPO_METRICS is set, else hhea, as absolute values, with no fallbacks.
        let (ascender, descender, line_gap) = match face.tables().os2 {
            Some(os2) if os2.use_typographic_metrics() => (
                os2.typographic_ascender(),
                os2.typographic_descender(),
                os2.typographic_line_gap(),
            ),
            _ => {
                let hhea = face.tables().hhea;
                (hhea.ascender, hhea.descender, hhea.line_gap)
            }
        };

        Ok(Self {
            units_per_em: face.units_per_em(),
            ascender: ascender.saturating_abs(),
            descender: -descender.saturating_abs(),
            line_gap,
            cap_height,
            bbox: [bbox.x_min, bbox.y_min, bbox.x_max, bbox.y_max],
            italic_angle: face.italic_angle(),
            postscript_name,
        })
    }

    /// Returns the line height in PDF points for a given `font_size` and `line_height` multiplier:
    /// ascender minus descender, without the line gap (pdfkit's `lineHeight`, used by pdfmake).
    pub fn line_height_pt(&self, font_size: f32, line_height: f32) -> f32 {
        let upem = self.units_per_em.max(1) as f32;
        let natural = (self.ascender as f32 - self.descender as f32) / upem * font_size;
        natural * line_height
    }

    /// Returns the ascender in PDF points for a given `font_size`.
    pub fn ascender_pt(&self, font_size: f32) -> f32 {
        let upem = self.units_per_em.max(1) as f32;
        self.ascender as f32 / upem * font_size
    }
}

/// Measures the horizontal advance width of `text` in PDF points for raw font bytes.
pub fn measure_text_width(bytes: &[u8], text: &str, font_size: f32) -> Result<f32, PdfMakeError> {
    let face = Face::parse(bytes, 0)
        .map_err(|e| PdfMakeError::InvalidFont(format!("failed to parse font: {e}")))?;
    let upem = face.units_per_em().max(1) as f32;
    let scale = font_size / upem;

    let mut total_units: i32 = 0;
    for ch in text.chars() {
        if let Some(gid) = face.glyph_index(ch) {
            let adv = face.glyph_hor_advance(gid).unwrap_or(0) as i32;
            total_units += adv;
        }
    }
    Ok(total_units as f32 * scale)
}

/// A resolved font: file bytes from the VFS, or one of the standard 14 fonts.
#[derive(Debug, Clone, Copy)]
pub enum FontSource<'r, 'v> {
    File { name: &'r str, bytes: &'v [u8] },
    Standard(&'static StandardFont),
}

/// Registry mapping font family names to their `FontFamily` definitions.
#[derive(Debug, Clone, Default)]
pub struct FontRegistry {
    families: HashMap<String, FontFamily>,
    /// Family names in registration order (for [`Self::default_family_name`]).
    order: Vec<String>,
}

impl FontRegistry {
    /// Creates an empty font registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces font families in the registry. New families are appended to the
    /// registration order (pass an ordered collection to control it).
    pub fn add_fonts(&mut self, fonts: impl IntoIterator<Item = (String, FontFamily)>) {
        for (name, family) in fonts {
            if self.families.insert(name.clone(), family).is_none() {
                self.order.push(name);
            }
        }
    }

    /// Replaces all registered font families.
    pub fn set_fonts(&mut self, fonts: impl IntoIterator<Item = (String, FontFamily)>) {
        self.clear();
        self.add_fonts(fonts);
    }

    /// Removes all registered font families.
    pub fn clear(&mut self) {
        self.families.clear();
        self.order.clear();
    }

    /// Returns a font family by name.
    pub fn get(&self, name: &str) -> Option<&FontFamily> {
        self.families.get(name)
    }

    /// The font for text without a `font` style: `Roboto` (pdfmake's default) when registered,
    /// else the first registered family.
    pub fn default_family_name(&self) -> Option<&str> {
        if self.families.contains_key("Roboto") {
            Some("Roboto")
        } else {
            self.order.first().map(String::as_str)
        }
    }

    /// Resolves `(family_name, style)` to `(vfs_file_name, font_bytes)`.
    pub fn resolve_font<'a, 'b>(
        &'a self,
        family_name: &str,
        style: FontStyle,
        vfs: &'b VirtualFileSystem,
    ) -> Result<(&'a str, &'b [u8]), PdfMakeError> {
        let family = self
            .families
            .get(family_name)
            .ok_or_else(|| PdfMakeError::FontNotFound(family_name.to_string()))?;
        let vfs_name = family
            .resolve(style)
            .ok_or_else(|| PdfMakeError::FontNotFound(format!("{family_name} ({style:?})")))?;
        let bytes = vfs
            .get(vfs_name)
            .ok_or_else(|| PdfMakeError::VfsFileNotFound(vfs_name.to_string()))?;
        Ok((vfs_name, bytes))
    }

    /// Resolves `(family_name, style)` like pdfmake: the family's file for `style` from the
    /// VFS, else a standard 14 font of that name (`{ normal: "Helvetica" }`). With no fonts
    /// registered at all, every family resolves to Helvetica.
    pub fn resolve<'r, 'v>(
        &'r self,
        family_name: &str,
        style: FontStyle,
        vfs: &'v VirtualFileSystem,
    ) -> Result<FontSource<'r, 'v>, PdfMakeError> {
        if self.families.is_empty() {
            return Ok(FontSource::Standard(StandardFont::helvetica(style)));
        }
        let family = self
            .families
            .get(family_name)
            .ok_or_else(|| PdfMakeError::FontNotFound(family_name.to_string()))?;
        let name = family
            .resolve(style)
            .ok_or_else(|| PdfMakeError::FontNotFound(format!("{family_name} ({style:?})")))?;
        if let Some(bytes) = vfs.get(name) {
            return Ok(FontSource::File { name, bytes });
        }
        StandardFont::by_name(name)
            .map(FontSource::Standard)
            .ok_or_else(|| PdfMakeError::VfsFileNotFound(name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_family_is_roboto_or_the_first_registered() {
        let mut registry = FontRegistry::new();
        assert_eq!(registry.default_family_name(), None);
        registry.add_fonts([
            ("Zeta".to_string(), FontFamily::from_normal("z.ttf")),
            ("Alpha".to_string(), FontFamily::from_normal("a.ttf")),
        ]);
        registry.add_fonts([("Zeta".to_string(), FontFamily::from_normal("z2.ttf"))]);
        assert_eq!(registry.default_family_name(), Some("Zeta"));
        registry.add_fonts([("Roboto".to_string(), FontFamily::from_normal("r.ttf"))]);
        assert_eq!(registry.default_family_name(), Some("Roboto"));
        registry.set_fonts([("Alpha".to_string(), FontFamily::from_normal("a.ttf"))]);
        assert_eq!(registry.default_family_name(), Some("Alpha"));
        registry.clear();
        assert_eq!(registry.default_family_name(), None);
    }
}
