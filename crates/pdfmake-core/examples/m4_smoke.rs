//! Writes sample PDFs exercising Milestone 4 features (font subsetting, PNG/JPEG/SVG,
//! encryption) for inspection with external tools.
//!
//! Usage: `cargo run -p pdfmake-core --example m4_smoke -- <out-dir> [font.ttf]`

use std::collections::HashMap;
use std::path::PathBuf;

use pdfmake_core::{
    CreatePdfOptions, DocumentDefinition, FontFamily, NoopCallbackResolver, PdfMake,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let out_dir = PathBuf::from(args.next().unwrap_or_else(|| "target/m4-smoke".into()));
    std::fs::create_dir_all(&out_dir)?;

    let mut pm = PdfMake::new();
    if let Some(font_path) = args.next() {
        pm.add_vfs_file("Body.ttf", std::fs::read(font_path)?);
        let mut fonts = HashMap::new();
        fonts.insert("Body".to_string(), FontFamily::from_normal("Body.ttf"));
        pm.add_fonts(fonts);
    }

    // 2x2 RGBA PNG (red/green/blue/transparent)
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 2, 2);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&[
            255, 0, 0, 255, 0, 255, 0, 255, //
            0, 0, 255, 255, 0, 0, 0, 0,
        ])?;
    }
    let png = format!(
        "data:image/png;base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png_bytes)
    );
    let samples = [
        (
            "media.pdf",
            format!(
                r##"{{
                "info": {{ "title": "M4 media" }},
                "content": [
                    "Subset font: The quick brown fox jumps over the lazy dog",
                    {{ "image": "{png}", "width": 120 }},
                    {{ "svg": "<svg xmlns='http://www.w3.org/2000/svg' width='200' height='80'><rect width='200' height='80' rx='12' fill='#0a7'/><circle cx='40' cy='40' r='25' fill='#fff'/></svg>", "fit": [200, 80] }},
                    "End of media sample"
                ]
            }}"##
            ),
        ),
        (
            "encrypted.pdf",
            r#"{
                "userPassword": "user123",
                "ownerPassword": "owner456",
                "permissions": { "printing": "highResolution", "copying": true },
                "info": { "title": "Encrypted sample" },
                "content": ["Encrypted text: secret payload"]
            }"#
            .to_string(),
        ),
    ];

    for (name, json) in samples {
        let doc: DocumentDefinition = serde_json::from_str(&json)?;
        let out = pm.create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)?;
        let path = out_dir.join(name);
        std::fs::write(&path, out.as_bytes())?;
        println!(
            "{} ({} bytes, {} pages)",
            path.display(),
            out.as_bytes().len(),
            out.page_count()
        );
    }
    Ok(())
}
