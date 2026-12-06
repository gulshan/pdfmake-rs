//! The Rust builder API: same layout as the equivalent JSON, closures, typed values.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, layout_document_with, LayoutOptions};
use pdfmake_core::{FontFiles, NoopCallbackResolver, PdfMake};

fn layout_debug(doc: &DocumentDefinition) -> String {
    let pm = PdfMake::new();
    let laid_out = layout_document(doc, pm.fonts(), pm.vfs()).unwrap();
    format!("{:?}", laid_out.pages)
}

fn page_texts(doc: &DocumentDefinition) -> Vec<Vec<String>> {
    let pm = PdfMake::new();
    let laid_out = layout_document(doc, pm.fonts(), pm.vfs()).unwrap();
    laid_out
        .pages
        .iter()
        .map(|p| p.spans().map(|s| s.text.clone()).collect())
        .collect()
}

#[test]
fn builder_lays_out_like_the_same_json() {
    let json: DocumentDefinition = serde_json::from_str(
        r##"{
            "pageSize": "A5",
            "pageMargins": [30, 40, 30, 40],
            "defaultStyle": { "fontSize": 10, "color": "#333333" },
            "styles": { "h": { "fontSize": 16, "bold": true, "marginBottom": 6 } },
            "content": [
                { "text": "Title", "style": "h", "id": "top" },
                { "columns": [
                    { "stack": ["left", { "text": "under", "decoration": "underline" }], "width": "auto" },
                    { "text": ["a ", { "text": "b", "bold": true, "color": "red" }, " c"], "alignment": "right" }
                ], "columnGap": 8 },
                { "ul": ["one", { "text": "two", "listType": "square" }], "type": "circle", "markerColor": "blue" },
                { "ol": ["x", "y"], "type": "upper-roman", "start": 3 },
                { "table": {
                    "headerRows": 1,
                    "widths": ["auto", "*", "30%"],
                    "body": [
                        [{ "text": "A", "bold": true }, { "text": "B", "bold": true }, { "text": "C", "bold": true }],
                        ["1", { "text": "2", "fillColor": "#eeeeee" }, { "text": "3", "alignment": "right" }]
                    ]
                  }, "layout": "lightHorizontalLines", "marginTop": 10 },
                { "canvas": [
                    { "type": "rect", "x": 0, "y": 0, "w": 100, "h": 20, "r": 4, "color": "#dddddd" },
                    { "type": "line", "x1": 0, "y1": 25, "x2": 100, "y2": 25, "lineWidth": 2, "dash": { "length": 3, "space": 2 }, "lineCap": "round" },
                    { "type": "ellipse", "x": 50, "y": 50, "r1": 20, "r2": 10, "linearGradient": ["red", "blue"] }
                ] },
                { "text": "back to top", "linkToDestination": "top", "margin": [0, 8, 0, 0] }
            ]
        }"##,
    )
    .unwrap();

    let built = DocumentDefinition::new()
        .page_size("A5")
        .page_margins([30.0, 40.0, 30.0, 40.0])
        .default_style(Style::new().font_size(10.0).color(Color::hex(0x333333)))
        .style("h", Style::new().font_size(16.0).bold().margin_bottom(6.0))
        .content(nodes![
            text("Title").style("h").id("top"),
            columns(nodes![
                stack(nodes!["left", text("under").underline()]).width(Dimension::Auto),
                text(nodes!["a ", text("b").bold().color("red"), " c"]).right(),
            ])
            .column_gap(8.0),
            ul(nodes!["one", text("two").list_type(ListType::Square)])
                .list_type(ListType::Circle)
                .marker_color("blue"),
            ol(["x", "y"]).list_type(ListType::UpperRoman).start(3),
            table([Dimension::Auto, Dimension::Fill, Dimension::percent(30.0)])
                .header_row(["A", "B", "C"].map(|h| text(h).bold()))
                .row(nodes![
                    "1",
                    text("2").fill_color("#eeeeee"),
                    text("3").right()
                ])
                .layout(TableLayoutSpec::light_horizontal_lines())
                .margin_top(10.0),
            canvas([
                CanvasVector::rect(0.0, 0.0, 100.0, 20.0)
                    .radius(4.0)
                    .color("#dddddd"),
                CanvasVector::line(0.0, 25.0, 100.0, 25.0)
                    .line_width(2.0)
                    .dash(3.0, 2.0)
                    .line_cap(LineCap::Round),
                CanvasVector::ellipse(50.0, 50.0, 20.0, 10.0).linear_gradient(["red", "blue"]),
            ]),
            text("back to top")
                .link_to_destination("top")
                .margin([0.0, 8.0, 0.0, 0.0]),
        ]);

    assert_eq!(layout_debug(&built), layout_debug(&json));
}

#[test]
fn footer_closure_gets_page_numbers() {
    let doc = DocumentDefinition::new()
        .footer_fn(|p| text(format!("Page {} of {}", p.current_page, p.page_count)))
        .header_fn(|p| (p.current_page > 1).then(|| text("continued")))
        .content(nodes![text("first").page_break_after(), "second"]);
    let pages = page_texts(&doc);
    assert_eq!(pages.len(), 2);
    assert!(pages[0].contains(&"Page 1 of 2".to_string()));
    assert!(!pages[0].contains(&"continued".to_string()));
    assert!(pages[1].contains(&"Page 2 of 2".to_string()));
    assert!(pages[1].contains(&"continued".to_string()));
}

#[test]
fn background_closure_and_static_header() {
    let doc = DocumentDefinition::new()
        .header("fixed header")
        .background_fn(|p| format!("bg {}", p.current_page))
        .content(["body"]);
    let pages = page_texts(&doc);
    assert!(pages[0].contains(&"fixed header".to_string()));
    assert!(pages[0].contains(&"bg 1".to_string()));
}

#[test]
fn page_break_before_closure() {
    let doc = DocumentDefinition::new()
        .page_break_before_fn(|ctx| ctx.current().id.as_deref() == Some("chapter-2"))
        .content(nodes![
            text("chapter 1").id("chapter-1"),
            text("chapter 2").id("chapter-2")
        ]);
    let pages = page_texts(&doc);
    assert_eq!(
        pages,
        [vec!["chapter 1".to_string()], vec!["chapter 2".to_string()]]
    );
}

#[test]
fn table_layout_closures() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let layout = InlineTableLayout::new()
        .h_line_width(LayoutNumber::func(move |i, _, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            if i == 1 {
                2.0
            } else {
                0.0
            }
        }))
        .v_line_width(0.0)
        .h_line_color(LayoutColor::func(|_, _, _| Some(Color::rgb(255, 0, 0))))
        .fill_color(LayoutColor::func(|row, _, _| {
            (row % 2 == 0).then_some(Color::hex(0xeeeeee))
        }));
    let doc = DocumentDefinition::new().content([table([Dimension::Fill])
        .header_row(["head"])
        .rows([["a"], ["b"]])
        .heights_fn(|row, _| if row == 2 { 40.0 } else { 0.0 })
        .layout(layout)]);
    let pm = PdfMake::new();
    let laid_out = layout_document_with(
        &doc,
        pm.fonts(),
        pm.vfs(),
        &LayoutOptions {
            callbacks: &NoopCallbackResolver,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(calls.load(Ordering::Relaxed) > 0);
    let page = &laid_out.pages[0];
    let lines: Vec<_> = page.lines().collect();
    assert!(!lines.is_empty());
    assert!(lines
        .iter()
        .all(|l| l.width == 2.0 && l.color == Color::rgb(255, 0, 0)));
    let mut fills: Vec<_> = page.rects().collect();
    fills.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(fills.len(), 2, "rows 0 and 2 are filled");
    // Row 2 has a minimum height of 40 from `heights_fn`.
    assert!(
        fills[0].height < 30.0 && fills[1].height >= 40.0,
        "{fills:?}"
    );
}

#[test]
fn font_family_from_bytes() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/pdfmake-rs/src/fonts/Roboto"
    );
    let read = |name: &str| std::fs::read(format!("{dir}/{name}")).unwrap();
    let mut pm = PdfMake::new();
    pm.add_font_family(
        "Roboto",
        FontFiles::new(read("Roboto-Regular.ttf")).bold(read("Roboto-Medium.ttf")),
    );
    let doc = DocumentDefinition::new().content(nodes!["regular", text("bold").bold()]);
    let pdf = pm.render(&doc).unwrap();
    assert_eq!(pdf.page_count(), 1);
    let bytes = String::from_utf8_lossy(pdf.as_bytes()).into_owned();
    assert!(bytes.contains("Roboto-Regular") || bytes.contains("Roboto"));
    assert!(bytes.contains("Roboto-Medium"));
}

#[test]
fn json_node_kind_from_content_key() {
    let kind = |json: &str| serde_json::from_str::<ContentObject>(json).unwrap().kind;
    assert!(matches!(kind(r#"{ "stack": [] }"#), NodeKind::Stack(_)));
    assert!(matches!(kind(r#"{ "ol": [] }"#), NodeKind::List(l) if l.ordered));
    assert!(matches!(kind(r#"{ "svg": "<svg/>" }"#), NodeKind::Image(_)));
    assert!(matches!(
        kind(r#"{ "text": "t", "pageReference": "a" }"#),
        NodeKind::PageReference(_)
    ));
    assert!(matches!(
        kind(r#"{ "text": "t", "textReference": "a" }"#),
        NodeKind::TextReference(_)
    ));
    assert!(matches!(kind(r#"{ "margin": 5 }"#), NodeKind::Empty));
}

#[test]
fn json_node_round_trips() {
    let json = r#"{ "ol": ["a"], "start": 3, "markerColor": "red", "background": ["stripes", "blue"], "colSpan": 2 }"#;
    let obj: ContentObject = serde_json::from_str(json).unwrap();
    let back: ContentObject = serde_json::from_value(serde_json::to_value(&obj).unwrap()).unwrap();
    let NodeKind::List(list) = &back.kind else {
        panic!("expected a list, got {:?}", back.kind);
    };
    assert!(list.ordered);
    assert_eq!(list.start, Some(3));
    assert!(back.props.inline.marker_color.is_some());
    assert_eq!(
        back.props.inline.background,
        Some(ColorSpec::pattern_fill("stripes", "blue"))
    );
    assert_eq!(back.props.cell.col_span, Some(2));
}

#[test]
fn json_keywords_parse_into_typed_values() {
    let obj: ContentObject = serde_json::from_str(
        r##"{ "ul": ["x"], "color": "#nope", "decoration": "overline", "width": "35%", "type": "lower-alpha" }"##,
    )
    .unwrap();
    // A `#` string that is not a color is kept (and ignored, as in pdfmake).
    assert_eq!(obj.props.inline.color, Some(ColorSpec::Raw("#nope".into())));
    assert_eq!(obj.props.inline.decoration, Some(Decoration::Overline));
    assert_eq!(obj.props.width, Some(Dimension::Percent(35.0)));
    let NodeKind::List(list) = &obj.kind else {
        panic!("expected a list, got {:?}", obj.kind);
    };
    assert_eq!(list.list_type, Some(ListType::LowerAlpha));

    let widths: Vec<Dimension> = serde_json::from_str(r#"[10, "auto", "*", "12.5%"]"#).unwrap();
    assert_eq!(
        widths,
        [
            Dimension::Fixed(10.0),
            Dimension::Auto,
            Dimension::Fill,
            Dimension::Percent(12.5)
        ]
    );
    assert_eq!(ColorSpec::from("#abc").color(), Some(Color::hex(0xaabbcc)));
    assert_eq!(ColorSpec::from("Red").color(), Some(Color::rgb(255, 0, 0)));
    assert_eq!(Color::hex(0x0a0b0c).to_hex(), "#0a0b0c");
}

/// Documents are checked strictly: whatever the TypeScript types reject is an error.
#[test]
fn json_rejects_invalid_documents() {
    let err = |json: &str| match serde_json::from_str::<DocumentDefinition>(json) {
        Ok(_) => panic!("accepted {json}"),
        Err(e) => e.to_string(),
    };
    let cases = [
        (
            r#"{ "content": [], "pageSze": "A4" }"#,
            "unknown field `pageSze`",
        ),
        (
            r#"{ "content": { "text": "a", "fontSze": 3 } }"#,
            "unknown field `fontSze`",
        ),
        (
            r#"{ "content": { "text": "a", "stack": [] } }"#,
            "found `stack`, `text`",
        ),
        (
            r#"{ "content": { "text": "a", "fit": [1, 2] } }"#,
            "`fit` applies to",
        ),
        (
            r#"{ "content": { "text": "a", "decoration": "wavy" } }"#,
            "unknown variant `wavy`",
        ),
        (
            r#"{ "content": { "text": "a", "width": "star" } }"#,
            "invalid value: string \"star\"",
        ),
        (
            r#"{ "content": { "text": "a", "margin": [1, 2, 3] } }"#,
            "invalid length 3",
        ),
        (
            r#"{ "content": [], "styles": { "h": { "bolt": true } } }"#,
            "unknown field `bolt`",
        ),
        (
            r#"{ "content": [], "footer": { "text": "a", "fontSze": 3 } }"#,
            "unknown field `fontSze`",
        ),
        (
            r#"{ "content": { "canvas": [{ "type": "star" }] } }"#,
            "unknown variant `star`",
        ),
        (
            r#"{ "content": { "text": "a", "color": "grren" } }"#,
            "unknown color `grren`",
        ),
        (
            r#"{ "content": { "text": "a", "color": "Red" } }"#,
            "unknown color `Red`",
        ),
        (
            r#"{ "content": { "text": "a", "background": "nope" } }"#,
            "background: unknown color `nope`",
        ),
        (
            r#"{ "content": { "text": "a", "background": ["dots", "nope"] } }"#,
            "background: unknown color `nope`",
        ),
        (
            r#"{ "content": { "table": { "body": [["a"]] }, "layout": { "fillColor": "nope" } } }"#,
            "unknown color `nope`",
        ),
        (
            r#"{ "content": { "canvas": [{ "type": "rect", "x": 0, "y": 0, "w": 1, "h": 1, "color": "nope" }] } }"#,
            "unknown color `nope`",
        ),
        (
            r#"{ "content": { "canvas": [{ "type": "rect", "x": 0, "y": 0, "w": 1, "h": 1, "linearGradient": ["red", "nope"] }] } }"#,
            "unknown color `nope`",
        ),
        (
            r#"{ "content": [], "styles": { "h": { "fillColor": ["dots", "nope"] } } }"#,
            "unknown color `nope`",
        ),
    ];
    for (json, expected) in cases {
        let message = err(json);
        assert!(message.contains(expected), "{json}: {message}");
    }
    // Colors as the TypeScript type allows them.
    serde_json::from_str::<ContentObject>(
        r##"{ "text": "a", "color": "darkslategray", "background": ["dots", "#fe0"], "decorationColor": "#00ff7f" }"##,
    )
    .unwrap();
    // Text with a reference (its placeholder) is one node.
    serde_json::from_str::<ContentObject>(r#"{ "text": "00", "pageReference": "x" }"#).unwrap();
    // Callbacks from the TypeScript bridge.
    let doc: DocumentDefinition =
        serde_json::from_str(r#"{ "content": [], "footer": { "__cbId": 1 } }"#).unwrap();
    assert!(matches!(doc.footer, Some(DynamicContent::Callback(_))));
}

#[test]
fn closures_are_not_serialized() {
    let doc = DocumentDefinition::new().footer_fn(|_| "x").content(["a"]);
    assert!(serde_json::to_string(&doc).is_err());
    let doc = DocumentDefinition::new().footer("x").content(["a"]);
    let json = serde_json::to_string(&doc).unwrap();
    let back: DocumentDefinition = serde_json::from_str(&json).unwrap();
    assert_eq!(layout_debug(&back), layout_debug(&doc));
}

#[test]
fn column_alignments_apply_to_cells_without_their_own() {
    let json: DocumentDefinition = serde_json::from_str(
        r#"{ "content": [{ "table": {
            "headerRows": 1,
            "widths": ["*", 80, 80],
            "body": [
                [{ "text": "Item", "bold": true }, { "text": "Qty", "bold": true, "alignment": "right" }, { "text": "Note", "bold": true, "alignment": "left" }],
                ["a", { "text": "1", "alignment": "right" }, { "text": "x", "alignment": "center" }],
                ["b", { "text": 22, "alignment": "right" }, { "stack": ["y", "z"], "alignment": "center" }]
            ]
        } }] }"#,
    )
    .unwrap();
    let built = DocumentDefinition::new().content([table([
        Dimension::Fill,
        Dimension::Fixed(80.0),
        Dimension::Fixed(80.0),
    ])
    // The header's own `left` wins over the column's `center`.
    .header_row(nodes![
        text("Item").bold(),
        text("Qty").bold(),
        text("Note").bold().left()
    ])
    .row(nodes!["a", "1", "x"])
    .row(nodes!["b", 22, nodes!["y", "z"]])
    .column_alignments([Alignment::Left, Alignment::Right, Alignment::Center])]);
    assert_eq!(layout_debug(&built), layout_debug(&json));
}

#[test]
fn column_alignments_in_json_sit_below_cell_styles() {
    // Cell alignment from a named style wins over the column; spans start in their column.
    let with_columns: DocumentDefinition = serde_json::from_str(
        r#"{
            "styles": { "c": { "alignment": "center" } },
            "content": [{ "table": {
                "widths": [100, 100],
                "columnAlignments": ["right", null],
                "body": [
                    ["r", "default"],
                    [{ "text": "styled", "style": "c" }, { "text": "own", "alignment": "right" }],
                    [{ "text": "span", "colSpan": 2 }, {}]
                ]
            } }]
        }"#,
    )
    .unwrap();
    let per_cell: DocumentDefinition = serde_json::from_str(
        r#"{
            "styles": { "c": { "alignment": "center" } },
            "content": [{ "table": {
                "widths": [100, 100],
                "body": [
                    [{ "text": "r", "alignment": "right" }, "default"],
                    [{ "text": "styled", "style": "c" }, { "text": "own", "alignment": "right" }],
                    [{ "text": "span", "colSpan": 2, "alignment": "right" }, {}]
                ]
            } }]
        }"#,
    )
    .unwrap();
    assert_eq!(layout_debug(&with_columns), layout_debug(&per_cell));
    let texts = page_texts(&with_columns);
    assert!(texts[0].contains(&"styled".to_string()));
}
