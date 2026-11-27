//! OpenType features (`fontFeatures`).
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LayoutResult};
use pdfmake_core::{FontFiles, PdfMake};

fn roboto() -> PdfMake {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/pdfmake-rs/src/fonts/Roboto"
    );
    let read = |name: &str| std::fs::read(format!("{dir}/{name}")).unwrap();
    let mut pm = PdfMake::new();
    pm.add_font_family("Roboto", FontFiles::new(read("Roboto-Regular.ttf")));
    pm
}

fn lay_out(pm: &PdfMake, doc: &DocumentDefinition) -> LayoutResult {
    layout_document(doc, pm.fonts(), pm.vfs()).unwrap()
}

fn json(src: &str) -> DocumentDefinition {
    serde_json::from_str(src).unwrap()
}

#[test]
fn font_features_change_the_shaped_glyphs() {
    let pm = roboto();
    let glyphs = |node: Node| {
        let laid = lay_out(&pm, &DocumentDefinition::new().content(nodes![node]));
        let s = laid.pages[0].spans().next().unwrap().clone();
        (s.shaped.iter().map(|g| g.gid).collect::<Vec<_>>(), s.width)
    };
    let (plain, plain_w) = glyphs(text("Hello"));
    let (small_caps, small_caps_w) = glyphs(text("Hello").font_features(["smcp"]));
    assert_ne!(plain, small_caps);
    assert!(small_caps_w > plain_w, "small caps are wider in Roboto");

    // `fi` is a ligature by default; `{ "liga": false }` keeps two glyphs.
    let liga = |src: &str| {
        let laid = lay_out(&pm, &json(src));
        let n = laid.pages[0].spans().next().unwrap().shaped.len();
        n
    };
    assert_eq!(liga(r#"{ "content": [{ "text": "fi" }] }"#), 1);
    assert_eq!(
        liga(r#"{ "content": [{ "text": "fi", "fontFeatures": { "liga": false } }] }"#),
        2
    );
    assert_eq!(
        liga(r#"{ "content": [{ "text": "fi", "fontFeatures": ["-liga"] }] }"#),
        2
    );
}

#[test]
fn font_features_are_inherited_from_styles() {
    let pm = roboto();
    let laid = lay_out(
        &pm,
        &json(
            r#"{ "styles": { "sc": { "fontFeatures": ["smcp"] } },
                "content": [{ "stack": ["Hello"], "style": "sc" }, "Hello"] }"#,
        ),
    );
    let spans: Vec<_> = laid.pages[0].spans().collect();
    assert_ne!(spans[0].shaped[1].gid, spans[1].shaped[1].gid);
}
