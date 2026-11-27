//! The PDF outline (bookmarks): `outline`, `outlineText`, `outlineExpanded`,
//! `outlineParentId` and `toc.outlines`.
use pdfmake_core::build::*;
use pdfmake_core::{FontFiles, PdfMake};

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

/// Uncompressed PDF as text.
fn pdf_text(doc: DocumentDefinition) -> String {
    let pdf = roboto().render(&doc.compress(false)).unwrap();
    String::from_utf8_lossy(pdf.as_bytes()).into_owned()
}

/// The object `n 0 obj ... endobj` with this key and value, e.g. `/Title (A)`.
fn object_with<'a>(pdf: &'a str, entry: &str) -> &'a str {
    let at = pdf.find(entry).unwrap_or_else(|| panic!("no {entry:?}"));
    let start = pdf[..at].rfind(" obj").unwrap();
    let end = at + pdf[at..].find("endobj").unwrap();
    &pdf[start..end]
}

#[test]
fn no_outline_without_entries() {
    let out = pdf_text(DocumentDefinition::new().content(nodes![text("x").id("a")]));
    assert!(!out.contains("/Outlines"));
    assert!(!out.contains("/PageMode"));
}

#[test]
fn entries_nest_under_earlier_parents() {
    let doc: DocumentDefinition = serde_json::from_str(
        r#"{ "content": [
            { "text": "One", "id": "one", "outline": true, "outlineExpanded": true },
            { "text": "Child", "id": "child", "outline": true, "outlineParentId": "one" },
            { "text": "Grandchild", "outline": true, "outlineParentId": "child",
              "outlineText": "Custom" },
            { "text": ["a ", { "text": "Inline", "outline": true, "outlineParentId": "one" }] },
            { "text": "Orphan", "outline": true, "outlineParentId": "later" },
            { "text": "Later", "outline": true, "id": "later" },
            { "stack": ["ignored"], "outline": true }
        ] }"#,
    )
    .unwrap();
    let out = pdf_text(doc);
    assert!(out.contains("/PageMode /UseOutlines"));
    // Visible: One, Child, Inline (Child is closed), Orphan, Later.
    let root = object_with(&out, "/Type /Outlines");
    assert!(root.contains("/Count 5"), "{root}");

    let one = object_with(&out, "/Title (One)");
    assert!(one.contains("/Count 2"), "{one}");
    let child = object_with(&out, "/Title (Child)");
    assert!(child.contains("/Count -1"), "{child}");
    assert!(child.contains("/Next"), "{child}");
    assert!(out.contains("/Title (Custom)"));
    assert!(!out.contains("/Title (Grandchild)"));
    let inline = object_with(&out, "/Title (Inline)");
    assert!(
        inline.contains("/Prev") && !inline.contains("/Next"),
        "{inline}"
    );
    assert!(object_with(&out, "/Title (Orphan)").contains("/Next"));
    assert!(!out.contains("/Title (ignored)"));
    assert!(one.contains("/Dest [") && one.contains("/XYZ"), "{one}");
}

#[test]
fn toc_outlines_mark_its_entries() {
    let doc = DocumentDefinition::new().content(nodes![
        toc(Toc::new().outlines()),
        text("Heading").toc_item(),
        text("Other").toc_item().outline_text("Renamed"),
    ]);
    let out = pdf_text(doc);
    assert!(out.contains("/Title (Heading)"));
    assert!(out.contains("/Title (Renamed)"));

    let plain = pdf_text(
        DocumentDefinition::new().content(nodes![toc(Toc::new()), text("Heading").toc_item()]),
    );
    assert!(!plain.contains("/Outlines"));
}
