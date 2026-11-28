//! Tiling patterns from the document's `patterns`, like pdfkit's `PDFTilingPattern`:
//! uncolored patterns painted in the color of each `[name, color]` fill, through the
//! `[/Pattern /DeviceRGB]` color space.

use std::collections::HashMap;

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::{ColorSpaceOperand, PaintType, TilingType};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};

use crate::model::PatternDefinition;
use crate::Color;

/// Name of the `[/Pattern /DeviceRGB]` color space in page resources.
pub(super) const PATTERN_SPACE: &str = "CsPDeviceRGB";

pub(super) struct TilingPatterns<'a> {
    defs: Option<&'a HashMap<String, PatternDefinition>>,
    compress: bool,
    /// Pattern name -> (resource name, object).
    written: HashMap<&'a str, (String, Ref)>,
    /// Patterns used on the current page.
    pub page: Vec<(String, Ref)>,
}

impl<'a> TilingPatterns<'a> {
    pub fn new(defs: Option<&'a HashMap<String, PatternDefinition>>, compress: bool) -> Self {
        Self {
            defs,
            compress,
            written: HashMap::new(),
            page: Vec::new(),
        }
    }

    /// Sets the fill to `color`, through the pattern `name` when the document defines it
    /// (an unknown pattern fills with the color). The pattern object is written on first use.
    pub fn set_fill(
        &mut self,
        content: &mut Content,
        color: Color,
        pattern: Option<&str>,
        pdf: &mut Pdf,
        alloc: &mut impl FnMut() -> Ref,
        page_h: f32,
    ) {
        let Some((key, def)) = pattern.and_then(|p| self.defs?.get_key_value(p)) else {
            content.set_fill_rgb(color.r, color.g, color.b);
            return;
        };
        let count = self.written.len();
        let compress = self.compress;
        let (name, r) = self
            .written
            .entry(key.as_str())
            .or_insert_with(|| {
                let r = alloc();
                write_pattern(pdf, r, def, page_h, compress);
                (format!("Tp{}", count + 1), r)
            })
            .clone();
        content.set_fill_color_space(ColorSpaceOperand::Named(Name(PATTERN_SPACE.as_bytes())));
        content.set_fill_pattern([color.r, color.g, color.b], Name(name.as_bytes()));
        if !self.page.iter().any(|(n, _)| *n == name) {
            self.page.push((name, r));
        }
    }
}

/// pdfkit `createPattern`: the pattern space is pdfkit's page space (y down from the top of
/// the page where the pattern is first used).
fn write_pattern(pdf: &mut Pdf, r: Ref, def: &PatternDefinition, page_h: f32, compress: bool) {
    let data = if compress {
        compress_to_vec_zlib(def.pattern.as_bytes(), 6)
    } else {
        def.pattern.as_bytes().to_vec()
    };
    let mut pattern = pdf.tiling_pattern(r, &data);
    if compress {
        pattern.filter(Filter::FlateDecode);
    }
    let [x1, y1, x2, y2] = def.bounding_box;
    pattern
        .paint_type(PaintType::Uncolored)
        .tiling_type(TilingType::NoDistortion)
        .bbox(Rect::new(x1, y1, x2, y2))
        .x_step(def.x_step)
        .y_step(def.y_step)
        .matrix([1.0, 0.0, 0.0, -1.0, 0.0, page_h]);
    pattern.resources().finish();
    pattern.finish();
}
