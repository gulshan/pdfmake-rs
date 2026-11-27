use std::cell::RefCell;

use rustybuzz::{
    Direction, Face as BuzzFace, Feature, GlyphBuffer, Language, Script, ShapePlan, UnicodeBuffer,
};
use unicode_bidi::BidiInfo;
use unicode_linebreak::{linebreaks, BreakOpportunity};

use crate::fonts::FontStyle;
use crate::standard_fonts::StandardFont;
use crate::PdfMakeError;

/// A shaped glyph with PDF-point positioning.
#[derive(Debug, Clone)]
pub struct ShapedGlyph {
    pub gid: u16,
    pub x_advance: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    /// First Unicode scalar of the glyph's cluster (for the `ToUnicode` CMap).
    pub ch: char,
    /// Full cluster text when it is longer than `ch` (ligatures such as `fi`), set on the
    /// first glyph of the cluster only.
    pub cluster_text: Option<Box<str>>,
}

impl ShapedGlyph {
    /// Text this glyph stands for in `ToUnicode` (`None` for trailing glyphs of a cluster).
    pub fn unicode(&self) -> Option<std::borrow::Cow<'_, str>> {
        match &self.cluster_text {
            Some(t) if t.is_empty() => None,
            Some(t) => Some(std::borrow::Cow::Borrowed(t)),
            None => Some(std::borrow::Cow::Owned(self.ch.to_string())),
        }
    }
}

/// Result of shaping a single text run.
#[derive(Debug, Clone)]
pub struct ShapedRun {
    pub glyphs: Vec<ShapedGlyph>,
    pub width: f32,
    pub is_rtl: bool,
}

/// Shapes `text` using `rustybuzz` and `unicode-bidi` when font bytes are available,
/// or with Helvetica's metrics when `font_bytes` is `None`.
pub fn shape_text(
    text: &str,
    font_bytes: Option<&[u8]>,
    font_size: f32,
    character_spacing: f32,
) -> Result<ShapedRun, PdfMakeError> {
    let face = match font_bytes {
        Some(bytes) => Some(ShapingFace::new(bytes)?),
        None => None,
    };
    Ok(shape_text_with_face(
        text,
        face.as_ref(),
        font_size,
        character_spacing,
    ))
}

/// Whether `text` contains right-to-left characters.
pub fn has_rtl(text: &str) -> bool {
    !text.is_ascii() && BidiInfo::new(text, None).has_rtl()
}

/// UAX #14 segments of `text`: each ends at a break opportunity (a word with its trailing
/// spaces, as pdfmake splits text into inlines).
pub fn segments(text: &str) -> impl Iterator<Item = &str> {
    segment_ranges(text).map(move |r| &text[r])
}

/// Byte ranges of the [`segments`] of `text`.
pub fn segment_ranges(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let mut start = 0;
    linebreaks(text).filter_map(move |(end, _)| {
        let range = start..end;
        start = end;
        (!range.is_empty()).then_some(range)
    })
}

/// Whether a line may break between `before` and `after` when they are adjacent
/// (pdfmake's `noNewLine` check across text nodes).
pub fn can_break_between(before: &str, after: &str) -> bool {
    let joined = format!("{before}{after}");
    let found = linebreaks(&joined).any(|(idx, _)| idx == before.len());
    found
}

/// A parsed font plus its shape plans. Parsing the face and building a plan (the OpenType
/// lookup map) are expensive, so both are reused across calls.
pub struct ShapingFace<'a> {
    face: BuzzFace<'a>,
    /// Plans by segment properties (usually one or two entries).
    plans: RefCell<Vec<CachedPlan>>,
}

/// A shape plan with the segment properties and OpenType features it was built for.
type CachedPlan = (Direction, Script, Option<Language>, Box<str>, ShapePlan);

/// Parses `fontFeatures` settings (`"smcp"` turns a feature on, `"-liga"` off); invalid
/// ones are ignored.
fn parse_features(features: &str) -> Vec<Feature> {
    features
        .split(',')
        .filter(|f| !f.is_empty())
        .filter_map(|f| f.parse::<Feature>().ok())
        .collect()
}

impl<'a> ShapingFace<'a> {
    /// Parses font bytes for shaping.
    pub fn new(bytes: &'a [u8]) -> Result<Self, PdfMakeError> {
        let face = BuzzFace::from_slice(bytes, 0)
            .ok_or_else(|| PdfMakeError::InvalidFont("failed to parse font for shaping".into()))?;
        Ok(Self {
            face,
            plans: RefCell::default(),
        })
    }

    pub fn units_per_em(&self) -> i32 {
        self.face.units_per_em()
    }

    /// Shapes a buffer whose segment properties have been guessed, with a cached plan.
    fn shape(&self, buf: UnicodeBuffer, features: &str) -> GlyphBuffer {
        let (dir, script, lang) = (buf.direction(), buf.script(), buf.language());
        let find = |plans: &Vec<CachedPlan>| {
            plans.iter().position(|(d, s, l, f, _)| {
                *d == dir && *s == script && *l == lang && &**f == features
            })
        };
        let found = find(&self.plans.borrow());
        let idx = match found {
            Some(i) => i,
            None => {
                let feats = parse_features(features);
                let plan = ShapePlan::new(&self.face, dir, Some(script), lang.as_ref(), &feats);
                let mut plans = self.plans.borrow_mut();
                plans.push((dir, script, lang, features.into(), plan));
                plans.len() - 1
            }
        };
        rustybuzz::shape_with_plan(&self.face, &self.plans.borrow()[idx].4, buf)
    }
}

/// [`shape_text`] with an already parsed face (`None`: Helvetica).
pub fn shape_text_with_face(
    text: &str,
    face: Option<&ShapingFace<'_>>,
    font_size: f32,
    character_spacing: f32,
) -> ShapedRun {
    shape_text_with_features(text, face, font_size, character_spacing, "")
}

/// [`shape_text_with_face`] with OpenType features: comma-separated `tag` (on) and `-tag`
/// (off) settings, as in `"smcp,-liga"` (ignored by the standard fonts).
pub fn shape_text_with_features(
    text: &str,
    face: Option<&ShapingFace<'_>>,
    font_size: f32,
    character_spacing: f32,
    features: &str,
) -> ShapedRun {
    if text.is_empty() {
        return ShapedRun {
            glyphs: Vec::new(),
            width: 0.0,
            is_rtl: false,
        };
    }

    // Only run the bidi algorithm when the text can contain RTL characters.
    let bidi = (!text.is_ascii()).then(|| BidiInfo::new(text, None));
    let has_rtl = bidi.as_ref().is_some_and(|b| b.has_rtl());

    let Some(face) = face else {
        let mut run = shape_text_standard(
            text,
            StandardFont::helvetica(FontStyle::Normal),
            font_size,
            character_spacing,
        );
        run.is_rtl = has_rtl;
        return run;
    };

    let upem = face.units_per_em().max(1) as f32;
    let scale = font_size / upem;

    let mut out = ShapedRun {
        glyphs: Vec::new(),
        width: 0.0,
        is_rtl: has_rtl,
    };

    if let (true, Some(bidi)) = (has_rtl, bidi.as_ref()) {
        // Reorder visual runs per paragraph using unicode-bidi
        for para in &bidi.paragraphs {
            let line = para.range.clone();
            let (levels, runs) = bidi.visual_runs(para, line);
            for run_range in runs {
                let dir = if levels[run_range.start].is_rtl() {
                    Direction::RightToLeft
                } else {
                    Direction::LeftToRight
                };
                shape_segment(
                    face,
                    &text[run_range],
                    Some(dir),
                    scale,
                    character_spacing,
                    features,
                    &mut out,
                );
            }
        }
    } else {
        shape_segment(
            face,
            text,
            None,
            scale,
            character_spacing,
            features,
            &mut out,
        );
    }

    out.width = out.width.max(0.0);
    out
}

/// Measures `text` in a standard 14 font like pdfkit: each encodable character advances by
/// its width plus the kerning with the next character, plus `character_spacing`. Glyph ids
/// are character codes; characters the font cannot encode are skipped (pdfkit measures them
/// as zero-width `.notdef`).
pub fn shape_text_standard(
    text: &str,
    font: &StandardFont,
    font_size: f32,
    character_spacing: f32,
) -> ShapedRun {
    let scale = font_size / 1000.0;
    let mut glyphs = Vec::with_capacity(text.len());
    let mut width = 0.0f32;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let Some(code) = font.encode(ch) else {
            continue;
        };
        let kern = chars
            .peek()
            .and_then(|&next| font.encode(next))
            .map_or(0, |next| font.kern(code, next));
        let x_advance = (font.width(code) as i32 + kern as i32) as f32 * scale + character_spacing;
        glyphs.push(ShapedGlyph {
            gid: code as u16,
            x_advance,
            x_offset: 0.0,
            y_offset: 0.0,
            ch,
            cluster_text: None,
        });
        width += x_advance;
    }
    ShapedRun {
        glyphs,
        width: width.max(0.0),
        is_rtl: false,
    }
}

fn shape_segment(
    face: &ShapingFace<'_>,
    text: &str,
    direction: Option<Direction>,
    scale: f32,
    character_spacing: f32,
    features: &str,
    out: &mut ShapedRun,
) {
    let mut buf = UnicodeBuffer::new();
    buf.push_str(text);
    if let Some(d) = direction {
        buf.set_direction(d);
    }
    buf.guess_segment_properties();
    let output = face.shape(buf, features);
    let infos = output.glyph_infos();
    let positions = output.glyph_positions();

    // Cluster boundaries (byte offsets) to recover each cluster's text.
    let mut starts: Vec<usize> = infos.iter().map(|i| i.cluster as usize).collect();
    starts.sort_unstable();
    starts.dedup();
    let cluster_end = |c: usize| match starts.binary_search(&c) {
        Ok(i) => starts.get(i + 1).copied().unwrap_or(text.len()),
        Err(_) => text.len(),
    };

    let mut prev_cluster = usize::MAX;
    for (info, pos) in infos.iter().zip(positions.iter()) {
        let c = (info.cluster as usize).min(text.len());
        let cluster = text.get(c..cluster_end(c)).unwrap_or("");
        let ch = cluster.chars().next().unwrap_or(' ');
        let cluster_text = if c == prev_cluster {
            Some(Box::<str>::default())
        } else if cluster.chars().nth(1).is_some() {
            Some(cluster.into())
        } else {
            None
        };
        prev_cluster = c;
        let x_adv = pos.x_advance as f32 * scale + character_spacing;
        out.glyphs.push(ShapedGlyph {
            gid: info.glyph_id as u16,
            x_advance: x_adv,
            x_offset: pos.x_offset as f32 * scale,
            y_offset: pos.y_offset as f32 * scale,
            ch,
            cluster_text,
        });
        out.width += x_adv;
    }
}
/// Slack for comparing a sum of segment widths with a width measured in one piece (such as an
/// `auto` column sized to the same text).
const WIDTH_EPSILON: f32 = 1e-3;

/// Splits `text` into wrapped lines using UAX #14 (`unicode-linebreak`) break opportunities.
///
/// Like pdfmake, the width of a line is the sum of the widths of its segments (a word with its
/// trailing spaces), and the trailing spaces of the last segment do not count towards the fit
/// (pdfmake's `trailingCut`). Each segment is measured once, so wrapping is linear in the text
/// length; `measure_width` is called with segments and runs of trailing whitespace.
pub fn wrap_text_uax14<F>(
    text: &str,
    max_width: f32,
    mut measure_width: F,
) -> Result<Vec<String>, PdfMakeError>
where
    F: FnMut(&str) -> Result<f32, PdfMakeError>,
{
    if text.is_empty() {
        return Ok(vec![String::new()]);
    }

    let mut lines = Vec::new();
    let mut line_start = 0usize;
    let mut last_fit_end = 0usize;
    // Width of text[line_start..last_fit_end] (sum of full segment widths).
    let mut acc = 0.0f32;
    let mut seg_start = 0usize;

    for (break_idx, opp) in linebreaks(text) {
        let seg = &text[seg_start.max(line_start)..break_idx];
        seg_start = break_idx;
        // Full width (with trailing spaces) and fitting width (without).
        let core = seg.trim_end_matches(['\r', '\n']);
        let trimmed = core.trim_end_matches([' ', '\t']);
        let full_w = if core.is_empty() {
            0.0
        } else {
            measure_width(core)?
        };
        let trailing = &core[trimmed.len()..];
        let fit_w = if trimmed.is_empty() {
            0.0
        } else if trailing.is_empty() {
            full_w
        } else {
            full_w - measure_width(trailing)?
        };
        let candidate_trimmed =
            text[line_start..break_idx].trim_end_matches(['\r', '\n', ' ', '\t']);

        if opp == BreakOpportunity::Mandatory {
            let w = acc + fit_w;
            if w > max_width + WIDTH_EPSILON && last_fit_end > line_start {
                let first = text[line_start..last_fit_end].trim_end_matches([' ', '\t']);
                lines.push(first.to_string());
                let rest = text[last_fit_end..break_idx]
                    .trim_start_matches([' ', '\t'])
                    .trim_end_matches(['\r', '\n', ' ', '\t']);
                lines.push(rest.to_string());
            } else {
                lines.push(candidate_trimmed.to_string());
            }
            line_start = break_idx;
            last_fit_end = break_idx;
            acc = 0.0;
            continue;
        }

        let w = acc + fit_w;
        if w > max_width + WIDTH_EPSILON {
            if last_fit_end > line_start {
                let committed = text[line_start..last_fit_end].trim_end_matches([' ', '\t']);
                lines.push(committed.to_string());
                // Skip leading spaces at the start of the wrapped line
                let mut next_start = last_fit_end;
                while let Some(ch) = text[next_start..].chars().next() {
                    if ch == ' ' || ch == '\t' {
                        next_start += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                line_start = next_start.min(break_idx);
                last_fit_end = break_idx;
                acc = if line_start == break_idx - seg.len() {
                    full_w
                } else {
                    let rest = text[line_start..break_idx].trim_end_matches(['\r', '\n']);
                    if rest.is_empty() {
                        0.0
                    } else {
                        measure_width(rest)?
                    }
                };
            } else {
                // Single segment wider than max_width: emit it as-is to avoid infinite loop
                lines.push(candidate_trimmed.to_string());
                line_start = break_idx;
                last_fit_end = break_idx;
                acc = 0.0;
            }
        } else {
            last_fit_end = break_idx;
            acc += full_w;
        }
    }

    if line_start < text.len() {
        let tail = text[line_start..].trim_end_matches(['\r', '\n', ' ', '\t']);
        lines.push(tail.to_string());
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    Ok(lines)
}
