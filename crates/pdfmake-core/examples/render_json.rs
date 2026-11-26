//! Renders pdfmake JSON document definitions to PDF files (used by the parity harness).
//!
//! Usage:
//! `cargo run --release -p pdfmake-core --example render_json -- <fonts-dir> <out-dir> <doc.json>...`
//!
//! Every file in `<fonts-dir>` is added to the VFS under its file name, and
//! `<fonts-dir>/fonts.json` (pdfmake `TFontDictionary`) registers the font families.
//! Each `<name>.json` is written to `<out-dir>/<name>.pdf`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use pdfmake_core::{
    CreatePdfOptions, DocumentDefinition, FontFamily, NoopCallbackResolver, PdfMake,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: render_json <fonts-dir> <out-dir> <doc.json>...");
        std::process::exit(2);
    }
    let fonts_dir = Path::new(&args[0]);
    let out_dir = PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir)?;

    let mut pm = PdfMake::new();
    for entry in std::fs::read_dir(fonts_dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e != "json") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            pm.add_vfs_file(name, std::fs::read(&path)?);
        }
    }
    let fonts: HashMap<String, FontFamily> =
        serde_json::from_slice(&std::fs::read(fonts_dir.join("fonts.json"))?)?;
    pm.add_fonts(fonts);

    let mut failed = 0;
    for doc_path in &args[2..] {
        let doc_path = Path::new(doc_path);
        let stem = doc_path.file_stem().unwrap().to_string_lossy();
        let started = Instant::now();
        let result = std::fs::read(doc_path)
            .map_err(|e| e.to_string())
            .and_then(|b| {
                serde_json::from_slice::<DocumentDefinition>(&b).map_err(|e| e.to_string())
            })
            .and_then(|doc| {
                pm.create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
                    .map_err(|e| e.to_string())
            });
        match result {
            Ok(out) => {
                std::fs::write(out_dir.join(format!("{stem}.pdf")), out.as_bytes())?;
                println!(
                    "ok {stem} pages={} bytes={} ms={}",
                    out.page_count(),
                    out.as_bytes().len(),
                    started.elapsed().as_millis()
                );
            }
            Err(e) => {
                failed += 1;
                println!("error {stem}: {e}");
            }
        }
    }
    if failed > 0 {
        std::process::exit(1);
    }
    Ok(())
}
