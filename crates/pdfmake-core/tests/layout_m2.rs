use pdfmake_core::layout::layout_document;
use pdfmake_core::layout::shaping::{shape_text, wrap_text_uax14};
use pdfmake_core::{
    ContentInput, ContentNode, ContentObject, CreatePdfOptions, DocumentDefinition, NodeKind,
    NodeProps, NoopCallbackResolver, PageOrientation, PdfMake, UnbreakableOverflowPolicy,
};

#[test]
fn uax14_wrapping_and_bidi_shaping() {
    let wrapped = wrap_text_uax14("Hello world from pdfmake-rs", 60.0, |s| {
        Ok(s.chars().count() as f32 * 6.0)
    })
    .unwrap();
    assert!(wrapped.len() >= 2);
    assert_eq!(wrapped[0], "Hello");

    let rtl_run = shape_text("שלום world", None, 12.0, 0.0).unwrap();
    assert!(rtl_run.is_rtl);
    assert!(rtl_run.width > 0.0);
}

#[test]
fn columns_and_lists_layout() {
    let json = r#"{
        "content": [
            {
                "columns": [
                    { "width": 100, "text": "Fixed column" },
                    { "width": "*", "text": "Flexible star column with enough text to wrap nicely" },
                    { "width": "auto", "text": "Auto" }
                ],
                "columnGap": 12
            },
            {
                "ul": ["Bullet one", "Bullet two"]
            },
            {
                "ol": ["First", "Second", "Third"],
                "type": "upper-roman",
                "start": 2
            }
        ]
    }"#;
    let doc: DocumentDefinition = serde_json::from_str(json).unwrap();
    let pdfmake = PdfMake::new();
    let laid_out = layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap();
    assert_eq!(laid_out.pages.len(), 1);
    let texts: Vec<&str> = laid_out.pages[0].spans().map(|s| s.text.as_str()).collect();
    assert!(texts.contains(&"Fixed column"));
    assert!(texts.contains(&"Auto"));
    // ul bullets are vector discs (pdfmake), ol markers are text with a trailing space
    let discs = laid_out.pages[0]
        .items
        .iter()
        .filter(|i| matches!(i, pdfmake_core::PageItem::Ellipse(_)))
        .count();
    assert_eq!(discs, 2);
    assert!(texts.contains(&"II. "));
    assert!(texts.contains(&"III. "));
    assert!(texts.contains(&"IV. "));

    let out = pdfmake
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    assert!(out.as_bytes().starts_with(b"%PDF-"));
}

#[test]
fn unbreakable_block_moves_to_next_page_and_errors_on_overflow() {
    // Fill ~87% of page 1 (60 Helvetica lines of 11.1pt), then add an unbreakable stack of 15 lines
    let mut nodes: Vec<ContentNode> = (0..60)
        .map(|i| ContentNode::Text(format!("Filler line {i}")))
        .collect();
    let block_lines: Vec<ContentNode> = (0..15)
        .map(|i| ContentNode::Text(format!("Unbreakable line {i}")))
        .collect();
    nodes.push(ContentNode::Object(Box::new(ContentObject {
        kind: NodeKind::Stack(block_lines),
        props: NodeProps {
            unbreakable: Some(true),
            ..Default::default()
        },
    })));

    let doc = DocumentDefinition {
        content: ContentInput::List(nodes),
        ..Default::default()
    };
    let pdfmake = PdfMake::new();
    let out = pdfmake
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    assert_eq!(out.page_count(), 2);

    // Now test UnbreakableOverflowPolicy::Error with a 100-line unbreakable block
    let huge_lines: Vec<ContentNode> = (0..100)
        .map(|i| ContentNode::Text(format!("Huge unbreakable line {i}")))
        .collect();
    let err_doc = DocumentDefinition {
        content: ContentInput::List(vec![ContentNode::Object(Box::new(ContentObject {
            kind: NodeKind::Stack(huge_lines),
            props: NodeProps {
                unbreakable: Some(true),
                ..Default::default()
            },
        }))]),
        unbreakable_overflow: Some(UnbreakableOverflowPolicy::Error),
        ..Default::default()
    };
    let res = pdfmake.create_pdf(
        &err_doc,
        &CreatePdfOptions::default(),
        &NoopCallbackResolver,
    );
    assert!(res.is_err());
}

#[test]
fn sections_override_page_orientation() {
    // pdfmake 0.3 `section` nodes
    let json = r#"{
        "content": [
            { "section": ["Portrait section"], "pageSize": "A4", "pageOrientation": "portrait" },
            { "section": ["Landscape section"], "pageSize": "A4", "pageOrientation": "landscape" }
        ]
    }"#;
    let doc: DocumentDefinition = serde_json::from_str(json).unwrap();
    let pdfmake = PdfMake::new();
    let out = pdfmake
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    assert_eq!(out.page_count(), 2);

    let laid_out = layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap();
    assert!(laid_out.pages[0].size.height > laid_out.pages[0].size.width);
    assert!(laid_out.pages[1].size.width > laid_out.pages[1].size.height);
    let _ = PageOrientation::Landscape;
}

#[test]
fn inline_rich_text_spans() {
    let json = r##"{
        "content": [
            {
                "text": [
                    "Normal ",
                    { "text": "bold", "bold": true, "color": "#ff0000", "decoration": "underline" },
                    " end"
                ]
            }
        ]
    }"##;
    let doc: DocumentDefinition = serde_json::from_str(json).unwrap();
    let pdfmake = PdfMake::new();
    let out = pdfmake
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    assert_eq!(out.page_count(), 1);
    assert!(out.as_bytes().starts_with(b"%PDF-"));
}
