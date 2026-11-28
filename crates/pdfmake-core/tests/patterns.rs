//! Tiling patterns (`patterns`) used as `[name, color]` fills: canvas `color`, text
//! `background`, cell `fillColor` and `overlayPattern`.
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LayoutResult, PageItem};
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

fn doc(json: &str) -> DocumentDefinition {
    serde_json::from_str(json).unwrap()
}

fn pdf_text(doc: DocumentDefinition) -> String {
    let pdf = roboto().render(&doc.compress(false)).unwrap();
    String::from_utf8_lossy(pdf.as_bytes()).into_owned()
}

fn lay_out(doc: &DocumentDefinition) -> LayoutResult {
    let pm = roboto();
    layout_document(doc, pm.fonts(), pm.vfs()).unwrap()
}

const PATTERNS: &str = r#""patterns": {
    "stripes": { "boundingBox": [1, 1, 4, 4], "xStep": 3, "yStep": 3, "pattern": "1 w 0 1 m 4 5 l s" }
}"#;

#[test]
fn pattern_fills_write_one_uncolored_tiling_pattern() {
    let out = pdf_text(doc(&format!(
        r#"{{ {PATTERNS}, "content": [
            {{ "text": "bg", "background": ["stripes", "red"] }},
            {{ "canvas": [{{ "type": "rect", "x": 0, "y": 0, "w": 50, "h": 20, "color": ["stripes", "blue"] }}] }},
            {{ "table": {{ "body": [[{{ "text": "cell", "fillColor": ["stripes", "lime"] }}]] }} }}
        ] }}"#
    )));
    // pdfkit `PDFTilingPattern`: PatternType 1, uncolored, constant spacing without distortion.
    assert_eq!(out.matches("/PatternType 1").count(), 1, "written once");
    assert!(out.contains("/PaintType 2"));
    assert!(out.contains("/TilingType 2"));
    assert!(out.contains("/BBox [1 1 4 4]"));
    assert!(out.contains("/XStep 3"));
    assert!(out.contains("/Matrix [1 0 0 -1 0 841.89]"));
    assert!(out.contains("1 w 0 1 m 4 5 l s"));
    assert!(out.contains("/CsPDeviceRGB [/Pattern /DeviceRGB]"));
    // Each fill sets the pattern color space and its color.
    assert!(
        out.contains("/CsPDeviceRGB cs\n1 0 0 /Tp1 scn"),
        "red background"
    );
    assert!(out.contains("0 0 1 /Tp1 scn"), "blue canvas fill");
    assert!(out.contains("0 1 0 /Tp1 scn"), "green cell fill");
}

#[test]
fn unknown_patterns_fill_with_their_color() {
    let out = pdf_text(doc(
        r#"{ "content": [{ "text": "x", "background": ["nope", "red"] }] }"#,
    ));
    assert!(!out.contains("/PatternType"));
    assert!(out.contains("1 0 0 rg"));
}

#[test]
fn overlays_are_painted_over_the_cell_content() {
    let d = doc(&format!(
        r#"{{ {PATTERNS}, "content": [{{ "table": {{ "body": [[
            {{ "text": "under", "fillColor": "yellow", "overlayPattern": ["stripes", "gray"], "overlayOpacity": 0.4 }}
        ]] }} }}] }}"#
    ));
    let laid = lay_out(&d);
    let items = &laid.pages[0].items;
    let pos = |pred: &dyn Fn(&PageItem) -> bool| items.iter().position(pred).unwrap();
    let fill = pos(&|i| matches!(i, PageItem::Rect(r) if r.pattern.is_none()));
    let text = pos(&|i| matches!(i, PageItem::Text(s) if s.text == "under"));
    let overlay = pos(&|i| matches!(i, PageItem::Rect(r) if r.pattern.is_some()));
    assert!(fill < text && text < overlay);
    let PageItem::Rect(r) = &items[overlay] else {
        unreachable!()
    };
    assert_eq!(r.opacity, 0.4);
    assert_eq!(r.pattern.as_deref(), Some("stripes"));
}

#[test]
fn pattern_colors_round_trip_as_arrays() {
    let spec: ColorSpec = serde_json::from_str(r#"["stripes", "red"]"#).unwrap();
    assert_eq!(
        spec.pattern(),
        Some(("stripes", Color::parse("red").unwrap()))
    );
    assert_eq!(spec.color(), None);
    assert_eq!(
        serde_json::to_string(&spec).unwrap(),
        r#"["stripes","red"]"#
    );
    assert!(serde_json::from_str::<ColorSpec>(r#"["a", "b", "c"]"#).is_err());
}

#[test]
fn builder_patterns() {
    let stripes = PatternDefinition {
        bounding_box: [1.0, 1.0, 4.0, 4.0],
        x_step: 3.0,
        y_step: 3.0,
        pattern: "1 w 0 1 m 4 5 l s".into(),
        ..Default::default()
    };
    let d = DocumentDefinition::new()
        .pattern("stripes", stripes)
        .content([table([Dimension::Fill]).rows([[text("cell")
            .fill_color(ColorSpec::pattern_fill("stripes", "red"))
            .overlay_pattern("stripes", "blue")
            .overlay_opacity(0.5)]])]);
    let out = pdf_text(d);
    assert!(out.contains("1 0 0 /Tp1 scn"));
    assert!(out.contains("0 0 1 /Tp1 scn"));
}
