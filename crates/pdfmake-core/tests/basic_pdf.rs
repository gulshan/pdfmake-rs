use pdfmake_core::{
    ContentInput, ContentNode, ContentObject, CreatePdfOptions, DocumentDefinition, DocumentInfo,
    NodeKind, NodeProps, NoopCallbackResolver, PageBreak, PdfMake, Style,
};

#[test]
fn generates_valid_pdf_with_standard_fallback() {
    let pdfmake = PdfMake::new();
    let doc = DocumentDefinition {
        info: Some(DocumentInfo {
            title: Some("Milestone 1 Test".to_string()),
            author: Some("pdfmake-rs".to_string()),
            ..Default::default()
        }),
        content: ContentInput::List(vec![
            ContentNode::Text("Hello from pdfmake-rs!".to_string()),
            ContentNode::Object(Box::new(ContentObject {
                kind: NodeKind::Text(Box::new(ContentNode::Text(
                    "Second paragraph with bold and centering.".to_string(),
                ))),
                props: NodeProps {
                    inline: Style {
                        bold: Some(true),
                        font_size: Some(16.0),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            })),
            ContentNode::Object(Box::new(ContentObject {
                kind: NodeKind::Text(Box::new(ContentNode::Text("Page two content".to_string()))),
                props: NodeProps {
                    page_break: Some(PageBreak::Before),
                    ..Default::default()
                },
            })),
        ]),
        default_style: Some(Style {
            font_size: Some(12.0),
            ..Default::default()
        }),
        ..Default::default()
    };

    let out = pdfmake
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .expect("create_pdf should succeed");

    assert_eq!(out.page_count(), 2);
    let bytes = out.as_bytes();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.windows(5).any(|w| w == b"%%EOF"));
    assert!(!out.to_base64().is_empty());
}

#[test]
fn vfs_store_and_retrieve() {
    let mut pdfmake = PdfMake::new();
    pdfmake.add_vfs_file("test.bin", vec![1, 2, 3, 4]);
    assert!(pdfmake.vfs().contains("test.bin"));
    assert_eq!(pdfmake.vfs().get("test.bin"), Some(&[1, 2, 3, 4][..]));
}

#[test]
fn parses_json_document_definition() {
    let json = r##"{
        "pageSize": "LETTER",
        "pageMargins": [30, 40, 30, 40],
        "content": [
            "First line",
            { "text": "Styled line", "fontSize": 18, "color": "#ff0000", "alignment": "center" }
        ]
    }"##;
    let doc: DocumentDefinition = serde_json::from_str(json).expect("valid json doc");
    let pdfmake = PdfMake::new();
    let out = pdfmake
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .expect("create_pdf should succeed");
    assert_eq!(out.page_count(), 1);
    assert!(out.as_bytes().starts_with(b"%PDF-"));
}
