use pdfmake_core::model::unknown_properties;
use pdfmake_core::PdfMakeError;

#[test]
fn reports_paths_of_unknown_properties() {
    let doc = serde_json::json!({
        "pageSize": "A4",
        "watermark": "draft",
        "styles": { "header": { "fontSize": 18, "fontSze": 12 } },
        "content": [
            "plain",
            { "text": "linked", "linkToFile": "notes.txt", "bold": true },
            { "stack": [{ "qr": "data" }, { "text": "ok", "colour": "red" }] },
            { "table": { "body": [[{ "text": "cell", "verticalAlignment": "middle" }]] } },
            { "ul": ["a"], "type": "square" }
        ]
    });
    assert_eq!(
        unknown_properties(doc).unwrap(),
        // serde_json objects iterate in key order
        [
            "content[1].linkToFile",
            "content[2].stack[0].qr",
            "content[2].stack[1].colour",
            "content[3].table.body[0][0].verticalAlignment",
            "styles.header.fontSze",
            "watermark",
        ]
    );
}

#[test]
fn known_documents_have_no_unknown_properties() {
    let doc = serde_json::json!({
        "info": { "title": "t" },
        "pageMargins": [40, 60],
        "header": { "text": "h" },
        "content": [{ "columns": [{ "width": "*", "text": "a" }], "columnGap": 10 }],
        "images": { "logo": { "url": "https://x/y.png", "headers": { "a": "b" } } }
    });
    assert!(unknown_properties(doc).unwrap().is_empty());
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
