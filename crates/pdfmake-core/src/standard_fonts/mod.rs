//! The 14 standard PDF fonts (Courier, Helvetica and Times in four styles, Symbol and
//! ZapfDingbats). PDF viewers provide them, so they are never embedded; text is measured with
//! built-in metrics and encoded in WinAnsiEncoding (Symbol and ZapfDingbats: their built-in
//! encodings), exactly like pdfkit, which pdfmake uses.
//!
//! A font dictionary entry naming one of these fonts (`{ normal: "Helvetica" }`) selects it
//! when the virtual file system has no file of that name.

#[rustfmt::skip]
mod data;

use crate::fonts::{FontMetrics, FontStyle};

/// Metrics of one standard font, in 1/1000 em.
#[derive(Debug)]
pub struct StandardFont {
    /// PostScript name, used as the font dictionary file name and the PDF `BaseFont`.
    pub name: &'static str,
    pub bbox: [i16; 4],
    pub ascender: i16,
    pub descender: i16,
    pub cap_height: i16,
    pub x_height: i16,
    /// Symbol and ZapfDingbats use their built-in encoding instead of WinAnsiEncoding.
    pub builtin_encoding: bool,
    /// Advance widths of character codes 32..=255 (0: no glyph).
    widths: [u16; 224],
    /// Kerning pairs `(left code, right code, amount)`, sorted.
    kern: &'static [(u8, u8, i16)],
}

impl StandardFont {
    /// All 14 fonts.
    pub fn all() -> &'static [StandardFont] {
        &data::FONTS
    }

    /// The font with this PostScript name (`"Helvetica-Bold"`, `"Times-Roman"`, ...).
    pub fn by_name(name: &str) -> Option<&'static StandardFont> {
        data::FONTS.iter().find(|f| f.name == name)
    }

    /// Helvetica in `style`: the font used when no fonts are registered.
    pub fn helvetica(style: FontStyle) -> &'static StandardFont {
        let index = match style {
            FontStyle::Normal => 4,
            FontStyle::Bold => 5,
            FontStyle::Italics => 6,
            FontStyle::BoldItalics => 7,
        };
        &data::FONTS[index]
    }

    /// The character code of `ch` (`None`: not encodable, drawn and measured as nothing).
    pub fn encode(&self, ch: char) -> Option<u8> {
        let code = match data::WIN_ANSI_EXTRA.binary_search_by_key(&ch, |&(c, _)| c) {
            Ok(i) => data::WIN_ANSI_EXTRA[i].1 as u32,
            Err(_) => ch as u32,
        };
        (32..=255).contains(&code).then_some(code as u8)
    }

    /// Advance width of a character code, in 1/1000 em.
    pub fn width(&self, code: u8) -> u16 {
        code.checked_sub(32).map_or(0, |i| self.widths[i as usize])
    }

    /// Kerning between two character codes, in 1/1000 em.
    pub fn kern(&self, left: u8, right: u8) -> i16 {
        self.kern
            .binary_search_by_key(&(left, right), |&(l, r, _)| (l, r))
            .map_or(0, |i| self.kern[i].2)
    }

    /// Metrics in the form used for embedded fonts. Like pdfkit, the line height is
    /// ascender minus descender (no line gap).
    pub fn metrics(&self) -> FontMetrics {
        FontMetrics {
            units_per_em: 1000,
            ascender: self.ascender,
            descender: self.descender,
            line_gap: 0,
            cap_height: self.cap_height,
            bbox: self.bbox,
            italic_angle: 0.0,
            postscript_name: self.name.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_kerning_and_encoding_match_pdfkit() {
        let helvetica = StandardFont::by_name("Helvetica").unwrap();
        assert_eq!(helvetica.width(b'A'), 667);
        assert_eq!(helvetica.width(b' '), 278);
        assert_eq!(helvetica.kern(b'A', b'V'), -70);
        assert_eq!(helvetica.kern(b'V', b'A'), -80);
        assert_eq!(helvetica.kern(b'a', b'b'), 0);
        assert_eq!(helvetica.encode('\u{20ac}'), Some(128));
        assert_eq!(helvetica.encode('é'), Some(0xe9));
        assert_eq!(helvetica.encode('中'), None);
        assert_eq!(helvetica.encode('\n'), None);

        let times = StandardFont::by_name("Times-Italic").unwrap();
        assert_eq!(times.kern(b'A', b'V'), -105);
        assert_eq!((times.ascender, times.descender), (683, -217));

        assert!(StandardFont::by_name("Symbol").unwrap().builtin_encoding);
        assert_eq!(StandardFont::all().len(), 14);
        assert_eq!(
            StandardFont::helvetica(FontStyle::BoldItalics).name,
            "Helvetica-BoldOblique"
        );
    }
}
