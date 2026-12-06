use pdfmake_core::{parse_document, PdfMakeError};

#[test]
fn errors_point_at_the_property() {
    let doc = serde_json::json!({
        "pageSize": "A4",
        "styles": { "header": { "fontSize": 18 } },
        "content": [
            "plain",
            { "text": "placed", "absolutePosition": { "x": 1, "y": 2 }, "bold": true },
            { "stack": [{ "text": "a", "fontFeatures": ["smcp"] }, { "text": "ok", "colour": "red" }] }
        ]
    });
    let err = parse_document(doc).unwrap_err();
    assert_eq!(err.path, "content[2].stack[1].colour");
    assert_eq!(err.message, "unknown field `colour`");
    assert_eq!(
        err.to_string(),
        "content[2].stack[1].colour: unknown field `colour`"
    );

    let doc = serde_json::json!({ "content": [{ "text": "a", "decoration": "wavy" }] });
    let err = parse_document(doc).unwrap_err();
    assert_eq!(err.path, "content[0].decoration");
    assert!(err
        .message
        .starts_with("unknown variant `wavy`, expected one of `underline`"));

    let doc = serde_json::json!({ "content": [{ "text": "a", "qr": "b" }] });
    let err = parse_document(doc).unwrap_err();
    assert_eq!(err.path, "content[0]");
    assert_eq!(
        err.message,
        "a node has one content property, found `text`, `qr`"
    );
}

#[test]
fn valid_documents_parse() {
    let doc = serde_json::json!({
        "info": { "title": "t", "custom": "x" },
        "pageMargins": [40, 60],
        "header": { "text": "h" },
        "footer": { "__cbId": 3 },
        "content": [
            { "columns": [{ "width": "*", "text": "a" }], "columnGap": 10 },
            { "table": { "widths": ["auto", "50%"], "body": [[{ "text": "cell", "verticalAlignment": "middle" }, {}]] }, "layout": "noBorders" },
            { "ul": ["a"], "type": "square" }
        ],
        "images": { "logo": { "url": "https://x/y.png", "headers": { "a": "b" } } }
    });
    parse_document(doc).unwrap();
}

#[test]
fn errors_have_stable_codes() {
    assert_eq!(
        PdfMakeError::UnbreakableOverflow.code(),
        "UNBREAKABLE_OVERFLOW"
    );
    assert_eq!(
        PdfMakeError::VfsFileNotFound("x".into()).code(),
        "FILE_NOT_FOUND"
    );
}
