use rustybuzz::{Direction, Face as BuzzFace, UnicodeBuffer};
use unicode_bidi::BidiInfo;
use unicode_linebreak::{linebreaks, BreakOpportunity};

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
/// or falls back to approximate metrics for Standard 14 Helvetica.
pub fn shape_text(
    text: &str,
    font_bytes: Option<&[u8]>,
    font_size: f32,
    character_spacing: f32,
) -> Result<ShapedRun, PdfMakeError> {
    if text.is_empty() {
        return Ok(ShapedRun {
            glyphs: Vec::new(),
            width: 0.0,
            is_rtl: false,
        });
    }

    let bidi = BidiInfo::new(text, None);
    let has_rtl = bidi.has_rtl();

    let Some(bytes) = font_bytes else {
        let char_count = text.chars().count();
        let width = char_count as f32 * font_size * 0.52
            + (char_count.saturating_sub(1) as f32) * character_spacing;
        return Ok(ShapedRun {
            glyphs: Vec::new(),
            width,
            is_rtl: has_rtl,
        });
    };

    let face = BuzzFace::from_slice(bytes, 0)
        .ok_or_else(|| PdfMakeError::InvalidFont("failed to parse font for shaping".into()))?;
    let upem = face.units_per_em().max(1) as f32;
    let scale = font_size / upem;

    let mut glyphs = Vec::new();
    let mut total_width = 0.0f32;

    if !has_rtl {
        shape_segment(
            &face,
            text,
            None,
            scale,
            character_spacing,
            &mut glyphs,
            &mut total_width,
        );
    } else {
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
                    &face,
                    &text[run_range],
                    Some(dir),
                    scale,
                    character_spacing,
                    &mut glyphs,
                    &mut total_width,
                );
            }
        }
    }

    Ok(ShapedRun {
        glyphs,
        width: total_width.max(0.0),
        is_rtl: has_rtl,
    })
}

fn shape_segment(
    face: &BuzzFace<'_>,
    text: &str,
    direction: Option<Direction>,
    scale: f32,
    character_spacing: f32,
    out_glyphs: &mut Vec<ShapedGlyph>,
    total_width: &mut f32,
) {
    let mut buf = UnicodeBuffer::new();
    buf.push_str(text);
    if let Some(d) = direction {
        buf.set_direction(d);
    }
    let output = rustybuzz::shape(face, &[], buf);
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
        out_glyphs.push(ShapedGlyph {
            gid: info.glyph_id as u16,
            x_advance: x_adv,
            x_offset: pos.x_offset as f32 * scale,
            y_offset: pos.y_offset as f32 * scale,
            ch,
            cluster_text,
        });
        *total_width += x_adv;
    }
}
/// Splits `text` into wrapped lines using UAX #14 (`unicode-linebreak`) break opportunities.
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

    for (break_idx, opp) in linebreaks(text) {
        let candidate_raw = &text[line_start..break_idx];
        let candidate_trimmed = candidate_raw.trim_end_matches(['\r', '\n', ' ', '\t']);

        if opp == BreakOpportunity::Mandatory {
            let w = measure_width(candidate_trimmed)?;
            if w > max_width && last_fit_end > line_start {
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
            continue;
        }

        let w = measure_width(candidate_trimmed)?;
        if w > max_width {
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
            } else {
                // Single segment wider than max_width: emit it as-is to avoid infinite loop
                lines.push(candidate_trimmed.to_string());
                line_start = break_idx;
                last_fit_end = break_idx;
            }
        } else {
            last_fit_end = break_idx;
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
