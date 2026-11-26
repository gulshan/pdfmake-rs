//! Image source resolution and decoding (PNG, JPEG, SVG).

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use base64::Engine;

use crate::model::ImageSource;
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// Decoded image payload ready for embedding as a PDF XObject.
pub enum ImagePixels {
    /// JPEG data embedded as-is with `DCTDecode`.
    Jpeg {
        data: Vec<u8>,
        components: u8,
        /// Adobe CMYK JPEGs store inverted values.
        invert_cmyk: bool,
    },
    /// 8-bit raw samples (`channels` is 1 for gray or 3 for RGB) plus optional alpha.
    Raw {
        color: Vec<u8>,
        channels: u8,
        alpha: Option<Vec<u8>>,
    },
    /// Parsed SVG tree (converted with `svg2pdf` at render time).
    #[cfg(feature = "svg")]
    Svg(Arc<svg2pdf::usvg::Tree>),
}

impl fmt::Debug for ImagePixels {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Jpeg { components, .. } => write!(f, "Jpeg({components} components)"),
            Self::Raw {
                channels, alpha, ..
            } => write!(f, "Raw({channels} channels, alpha: {})", alpha.is_some()),
            #[cfg(feature = "svg")]
            Self::Svg(_) => f.write_str("Svg"),
        }
    }
}

/// A decoded image with its intrinsic size (pdfmake treats 1 px as 1 pt).
#[derive(Debug)]
pub struct ImageData {
    pub width: f32,
    pub height: f32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub pixels: ImagePixels,
}

/// Images loaded during layout, shared by all layout passes and the renderer.
#[derive(Debug, Default)]
pub(crate) struct ImageStore {
    pub images: Vec<Arc<ImageData>>,
    index: HashMap<String, usize>,
}

impl ImageStore {
    /// Returns the cached image for `key`, or loads it with `load`.
    pub fn get_or_load(
        &mut self,
        key: &str,
        load: impl FnOnce() -> Result<ImageData, PdfMakeError>,
    ) -> Result<(usize, Arc<ImageData>), PdfMakeError> {
        if let Some(&idx) = self.index.get(key) {
            return Ok((idx, self.images[idx].clone()));
        }
        let data = Arc::new(load()?);
        let idx = self.images.len();
        self.images.push(data.clone());
        self.index.insert(key.to_string(), idx);
        Ok((idx, data))
    }
}

/// Resolves an `image` value to bytes: a `data:` URL, a key of the document `images`
/// dictionary, or a VFS entry (URLs are pre-fetched into the VFS by the TS facade).
pub fn resolve_image_bytes<'v>(
    src: &str,
    images: Option<&HashMap<String, ImageSource>>,
    vfs: &'v VirtualFileSystem,
) -> Result<Cow<'v, [u8]>, PdfMakeError> {
    let resolved = images
        .and_then(|m| m.get(src))
        .map(ImageSource::url)
        .unwrap_or(src);
    if let Some(data) = decode_data_url(resolved)? {
        return Ok(Cow::Owned(data));
    }
    if let Some(bytes) = vfs.get(resolved).or_else(|| vfs.get(src)) {
        return Ok(Cow::Borrowed(bytes));
    }
    Err(PdfMakeError::VfsFileNotFound(format!(
        "image '{}'",
        truncate(resolved)
    )))
}

fn truncate(s: &str) -> &str {
    match s.char_indices().nth(64) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Decodes `data:[mime][;base64],payload`. Returns `None` if `s` is not a data URL.
pub fn decode_data_url(s: &str) -> Result<Option<Vec<u8>>, PdfMakeError> {
    let Some(rest) = s.strip_prefix("data:") else {
        return Ok(None);
    };
    let (meta, payload) = rest
        .split_once(',')
        .ok_or_else(|| PdfMakeError::InvalidImage("malformed data URL".into()))?;
    if meta.ends_with(";base64") {
        let cleaned: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(cleaned.as_bytes())
            .map(Some)
            .map_err(|e| PdfMakeError::InvalidImage(format!("invalid base64 in data URL: {e}")))
    } else {
        Ok(Some(payload.as_bytes().to_vec()))
    }
}

/// Decodes PNG or JPEG bytes (sniffed by signature).
pub fn decode_image(bytes: &[u8]) -> Result<ImageData, PdfMakeError> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        decode_png(bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes)
    } else {
        Err(PdfMakeError::InvalidImage(
            "unsupported image format (expected PNG or JPEG)".into(),
        ))
    }
}

fn decode_png(bytes: &[u8]) -> Result<ImageData, PdfMakeError> {
    let err = |e: png::DecodingError| PdfMakeError::InvalidImage(format!("PNG: {e}"));
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(err)?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(err)?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);

    let (color, channels, alpha) = match info.color_type {
        png::ColorType::Grayscale => (buf, 1, None),
        png::ColorType::Rgb => (buf, 3, None),
        png::ColorType::GrayscaleAlpha => {
            let (c, a) = split_alpha(&buf, 1);
            (c, 1, Some(a))
        }
        png::ColorType::Rgba => {
            let (c, a) = split_alpha(&buf, 3);
            (c, 3, Some(a))
        }
        png::ColorType::Indexed => {
            return Err(PdfMakeError::InvalidImage(
                "PNG: indexed color was not expanded".into(),
            ))
        }
    };
    // Drop fully opaque alpha channels.
    let alpha = alpha.filter(|a| a.iter().any(|&v| v != 255));
    Ok(ImageData {
        width: w as f32,
        height: h as f32,
        pixel_width: w,
        pixel_height: h,
        pixels: ImagePixels::Raw {
            color,
            channels,
            alpha,
        },
    })
}

fn split_alpha(buf: &[u8], color_channels: usize) -> (Vec<u8>, Vec<u8>) {
    let stride = color_channels + 1;
    let n = buf.len() / stride;
    let mut color = Vec::with_capacity(n * color_channels);
    let mut alpha = Vec::with_capacity(n);
    for px in buf.chunks_exact(stride) {
        color.extend_from_slice(&px[..color_channels]);
        alpha.push(px[color_channels]);
    }
    (color, alpha)
}

/// Reads JPEG dimensions/components from the SOF marker; the data is embedded unchanged.
fn decode_jpeg(bytes: &[u8]) -> Result<ImageData, PdfMakeError> {
    let bad = || PdfMakeError::InvalidImage("JPEG: missing or truncated SOF marker".into());
    let mut i = 2usize;
    let mut adobe = false;
    while i + 4 <= bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = bytes[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        let seg = i + 4;
        if marker == 0xEE && bytes.get(seg..seg + 5) == Some(b"Adobe") {
            adobe = true;
        }
        let is_sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            let s = bytes.get(seg..seg + 6).ok_or_else(bad)?;
            let h = u16::from_be_bytes([s[1], s[2]]) as u32;
            let w = u16::from_be_bytes([s[3], s[4]]) as u32;
            let components = s[5];
            if w == 0 || h == 0 || !matches!(components, 1 | 3 | 4) {
                return Err(bad());
            }
            return Ok(ImageData {
                width: w as f32,
                height: h as f32,
                pixel_width: w,
                pixel_height: h,
                pixels: ImagePixels::Jpeg {
                    data: bytes.to_vec(),
                    components,
                    invert_cmyk: components == 4 && adobe,
                },
            });
        }
        if marker == 0xDA {
            break; // start of scan without a frame header
        }
        i = seg + len.saturating_sub(2);
    }
    Err(bad())
}

/// Parses SVG markup into a tree (text elements are not rendered).
#[cfg(feature = "svg")]
pub fn parse_svg(markup: &str) -> Result<ImageData, PdfMakeError> {
    let opts = svg2pdf::usvg::Options::default();
    let tree = svg2pdf::usvg::Tree::from_str(markup, &opts)
        .map_err(|e| PdfMakeError::InvalidImage(format!("SVG: {e}")))?;
    let size = tree.size();
    Ok(ImageData {
        width: size.width(),
        height: size.height(),
        pixel_width: size.width().ceil() as u32,
        pixel_height: size.height().ceil() as u32,
        pixels: ImagePixels::Svg(Arc::new(tree)),
    })
}

#[cfg(not(feature = "svg"))]
pub fn parse_svg(_markup: &str) -> Result<ImageData, PdfMakeError> {
    Err(PdfMakeError::InvalidImage(
        "SVG support is disabled (enable the `svg` feature)".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_url_and_vfs_resolution() {
        let mut vfs = VirtualFileSystem::new();
        vfs.insert("logo.png", vec![1, 2, 3]);
        let mut images = HashMap::new();
        images.insert("logo".to_string(), ImageSource::Url("logo.png".into()));
        assert_eq!(
            &*resolve_image_bytes("logo", Some(&images), &vfs).unwrap(),
            &[1, 2, 3]
        );
        assert_eq!(
            &*resolve_image_bytes("data:image/png;base64,AQID", None, &vfs).unwrap(),
            &[1, 2, 3]
        );
        assert!(resolve_image_bytes("missing.png", None, &vfs).is_err());
    }

    #[test]
    fn jpeg_header_is_parsed() {
        // SOI, APP14 Adobe, SOF0 (8-bit, 20x10, 3 components), EOI
        let mut jpg = vec![0xFF, 0xD8];
        jpg.extend([0xFF, 0xEE, 0x00, 0x07, b'A', b'd', b'o', b'b', b'e']);
        jpg.extend([0xFF, 0xC0, 0x00, 0x11, 8, 0, 10, 0, 20, 3]);
        jpg.extend([1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
        jpg.extend([0xFF, 0xD9]);
        let img = decode_image(&jpg).unwrap();
        assert_eq!((img.pixel_width, img.pixel_height), (20, 10));
        assert!(matches!(
            img.pixels,
            ImagePixels::Jpeg {
                components: 3,
                invert_cmyk: false,
                ..
            }
        ));
    }
}
