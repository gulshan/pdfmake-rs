use pdfmake_core::layout::layout_document;
use pdfmake_core::{CreatePdfOptions, DocumentDefinition, NoopCallbackResolver, PdfMake};

fn pdf_text(json: &str) -> String {
    let doc: DocumentDefinition = serde_json::from_str(json).unwrap();
    let pdf = PdfMake::new()
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    String::from_utf8_lossy(pdf.as_bytes()).into_owned()
}

#[test]
fn text_links_are_inherited_and_cover_each_span() {
    let doc: DocumentDefinition = serde_json::from_str(
        r#"{
            "styles": { "link": { "link": "https://styled.example" } },
            "content": [
                { "text": ["plain ", { "text": "linked", "link": "https://a.example" }, " plain"] },
                { "stack": ["inherited from the stack", { "text": "own wins", "link": "https://b.example" }], "link": "https://stack.example" },
                { "text": "from a style", "style": "link" },
                { "text": "no link" }
            ]
        }"#,
    )
    .unwrap();
    let pdfmake = PdfMake::new();
    let laid_out = layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap();
    let links: Vec<_> = laid_out.pages[0].links().collect();
    let urls: Vec<&str> = links
        .iter()
        .map(|l| l.targets.url.as_deref().unwrap())
        .collect();
    assert_eq!(
        urls,
        [
            "https://a.example",
            "https://stack.example",
            "https://b.example",
            "https://styled.example"
        ]
    );
    // The link covers its span: same x and width, from the inline's top.
    let span = laid_out.pages[0]
        .spans()
        .find(|s| s.text == "linked")
        .unwrap();
    let [x, y, w, h] = links[0].rect;
    assert_eq!((x, w), (span.x, span.width));
    assert!((y - (span.y_baseline - span.run_ascender)).abs() < 1e-3);
    assert!(h > 0.0 && h <= span.run_height + 1e-3);
}

#[test]
fn writes_uri_page_and_named_destination_links() {
    let text = pdf_text(
        r#"{
            "compress": false,
            "content": [
                { "text": "Site", "link": "https://example.com/a?b=c" },
                { "text": "Page two", "linkToPage": 2 },
                { "text": "No such page", "linkToPage": 9 },
                { "text": "To the chapter", "linkToDestination": "chapter" },
                { "text": "Chapter", "id": "chapter", "pageBreak": "before" }
            ]
        }"#,
    );
    assert!(text.contains("/S /URI"));
    assert!(text.contains("(https://example.com/a?b=c)"));
    assert_eq!(
        text.matches("/Dest [").count(),
        1,
        "linkToPage 9 is skipped"
    );
    assert!(text.contains("/S /GoTo"));
    assert!(text.contains("/D (chapter)"));
    assert!(text.contains("/Dests"));
    assert!(text.contains("/Names [(chapter)"));
    assert_eq!(text.matches("/Subtype /Link").count(), 3);
    assert!(text.contains("/Border [0 0 0]"));
    assert!(text.contains("/Annots"));
}

#[test]
fn the_first_id_in_a_text_node_names_its_first_line() {
    let doc: DocumentDefinition = serde_json::from_str(
        r#"{
            "content": [
                { "text": ["intro ", { "text": "named", "id": "inner" }] },
                { "stack": ["stack ids are not destinations"], "id": "stack" },
                { "text": "header twice", "id": "dup" },
                { "text": "header twice", "id": "dup" }
            ]
        }"#,
    )
    .unwrap();
    let pdfmake = PdfMake::new();
    let laid_out = layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap();
    let names: Vec<&str> = laid_out.pages[0]
        .destinations()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(names, ["inner", "dup", "dup"]);
    // The destination is the node's first line, not where the inner item is.
    let first = laid_out.pages[0].spans().next().unwrap();
    let inner = laid_out.pages[0].destinations().next().unwrap();
    assert_eq!(inner.x, first.x);

    // Only the first of a repeated name reaches the PDF name tree.
    let text = pdf_text(
        r#"{ "compress": false, "content": [
            { "text": "a", "id": "dup" }, { "text": "b", "id": "dup", "pageBreak": "before" }
        ] }"#,
    );
    assert_eq!(text.matches("(dup)").count(), 1);
}

#[test]
fn images_link_with_their_own_properties_only() {
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==";
    let doc: DocumentDefinition = serde_json::from_str(&format!(
        r#"{{ "content": [
            {{ "stack": [{{ "image": "{png}", "width": 20 }}], "link": "https://ignored.example" }},
            {{ "image": "{png}", "width": 30, "height": 10, "link": "https://image.example" }}
        ] }}"#
    ))
    .unwrap();
    let pdfmake = PdfMake::new();
    let laid_out = layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap();
    let links: Vec<_> = laid_out.pages[0].links().collect();
    assert_eq!(links.len(), 1);
    assert_eq!(
        links[0].targets.url.as_deref(),
        Some("https://image.example")
    );
    assert_eq!(links[0].rect[2..], [30.0, 10.0]);
}
