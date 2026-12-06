//! Font resolution and the cache of shaped runs.

use std::collections::HashMap;
use std::rc::Rc;

use crate::fonts::{FontMetrics, FontSource, FontStyle};
use crate::layout::shaping::shape_text_with_features;
use crate::standard_fonts::StandardFont;
use crate::PdfMakeError;

use super::engine::LayoutEngine;
use super::shaping;
use super::style::ResolvedStyle;

/// Longest string (bytes) whose shaped run is cached; longer text is shaped word by word.
pub(super) const MAX_CACHED_RUN_LEN: usize = 64;

/// A font prepared once per layout engine.
pub(super) struct CachedFont<'a> {
    /// Address of the font bytes or standard font data (cache key).
    pub(super) id: usize,
    pub(super) face: FontFace<'a>,
    pub(super) metrics: FontMetrics,
}

// Always behind `Rc<CachedFont>`, so the size difference costs nothing.
#[allow(clippy::large_enum_variant)]
pub(super) enum FontFace<'a> {
    TrueType(shaping::ShapingFace<'a>),
    Standard(&'static StandardFont),
}

#[derive(Default)]
pub(super) struct FontCache<'a> {
    pub(super) faces: HashMap<usize, Rc<CachedFont<'a>>>,
    /// Resolved fonts by `(family, style)`.
    pub(super) by_style: Vec<FontForStyle<'a>>,
    pub(super) runs: FxMap<RunKey, FxMap<Box<str>, Rc<shaping::ShapedRun>>>,
}

/// `(family, style, font)` entry of [`FontCache::by_style`].
pub(super) type FontForStyle<'a> = (String, FontStyle, Rc<CachedFont<'a>>);

/// `(font id, font size bits, character spacing bits)`: shaped runs are cached per key.
pub(super) type RunKey = (usize, u32, u32, Rc<str>);

/// A `HashMap` with [`FxHasher`] for the hot layout caches (short keys looked up per word).
pub(super) type FxMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<FxHasher>>;

/// The Fx hash (as used by rustc): much cheaper than the default SipHash for short keys;
/// the caches only hold document text, so hash flooding is not a concern.
#[derive(Default, Clone, Copy)]
pub(super) struct FxHasher(u64);

impl FxHasher {
    #[inline]
    pub(super) fn add(&mut self, word: u64) {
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

impl<'a> LayoutEngine<'a> {
    /// The font for `style` (see [`FontRegistry::resolve`]). Faces are parsed once per engine.
    pub(super) fn font_for(
        &self,
        style: &ResolvedStyle,
    ) -> Result<Rc<CachedFont<'a>>, PdfMakeError> {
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

    pub(super) fn resolve_font_uncached(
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
    pub(super) fn shaped_run(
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
    pub(super) fn segment_runs(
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

    pub(super) fn shape_for_style(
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
    pub(super) fn measure_run(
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
}
