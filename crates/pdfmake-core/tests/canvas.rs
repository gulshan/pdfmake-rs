use pdfmake_core::layout::{layout_document, PathOp};
use pdfmake_core::{CreatePdfOptions, DocumentDefinition, NoopCallbackResolver, PdfMake};

fn layout(json: &str) -> pdfmake_core::layout::LayoutResult {
    let doc: DocumentDefinition = serde_json::from_str(json).unwrap();
    let pdfmake = PdfMake::new();
    layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap()
}

#[test]
fn canvas_moves_to_the_next_page_when_it_does_not_fit() {
    // A5 inner height is about 515 pt: 300 + 300 do not fit on one page.
    let laid_out = layout(
        r#"{ "pageSize": "A5", "content": [
            { "canvas": [{ "type": "rect", "x": 0, "y": 0, "w": 50, "h": 300 }] },
            { "canvas": [{ "type": "rect", "x": 0, "y": 0, "w": 50, "h": 300 }] }
        ] }"#,
    );
    assert_eq!(laid_out.pages.len(), 2);
    let first = laid_out.pages[1].vectors().next().unwrap();
    // pdfmake's default page margins are 40 pt.
    assert_eq!(first.path, vec![PathOp::Rect(40.0, 40.0, 50.0, 300.0)]);
}

#[test]
fn canvas_taller_than_a_page_is_an_error_like_pdfmake() {
    let doc: DocumentDefinition = serde_json::from_str(
        r#"{ "pageSize": "A5", "content": [
            { "canvas": [{ "type": "rect", "x": 0, "y": 0, "w": 50, "h": 2000 }] }
        ] }"#,
    )
    .unwrap();
    let pdfmake = PdfMake::new();
    let error = layout_document(&doc, pdfmake.fonts(), pdfmake.vfs()).unwrap_err();
    assert_eq!(error.code(), "INVALID_DOCUMENT");
    assert!(error.to_string().contains("cannot fit on a page"));
}

#[test]
fn canvas_renders_paths_gradients_and_opacity() {
    let json = r#"{ "compress": false, "content": [{ "canvas": [
        { "type": "rect", "x": 0, "y": 0, "w": 100, "h": 20, "linearGradient": ["red", "yellow", "blue"] },
        { "type": "ellipse", "x": 150, "y": 10, "r1": 10, "r2": 10, "color": "teal", "fillOpacity": 0.5 },
        { "type": "line", "x1": 0, "y1": 30, "x2": 100, "y2": 30, "dash": { "length": 3 }, "lineCap": "round" }
    ] }] }"#;
    let doc: DocumentDefinition = serde_json::from_str(json).unwrap();
    let pdf = PdfMake::new()
        .create_pdf(&doc, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    let text = String::from_utf8_lossy(pdf.as_bytes());
    assert!(text.contains("/ShadingType 2"), "axial shading");
    assert!(text.contains("/FunctionType 3"), "stitched gradient stops");
    assert!(text.contains("/Pattern cs"), "gradient fill");
    assert!(text.contains("/ca 0.5"), "fill opacity");
    assert!(text.contains("[3 3] 0 d"), "dash");
    assert!(text.contains("1 J"), "round cap");
}
