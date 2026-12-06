//! `image`, `svg` and `qr` nodes.

use std::rc::Rc;
use std::sync::Arc;

use crate::images::{decode_image, parse_svg, resolve_image_bytes, ImageData};
use crate::model::{
    Alignment, Color, ColorSpec, ContentObject, Dimension, Fit, ImageContent, ImageNode,
    ImageSource, LinkTargets, QrNode,
};
use crate::PdfMakeError;

use super::canvas::{Paint, PathOp, PositionedVector};
use super::engine::LayoutEngine;
use super::page::{LinkArea, PageItem, PositionedAttachment, PositionedImage};
use super::style::ResolvedStyle;

impl<'a> LayoutEngine<'a> {
    /// Loads (or fetches from the shared cache) the image or SVG of an image node.
    pub(super) fn load_image(
        &self,
        image: &ImageNode,
    ) -> Result<(usize, Arc<ImageData>), PdfMakeError> {
        let mut store = self.images.borrow_mut();
        match image.content {
            ImageContent::Raster(ref src) => {
                // Key by the resolved source so aliases of the same image share one XObject.
                let key = self
                    .doc_images
                    .and_then(|m| m.get(src))
                    .map_or(src.as_str(), ImageSource::url);
                store.get_or_load(key, || {
                    let bytes = resolve_image_bytes(src, self.doc_images, self.vfs)?;
                    decode_image(&bytes)
                })
            }
            ImageContent::Svg(ref markup) => {
                store.get_or_load(&format!("svg:{markup}"), || parse_svg(markup))
            }
        }
    }

    pub(super) fn layout_image(
        &mut self,
        obj: &ContentObject,
        node: &ImageNode,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let (image, data) = self.load_image(node)?;
        let (w, h, draw, clip) = image_box(obj, node, &data);
        self.ensure_space(h)?;
        let x = match style.alignment {
            Alignment::Left | Alignment::Justify => self.area_left,
            Alignment::Center => self.area_left + ((self.area_width - w) * 0.5).max(0.0),
            Alignment::Right => self.area_left + (self.area_width - w).max(0.0),
        };
        let y = self.cursor_y;
        self.push_item(PageItem::Image(PositionedImage {
            x: x + draw[0],
            y: y + draw[1],
            width: draw[2],
            height: draw[3],
            image,
            opacity: obj.props.inline.opacity.unwrap_or(1.0).clamp(0.0, 1.0),
            clip: clip.then_some([x, y, w, h]),
        }));
        // pdfmake: images and SVGs link only with their own `link*` properties.
        if let Some(targets) = LinkTargets::merge(
            None,
            obj.props.inline.link.as_ref(),
            obj.props.inline.link_to_page,
            obj.props.inline.link_to_destination.as_ref(),
        ) {
            let rect = if clip {
                [x, y, w, h]
            } else {
                [x + draw[0], y + draw[1], draw[2], draw[3]]
            };
            self.push_link(rect, targets);
        }
        // pdfmake renders `linkToFile` for images only.
        if let (Some(file), ImageContent::Raster(_)) = (&node.link_to_file, &node.content) {
            let rect = [x + draw[0], y + draw[1], draw[2], draw[3]];
            self.push_item(PageItem::Attachment(PositionedAttachment {
                rect,
                file: file.clone(),
                icon: None,
                appearance_bbox: Some(rect),
            }));
        }
        self.cursor_y += h;
        Ok(())
    }

    pub(super) fn push_link(&mut self, rect: [f32; 4], targets: Rc<LinkTargets>) {
        if !targets.is_empty() {
            self.push_item(PageItem::Link(LinkArea { rect, targets }));
        }
    }

    /// pdfmake `ElementWriter.addCanvas`: the canvas moves to the next page when it does not
    /// fit, is an error when it is taller than a whole page, and is aligned by its measured
    /// width (without margins, as pdfmake after 0.3.15).
    /// pdfmake `addQr`: the code's background square and one square per dark module, placed
    /// like a canvas.
    pub(super) fn layout_qr(
        &mut self,
        obj: &ContentObject,
        qr: &QrNode,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let code = qr_code(obj, qr)?;
        self.ensure_space(code.size)?;
        let offset = match style.alignment {
            Alignment::Right => self.area_width - code.size,
            Alignment::Center => (self.area_width - code.size) / 2.0,
            Alignment::Left | Alignment::Justify => 0.0,
        };
        let (x, y) = (self.area_left + offset, self.cursor_y);
        let square = |sx: f32, sy: f32, w: f32, color: Color| PositionedVector {
            path: vec![PathOp::Rect(x + sx, y + sy, w, w)],
            fill: Some(Paint::Solid(color)),
            stroke: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            line_width: 1.0,
            dash: None,
            line_join: 0,
            line_cap: 0,
        };
        self.push_item(PageItem::Vector(square(
            0.0,
            0.0,
            code.size,
            code.background,
        )));
        let (m, pad) = (code.module, code.module * code.padding);
        for (i, row) in code.matrix.iter().enumerate() {
            for (j, &dark) in row.iter().enumerate() {
                if dark {
                    let v = square(m * j as f32 + pad, m * i as f32 + pad, m, code.foreground);
                    self.push_item(PageItem::Vector(v));
                }
            }
        }
        self.cursor_y += code.size;
        Ok(())
    }
}

/// An encoded QR code with pdfmake's sizing (`qrEnc.buildCanvas`).
pub(super) struct QrCode {
    pub(super) matrix: Vec<Vec<bool>>,
    /// Module size: `floor(fit / modules)`, or 5.
    pub(super) module: f32,
    /// Quiet zone in modules.
    pub(super) padding: f32,
    pub(super) size: f32,
    pub(super) background: Color,
    pub(super) foreground: Color,
}

pub(super) fn qr_code(obj: &ContentObject, qr: &QrNode) -> Result<QrCode, PdfMakeError> {
    let options = crate::qr::QrOptions {
        version: qr.version,
        ecc_level: qr.ecc_level.as_deref(),
        mode: qr.mode.as_deref(),
        mask: qr.mask,
    };
    let matrix = crate::qr::encode_matrix(&qr.data, &options)
        .map_err(|e| PdfMakeError::InvalidDocument(format!("QR code: {e}")))?;
    let n = matrix.len() as f32;
    let module = match qr.fit {
        Some(Fit::Size(fit)) if fit != 0.0 => (fit / n).floor(),
        _ => 5.0,
    };
    let padding = qr.padding.unwrap_or(0.0);
    let white = Color::rgb(255, 255, 255);
    Ok(QrCode {
        size: n * module + module * padding * 2.0,
        module,
        padding,
        matrix,
        background: obj
            .props
            .inline
            .background
            .as_ref()
            .and_then(ColorSpec::color)
            .unwrap_or(white),
        foreground: qr
            .foreground
            .as_ref()
            .and_then(ColorSpec::color)
            .unwrap_or(Color::BLACK),
    })
}

pub(super) fn fixed_dimension(d: &Option<Dimension>) -> Option<f32> {
    match d {
        Some(Dimension::Fixed(v)) => Some(*v),
        _ => None,
    }
}

/// pdfmake image sizing. Returns `(box_w, box_h, [dx, dy, draw_w, draw_h], clip)`.
pub(super) fn image_box(
    obj: &ContentObject,
    image: &ImageNode,
    data: &ImageData,
) -> (f32, f32, [f32; 4], bool) {
    let (iw, ih) = (data.width.max(f32::EPSILON), data.height.max(f32::EPSILON));
    if let Some(Fit::Box([fw, fh])) = image.fit {
        let factor = if iw / ih > fw / fh.max(f32::EPSILON) {
            fw / iw
        } else {
            fh / ih
        };
        let (w, h) = (iw * factor, ih * factor);
        return (w, h, [0.0, 0.0, w, h], false);
    }
    if let Some(ref cover) = image.cover {
        let bw = cover
            .width
            .or(fixed_dimension(&obj.props.width))
            .unwrap_or(iw);
        let bh = cover
            .height
            .or(fixed_dimension(&obj.props.height))
            .unwrap_or(ih);
        let factor = (bw / iw).max(bh / ih);
        let (dw, dh) = (iw * factor, ih * factor);
        let dx = match cover.align.as_deref() {
            Some("left") => 0.0,
            Some("right") => bw - dw,
            _ => (bw - dw) / 2.0,
        };
        let dy = match cover.valign.as_deref() {
            Some("top") => 0.0,
            Some("bottom") => bh - dh,
            _ => (bh - dh) / 2.0,
        };
        return (bw, bh, [dx, dy, dw, dh], true);
    }
    // pdfmake measureImageWithDimensions
    let ratio = iw / ih;
    let (nw, nh) = (
        fixed_dimension(&obj.props.width),
        fixed_dimension(&obj.props.height),
    );
    let mut w = nw.unwrap_or_else(|| nh.map_or(iw, |h| h * ratio));
    let mut h = nh.unwrap_or_else(|| nw.map_or(ih, |w| w / ratio));
    if let Some(max) = image.max_width.filter(|&m| m < w) {
        w = max;
        h = w / ratio;
    }
    if let Some(max) = image.max_height.filter(|&m| m < h) {
        h = max;
        w = h * ratio;
    }
    if let Some(min) = image.min_width.filter(|&m| m > w) {
        w = min;
        h = w / ratio;
    }
    if let Some(min) = image.min_height.filter(|&m| m > h) {
        h = min;
        w = h * ratio;
    }
    (w, h, [0.0, 0.0, w, h], false)
}
