use std::collections::HashMap;

use base64::Engine;
use pdfmake_core::layout::layout_document;
use pdfmake_core::{
    CreatePdfOptions, DocumentDefinition, FontFamily, NoopCallbackResolver, PdfMake,
};

fn doc(json: &str) -> DocumentDefinition {
    serde_json::from_str(json).expect("valid document JSON")
}

/// Encodes a `w x h` RGBA PNG with a transparent left half.
fn rgba_png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().unwrap();
        let mut data = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                data.extend([200, 30, 30, if x < w / 2 { 0 } else { 255 }]);
            }
        }
        writer.write_image_data(&data).unwrap();
    }
    out
}

fn data_url(bytes: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

#[test]
fn png_image_sizes_fit_cover_and_smask() {
    let png = data_url(&rgba_png(40, 20));
    let d = doc(&format!(
        r#"{{
        "compress": false,
        "images": {{ "logo": "{png}" }},
        "content": [
            {{ "image": "logo" }},
            {{ "image": "logo", "width": 100 }},
            {{ "image": "logo", "fit": [30, 30] }},
            {{ "image": "logo", "cover": {{ "width": 50, "height": 50, "align": "left" }} }},
            {{ "image": "{png}", "opacity": 0.5, "alignment": "right", "width": 10 }}
        ]
    }}"#
    ));
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let imgs: Vec<_> = laid.pages[0].images().collect();
    assert_eq!(imgs.len(), 5);
    // the same source is decoded once
    assert_eq!(laid.images.len(), 1);
    assert_eq!((imgs[0].width, imgs[0].height), (40.0, 20.0));
    assert_eq!((imgs[1].width, imgs[1].height), (100.0, 50.0));
    assert_eq!((imgs[2].width, imgs[2].height), (30.0, 15.0));
    // cover: scaled to 100x50 to fill 50x50, left-aligned, clipped
    assert_eq!((imgs[3].width, imgs[3].height), (100.0, 50.0));
    assert_eq!(imgs[3].clip.map(|c| (c[2], c[3])), Some((50.0, 50.0)));
    // vertical flow: each image starts below the previous one
    assert!((imgs[1].y - (imgs[0].y + 20.0)).abs() < 1e-3);
    // right-aligned
    assert!((imgs[4].x + imgs[4].width - (595.28 - 40.0)).abs() < 0.01);

    let out = pm
        .create_pdf(&d, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    let s = String::from_utf8_lossy(out.as_bytes());
    assert!(s.contains("/Subtype /Image"));
    assert!(s.contains("/SMask"));
    assert!(s.contains("/Im1 Do") || s.contains("/Im1  Do") || s.contains("Im1"));
    assert!(s.contains("/CA 0.5") || s.contains("/ca 0.5"));
}

#[test]
fn jpeg_from_vfs_uses_dct_decode() {
    let mut jpg = vec![0xFF, 0xD8];
    jpg.extend([0xFF, 0xC0, 0x00, 0x11, 8, 0, 8, 0, 16, 3]);
    jpg.extend([1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]);
    jpg.extend([0xFF, 0xD9]);
    let mut pm = PdfMake::new();
    pm.add_vfs_file("https://example.com/photo.jpg", jpg);
    let d =
        doc(r#"{ "compress": false, "content": [{ "image": "https://example.com/photo.jpg" }] }"#);
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let img = laid.pages[0].images().next().unwrap();
    assert_eq!((img.width, img.height), (16.0, 8.0));
    let out = pm
        .create_pdf(&d, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    assert!(String::from_utf8_lossy(out.as_bytes()).contains("/DCTDecode"));
}

#[test]
fn missing_image_is_an_error() {
    let d = doc(r#"{ "content": [{ "image": "nope.png" }] }"#);
    let pm = PdfMake::new();
    assert!(pm
        .create_pdf(&d, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .is_err());
}

#[cfg(feature = "svg")]
#[test]
fn svg_is_embedded_as_form_xobject() {
    let d = doc(r##"{ "compress": false, "content": [
            { "svg": "<svg xmlns='http://www.w3.org/2000/svg' width='120' height='60'><rect width='120' height='60' fill='#09f'/></svg>", "width": 60 },
            "after"
        ] }"##);
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let img = laid.pages[0].images().next().unwrap();
    assert_eq!((img.width, img.height), (60.0, 30.0));
    let out = pm
        .create_pdf(&d, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    let s = String::from_utf8_lossy(out.as_bytes());
    assert!(s.contains("/Subtype /Form"));
}

fn system_font() -> Option<Vec<u8>> {
    [
        "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ]
    .iter()
    .find_map(|p| std::fs::read(p).ok())
}

#[test]
fn embedded_fonts_are_subset() {
    let Some(font) = system_font() else {
        eprintln!("no system TTF found; skipping");
        return;
    };
    let full_len = font.len();
    let mut pm = PdfMake::new();
    pm.add_vfs_file("Sans.ttf", font);
    let mut fonts = HashMap::new();
    fonts.insert("Sans".to_string(), FontFamily::from_normal("Sans.ttf"));
    pm.add_fonts(fonts);

    let d = doc(r#"{ "compress": false, "content": ["Hello subset"] }"#);
    let out = pm
        .create_pdf(&d, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    let s = String::from_utf8_lossy(out.as_bytes());
    // subset tag prefix on the base font
    let base = s.split("/BaseFont /").nth(1).unwrap();
    assert_eq!(base.as_bytes()[6], b'+', "BaseFont = {}", &base[..20]);
    assert!(
        out.as_bytes().len() < full_len / 4,
        "pdf {} vs font {full_len}",
        out.as_bytes().len()
    );
}
