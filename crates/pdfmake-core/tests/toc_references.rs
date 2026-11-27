//! Tables of contents (`toc`, `tocItem`) and `pageReference` / `textReference`.
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LayoutResult};
use pdfmake_core::{PageItem, PdfMake};

fn lay_out(doc: &DocumentDefinition) -> Result<LayoutResult, pdfmake_core::PdfMakeError> {
    let pm = PdfMake::new();
    layout_document(doc, pm.fonts(), pm.vfs())
}

fn json(src: &str) -> DocumentDefinition {
    serde_json::from_str(src).unwrap()
}

fn page_texts(r: &LayoutResult, page: usize) -> Vec<String> {
    r.pages[page].spans().map(|s| s.text.clone()).collect()
}

const FILLER: &str = r#"{ "text": "filler", "pageBreak": "after" }"#;

#[test]
fn toc_lists_items_with_their_page_numbers() {
    let doc = json(&format!(
        r#"{{ "content": [
            {{ "toc": {{ "title": "Contents" }} }},
            {FILLER},
            {{ "text": "First", "tocItem": true }},
            {FILLER},
            {{ "text": ["Inside ", {{ "text": "second", "tocItem": true }}] }}
        ] }}"#
    ));
    let r = lay_out(&doc).unwrap();
    assert_eq!(
        page_texts(&r, 0),
        ["Contents", "First", "2", "second", "3", "filler"]
    );
    // Page numbers are right-aligned and link to the entry's destination.
    let first = r.pages[0].spans().find(|s| s.text == "2").unwrap();
    let last = r.pages[0].spans().find(|s| s.text == "3").unwrap();
    assert!((first.x + first.width - (last.x + last.width)).abs() < 0.01);
    let links: Vec<_> = r.pages[0].links().collect();
    assert!(links
        .iter()
        .any(|l| l.targets.destination.as_deref() == Some("toc-_default_-0")));
    assert!(
        (links
            .iter()
            .find(|l| (l.rect[0] - first.x).abs() < 0.01)
            .unwrap()
            .rect[2]
            - first.width)
            .abs()
            < 0.01
    );
    assert!(r.pages[1]
        .destinations()
        .any(|d| d.name == "toc-_default_-0"));
}

#[test]
fn page_and_text_references() {
    let doc = json(&format!(
        r#"{{ "content": [
            {{ "text": ["See page ", {{ "pageReference": "x" }}, ": ", {{ "textReference": "x" }}] }},
            {{ "pageReference": "x", "alignment": "center" }},
            {FILLER}, {FILLER},
            {{ "text": "The target", "id": "x" }}
        ] }}"#
    ));
    let r = lay_out(&doc).unwrap();
    let texts = page_texts(&r, 0);
    assert_eq!(texts[..4], ["See page ", "3", ": ", "The target"]);
    let centered = r.pages[0].spans().nth(4).unwrap();
    assert_eq!(centered.text, "3");
    let page_w = r.pages[0].size.width;
    assert!((centered.x + centered.width / 2.0 - page_w / 2.0).abs() < 0.01);
    assert!(r.pages[0].items.iter().any(|i| matches!(i,
        PageItem::Link(l) if l.targets.destination.as_deref() == Some("x"))));
}

#[test]
fn missing_reference_targets_are_errors() {
    for src in [
        r#"{ "content": [{ "pageReference": "nope" }] }"#,
        r#"{ "content": [{ "textReference": "nope" }] }"#,
    ] {
        let err = lay_out(&json(src)).unwrap_err();
        assert!(err.to_string().contains("reference id not found"), "{err}");
    }
}

#[test]
fn toc_options() {
    let doc = json(
        r#"{ "content": [
            { "toc": { "id": "a", "title": "A", "sortBy": "title", "textStyle": { "fontSize": 8 },
                       "numberStyle": ["big", { "bold": true }] } },
            { "toc": { "id": "none", "title": "Gone", "hideEmpty": true } },
            { "text": "zulu", "tocItem": "a" },
            { "text": "Alpha", "tocItem": ["a"] }
        ], "styles": { "big": { "fontSize": 20 } } }"#,
    );
    let r = lay_out(&doc).unwrap();
    let texts = page_texts(&r, 0);
    assert_eq!(texts[..5], ["A", "Alpha", "1", "zulu", "1"]);
    let spans: Vec<_> = r.pages[0].spans().collect();
    assert_eq!(spans[1].font_size, 8.0);
    assert_eq!(spans[2].font_size, 20.0);
    assert!(!texts.iter().any(|t| t == "Gone"));
}

#[test]
fn builder_matches_json() {
    let from_json = json(
        r#"{ "content": [
            { "toc": { "title": { "text": "Contents", "bold": true }, "textMargin": [0, 2, 0, 2] } },
            { "text": "Intro", "id": "intro", "tocItem": true, "tocStyle": { "italics": true } },
            { "text": ["Page ", { "pageReference": "intro" }, " has ", { "textReference": "intro" }] }
        ] }"#,
    );
    let built = DocumentDefinition::new().content(nodes![
        toc(Toc::new()
            .title(text("Contents").bold())
            .text_margin([0.0, 2.0, 0.0, 2.0])),
        text("Intro")
            .id("intro")
            .toc_item()
            .toc_style(Style::new().italics()),
        text(nodes![
            "Page ",
            page_reference("intro"),
            " has ",
            text_reference("intro")
        ]),
    ]);
    assert_eq!(
        format!("{:?}", lay_out(&from_json).unwrap().pages),
        format!("{:?}", lay_out(&built).unwrap().pages)
    );
    assert_eq!(PdfMake::new().render(&built).unwrap().page_count(), 1);
}
