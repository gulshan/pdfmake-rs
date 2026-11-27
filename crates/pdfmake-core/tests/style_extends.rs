//! Named styles based on other styles (`extends`).
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LayoutResult, PositionedSpan};
use pdfmake_core::{FontFiles, FontStyle, PdfMake};

fn roboto() -> PdfMake {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/pdfmake-rs/src/fonts/Roboto"
    );
    let read = |name: &str| std::fs::read(format!("{dir}/{name}")).unwrap();
    let mut pm = PdfMake::new();
    pm.add_font_family(
        "Roboto",
        FontFiles::new(read("Roboto-Regular.ttf"))
            .bold(read("Roboto-Medium.ttf"))
            .italics(read("Roboto-Italic.ttf"))
            .bold_italics(read("Roboto-MediumItalic.ttf")),
    );
    pm
}

fn lay_out(doc: &DocumentDefinition) -> LayoutResult {
    let pm = roboto();
    layout_document(doc, pm.fonts(), pm.vfs()).unwrap()
}

fn span<'a>(laid: &'a LayoutResult, text: &str) -> &'a PositionedSpan {
    laid.pages[0]
        .spans()
        .find(|s| s.text == text)
        .unwrap_or_else(|| panic!("no span {text:?}"))
}

#[test]
fn extends_resolves_like_pdfmake() {
    let doc: DocumentDefinition = serde_json::from_str(
        r##"{
        "styles": {
            "base": { "fontSize": 14, "color": "blue" },
            "emph": { "extends": "base", "bold": true },
            "warn": { "color": "red", "italics": true },
            "chain": { "extends": ["emph", "warn"], "fontSize": 18 },
            "d": { "color": "#111111" },
            "b": { "extends": "d", "color": "#222222" },
            "c": { "extends": "d" },
            "diamond": { "extends": ["b", "c"] },
            "loopA": { "extends": "loopB", "color": "green" },
            "loopB": { "extends": "loopA", "fontSize": 16, "color": "purple" }
        },
        "content": [
            { "text": "chain", "style": "chain" },
            { "text": "diamond", "style": "diamond" },
            { "text": "loop", "style": "loopA" }
        ]
    }"##,
    )
    .unwrap();
    let laid = lay_out(&doc);
    let chain = span(&laid, "chain");
    assert_eq!(chain.font_size, 18.0, "own properties win");
    assert_eq!(
        chain.color,
        Color::parse("red").unwrap(),
        "later parents win"
    );
    assert_eq!(
        chain.font_style,
        FontStyle::BoldItalics,
        "bold from emph, italics from warn"
    );
    // pdfmake looks through c (and its parent d) before b.
    assert_eq!(
        span(&laid, "diamond").color,
        Color::parse("#111111").unwrap()
    );
    let looped = span(&laid, "loop");
    assert_eq!(looped.color, Color::parse("green").unwrap());
    assert_eq!(looped.font_size, 16.0);
}

#[test]
fn builder_extends_matches_json() {
    let built = DocumentDefinition::new()
        .style("base", Style::new().font_size(20.0))
        .style("derived", Style::new().extends(["base"]).bold())
        .content(nodes![text("x").style("derived")]);
    let laid = lay_out(&built);
    let s = span(&laid, "x");
    assert_eq!(s.font_size, 20.0);
    assert_eq!(s.font_style, FontStyle::Bold);
}
