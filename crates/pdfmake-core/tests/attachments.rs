//! Embedded files (`files`), `attachment` nodes and `linkToFile` on images.
use pdfmake_core::build::*;
use pdfmake_core::layout::layout_document;
use pdfmake_core::PdfMake;

const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

fn pdf_text(doc: &DocumentDefinition) -> String {
    let pdf = PdfMake::new().render(doc).unwrap();
    String::from_utf8_lossy(pdf.as_bytes()).into_owned()
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

fn doc() -> DocumentDefinition {
    DocumentDefinition::new()
        .compress(false)
        .file(
            "notes.txt",
            FileSpec::bytes("Embedded notes", "text/plain").description("Plain notes"),
        )
        .file(
            "hidden",
            FileSpec::bytes("x", "").name("hidden.bin").hidden(true),
        )
        .attachment(
            "report",
            FileSpec::bytes("a,b\n1,2\n", "text/csv")
                .name("report.csv")
                .relationship("Data"),
        )
        .content(nodes![
            attachment("report"),
            attachment("report").icon("Paperclip"),
            attachment(FileSpec::bytes("inline", "").name("inline.txt"))
                .width(20.0)
                .height(20.0),
            image(PNG).width(30.0).link_to_file("report"),
        ])
}

#[test]
fn files_and_annotations_are_written_like_pdfkit() {
    let pdf = pdf_text(&doc());
    // A stream per distinct file (the two uses of "report" share one), a Filespec per use.
    assert_eq!(count(&pdf, "/Type /EmbeddedFile"), 4);
    assert_eq!(count(&pdf, "/Type /Filespec"), 6);
    assert!(pdf.contains("/Subtype /text#2Fcsv"));
    assert!(pdf.contains("/CheckSum ("));
    assert!(pdf.contains("/AFRelationship /Data"));
    // Visible files only in the name tree; every Filespec in AF.
    assert!(pdf.contains("/EmbeddedFiles"));
    assert!(pdf.contains("(notes.txt)") && !pdf.contains("/Names [(hidden.bin)"));
    let af = pdf
        .split("/AF [")
        .nth(1)
        .unwrap()
        .split(']')
        .next()
        .unwrap();
    assert_eq!(count(af, " R"), 6);
    // Annotations: three icons and the image link, without border, black.
    assert_eq!(count(&pdf, "/Subtype /FileAttachment"), 4);
    assert!(pdf.contains("/Name /Paperclip"));
    assert_eq!(count(&pdf, "/Subtype /Form"), 1);
    assert_eq!(count(&pdf, "/C [0 0 0]"), 4);
}

#[test]
fn attachment_nodes_take_space_like_pdfmake() {
    let pm = PdfMake::new();
    let laid = layout_document(&doc(), pm.fonts(), pm.vfs()).unwrap();
    let rects: Vec<[f32; 4]> = laid.pages[0].attachments().map(|a| a.rect).collect();
    assert_eq!(rects[0], [40.0, 40.0, 7.0, 18.0]);
    assert_eq!(rects[1], [40.0, 58.0, 7.0, 18.0]);
    assert_eq!(rects[2], [40.0, 76.0, 20.0, 20.0]);
    assert_eq!(rects[3][1], 96.0);
}

#[test]
fn builder_matches_json() {
    let json: DocumentDefinition = serde_json::from_str(
        r#"{ "files": { "a": { "src": "data:text/plain;base64,YQ==" } },
             "attachments": { "r": { "src": "data:;base64,cg==", "name": "r.bin" } },
             "content": [{ "attachment": "r", "icon": "Tag" }] }"#,
    )
    .unwrap();
    let built = DocumentDefinition::new()
        .file("a", FileSpec::new("data:text/plain;base64,YQ=="))
        .attachment("r", FileSpec::new("data:;base64,cg==").name("r.bin"))
        .content(nodes![attachment("r").icon("Tag")]);
    let pm = PdfMake::new();
    assert_eq!(
        PdfMake::new().render(&json).unwrap().as_bytes(),
        pm.render(&built).unwrap().as_bytes()
    );
}

#[test]
fn missing_files_are_errors() {
    let missing_name = DocumentDefinition::new().content(nodes![attachment("nope")]);
    let err = PdfMake::new().render(&missing_name).unwrap_err();
    assert!(err.to_string().contains("No attachment: nope"), "{err}");

    let missing_file = DocumentDefinition::new().file("x", FileSpec::new("not-in-vfs.txt"));
    let err = PdfMake::new().render(&missing_file).unwrap_err();
    assert_eq!(err.code(), "FILE_NOT_FOUND");

    let mut pm = PdfMake::new();
    pm.add_vfs_file("in-vfs.txt", b"hello".to_vec());
    let from_vfs = DocumentDefinition::new().file("x", FileSpec::new("in-vfs.txt"));
    assert!(pm.render(&from_vfs).is_ok());
}
