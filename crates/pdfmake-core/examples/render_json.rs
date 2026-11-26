//! Renders pdfmake JSON document definitions to PDF files (used by the parity harness).
//!
//! Usage:
//! `cargo run --release -p pdfmake-core --example render_json -- [--iterations N] <fonts-dir> <out-dir> <doc.json>...`
//!
//! Every file in `<fonts-dir>` is added to the VFS under its file name, and
//! `<fonts-dir>/fonts.json` (pdfmake `TFontDictionary`) registers the font families.
//! Each `<name>.json` is written to `<out-dir>/<name>.pdf`.
//!
//! With `--iterations N` (benchmark mode), each document is rendered once to warm up and then
//! `N` more times; the line reports the median and minimum time in milliseconds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use pdfmake_core::{
    CreatePdfOptions, DocumentDefinition, FontFamily, NoopCallbackResolver, PdfMake,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut iterations = 0usize;
    if let Some(i) = args.iter().position(|a| a == "--iterations") {
        iterations = args.get(i + 1).and_then(|n| n.parse().ok()).unwrap_or(0);
        args.drain(i..(i + 2).min(args.len()));
    }
    if args.len() < 3 {
        eprintln!("usage: render_json [--iterations N] <fonts-dir> <out-dir> <doc.json>...");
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
        let bytes = std::fs::read(doc_path)?;
        // Parsing the JSON is part of the work (the WASM API takes JSON as well).
        let render = || {
            serde_json::from_slice::<DocumentDefinition>(&bytes)
                .map_err(|e| e.to_string())
                .and_then(|doc| {
                    pm.create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
                        .map_err(|e| e.to_string())
                })
        };
        let started = Instant::now();
        let result = render();
        let first_ms = started.elapsed().as_secs_f64() * 1000.0;
        match result {
            Ok(out) => {
                std::fs::write(out_dir.join(format!("{stem}.pdf")), out.as_bytes())?;
                if iterations == 0 {
                    println!(
                        "ok {stem} pages={} bytes={} ms={first_ms:.0}",
                        out.page_count(),
                        out.as_bytes().len(),
                    );
                    continue;
                }
                let mut times: Vec<f64> = (0..iterations)
                    .map(|_| {
                        let t = Instant::now();
                        let _ = std::hint::black_box(render());
                        t.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                times.sort_by(f64::total_cmp);
                println!(
                    "ok {stem} pages={} bytes={} first={first_ms:.3} median={:.3} min={:.3}",
                    out.page_count(),
                    out.as_bytes().len(),
                    times[times.len() / 2],
                    times[0],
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
