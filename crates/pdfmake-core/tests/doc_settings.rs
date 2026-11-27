//! The document settings `version`, `subset`, `tagged`, `displayTitle`, `language` and `info`.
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

#[test]
fn version_and_xmp_metadata() {
    let header = |doc: DocumentDefinition| pdf_text(doc)[..8].to_string();
    assert_eq!(header(DocumentDefinition::new()), "%PDF-1.7");
    assert_eq!(header(DocumentDefinition::new().version("1.4")), "%PDF-1.4");
    assert_eq!(
        header(DocumentDefinition::new().version("1.7ext3")),
        "%PDF-1.7"
    );
    assert_eq!(header(DocumentDefinition::new().version("2.0")), "%PDF-1.3");
    // AES-256 encryption needs PDF 1.7.
    let pdf = roboto()
        .render(&DocumentDefinition::new().version("1.4").owner_password("x"))
        .unwrap();
    assert!(pdf.as_bytes().starts_with(b"%PDF-1.7"));

    // XMP metadata for versions other than 1.3, as pdfkit.
    assert!(!pdf_text(DocumentDefinition::new().version("1.3")).contains("/Metadata"));
    let out = pdf_text(
        DocumentDefinition::new()
            .version("1.5")
            .title("A & B")
            .author("Me")
            .info(DocumentInfo {
                title: Some("A & B".into()),
                author: Some("Me".into()),
                creation_date: Some("D:20260102030405Z".into()),
                creator: Some("tool".into()),
                ..Default::default()
            }),
    );
    assert!(out.contains("/Type /Metadata"));
    assert!(out.contains("<xmp:CreateDate>2026-01-02T03:04:05Z</xmp:CreateDate>"));
    assert!(out.contains("<xmp:CreatorTool>tool</xmp:CreatorTool>"));
    assert!(out.contains("<rdf:li xml:lang=\"x-default\">A &amp; B</rdf:li>"));
    assert!(out.contains("<rdf:li>Me</rdf:li>"));
}

#[test]
fn subsets_add_identification_output_intent_and_cid_sets() {
    let doc = |subset: &str| {
        DocumentDefinition::new()
            .version("1.4")
            .subset(subset)
            .content(nodes!["Hello"])
    };
    let a1 = pdf_text(doc("PDF/A-1a"));
    assert!(a1.contains("<pdfaid:part>1</pdfaid:part>"));
    assert!(a1.contains("<pdfaid:conformance>A</pdfaid:conformance>"));
    assert!(a1.contains("/S /GTS_PDFA1"));
    assert!(a1.contains("/OutputIntents ["));
    assert!(a1.contains("/CIDSet"));

    let a2 = pdf_text(doc("PDF/A-2"));
    assert!(a2.contains("<pdfaid:part>2</pdfaid:part>"));
    assert!(a2.contains("<pdfaid:conformance>B</pdfaid:conformance>"));
    assert!(!a2.contains("/CIDSet"));

    let ua = pdf_text(doc("PDF/UA"));
    assert!(ua.contains("<pdfuaid:part>1</pdfuaid:part>"));
    assert!(!ua.contains("/OutputIntents"));
    assert!(ua.contains("/CIDSet"));
}

#[test]
fn tagged_display_title_and_language() {
    let out = pdf_text(
        DocumentDefinition::new()
            .tagged(true)
            .display_title(true)
            .language("en-US")
            .content(nodes!["x"]),
    );
    assert!(out.contains("/Marked true"));
    assert!(out.contains("/Type /StructTreeRoot"));
    assert!(out.contains("/Tabs /S"));
    assert!(out.contains("/DisplayDocTitle true"));
    assert!(out.contains("/Lang (en-US)"));

    let plain = pdf_text(DocumentDefinition::new().content(nodes!["x"]));
    for key in [
        "/MarkInfo",
        "/StructTreeRoot",
        "/Tabs",
        "/ViewerPreferences",
        "/Lang",
    ] {
        assert!(!plain.contains(key), "{key}");
    }
}

#[test]
fn info_keys_are_standardized_and_empty_values_skipped() {
    let doc: DocumentDefinition = serde_json::from_str(
        r#"{ "info": {
            "title": "T", "trapped": "True", "modDate": "D:20260101000000Z",
            "Custom Key": "v", "count": 3, "flag": true, "empty": "", "zero": 0, "no": false,
            "subject": ""
        }, "content": ["x"] }"#,
    )
    .unwrap();
    let out = pdf_text(doc);
    for entry in [
        "/Title (T)",
        "/Trapped (True)",
        "/ModDate (D:20260101000000Z)",
        "/CustomKey (v)",
        "/count 3",
        "/flag true",
    ] {
        assert!(out.contains(entry), "{entry}");
    }
    for key in ["/empty", "/zero", "/no ", "/Subject"] {
        assert!(!out.contains(key), "{key}");
    }
}
