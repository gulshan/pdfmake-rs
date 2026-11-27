//! `absolutePosition` and `relativePosition`.
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LaidOutPage, LayoutResult, PositionedSpan};
use pdfmake_core::PdfMake;

fn lay_out(doc: &DocumentDefinition) -> LayoutResult {
    let pm = PdfMake::new();
    layout_document(doc, pm.fonts(), pm.vfs()).unwrap()
}

fn json(src: &str) -> DocumentDefinition {
    serde_json::from_str(src).unwrap()
}

fn span<'p>(page: &'p LaidOutPage, text: &str) -> &'p PositionedSpan {
    page.spans()
        .find(|s| s.text == text)
        .unwrap_or_else(|| panic!("no span {text:?}"))
}

/// Top of the span's line.
fn top(s: &PositionedSpan) -> f32 {
    s.y_baseline - s.ascender
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn absolute_nodes_are_placed_on_the_page_and_take_no_space() {
    let laid = lay_out(&json(
        r#"{ "pageMargins": 40, "content": [
            "one",
            { "text": "abs", "absolutePosition": { "x": 300, "y": 200 }, "margin": 30 },
            { "text": "y-only", "absolutePosition": { "y": 250 } },
            "two"
        ] }"#,
    ));
    let page = &laid.pages[0];
    let (one, two) = (span(page, "one"), span(page, "two"));
    assert!(
        close(top(two), top(one) + one.height),
        "two follows one directly"
    );
    let abs = span(page, "abs");
    assert!(
        close(abs.x, 300.0) && close(top(abs), 200.0),
        "margins are ignored"
    );
    let y_only = span(page, "y-only");
    assert!(
        close(y_only.x, 0.0) && close(top(y_only), 250.0),
        "a missing x is 0"
    );
}

#[test]
fn absolute_width_ends_at_the_right_page_margin() {
    let laid = lay_out(&json(
        r#"{ "pageSize": "A4", "pageMargins": [40, 40, 60, 40], "content": [
            { "text": "right", "alignment": "right", "absolutePosition": { "x": 100, "y": 100 } }
        ] }"#,
    ));
    let s = span(&laid.pages[0], "right");
    assert!(close(s.x + s.width, 595.28 - 60.0), "{} {}", s.x, s.width);
}

#[test]
fn relative_nodes_are_offset_from_the_flow_and_take_no_space() {
    let laid = lay_out(&json(
        r#"{ "pageMargins": 40, "content": [
            "one",
            { "text": "rel", "relativePosition": { "x": 20, "y": 5 }, "margin": [50, 50, 0, 0] },
            "two",
            { "columns": [
                ["a", { "text": "moved", "relativePosition": { "x": 10, "y": -3 } }],
                ["b"]
            ] },
            "three"
        ] }"#,
    ));
    let page = &laid.pages[0];
    let (one, two, rel) = (span(page, "one"), span(page, "two"), span(page, "rel"));
    assert!(close(top(two), top(one) + one.height));
    assert!(close(rel.x, 60.0) && close(top(rel), top(two) + 5.0));
    let (a, moved, three) = (span(page, "a"), span(page, "moved"), span(page, "three"));
    assert!(close(moved.x, a.x + 10.0) && close(top(moved), top(a) + a.height - 3.0));
    assert!(
        close(top(three), top(a) + a.height),
        "the columns are one line high"
    );
}

#[test]
fn absolute_media_stays_where_placed_even_when_it_does_not_fit() {
    let doc = |position: bool| {
        let code = qr("positioned").qr_fit(80.0);
        let code = if position {
            code.absolute_position(40.0, 800.0)
        } else {
            code.margin_top(700.0)
        };
        DocumentDefinition::new().content(nodes![code])
    };
    // In the flow, the code moves to the next page; positioned, it stays on the first one.
    assert_eq!(lay_out(&doc(false)).pages.len(), 2);
    let laid = lay_out(&doc(true));
    assert_eq!(laid.pages.len(), 1);
    assert!(laid.pages[0].vectors().count() > 1);
}

#[test]
fn absolute_text_flows_to_the_next_page_and_the_flow_continues_on_the_first() {
    let long = "words ".repeat(400);
    let laid = lay_out(&DocumentDefinition::new().content(nodes![
        text(long).absolute_position(300.0, 700.0),
        text("after"),
    ]));
    assert_eq!(laid.pages.len(), 2);
    assert!(laid.pages[0].spans().any(|s| s.text == "after"));
    assert!(laid.pages[1].spans().any(|s| s.text.contains("words")));
    assert!(!laid.pages[1].spans().any(|s| s.text == "after"));
}

#[test]
fn absolute_nodes_in_headers_use_page_coordinates() {
    let laid = lay_out(&json(
        r#"{ "pageMargins": [40, 80, 40, 60],
            "header": { "text": "h", "absolutePosition": { "x": 400, "y": 25 } },
            "footer": { "text": "f", "absolutePosition": { "x": 10, "y": 800 } },
            "content": ["body"] }"#,
    ));
    let page = &laid.pages[0];
    let (h, f) = (span(page, "h"), span(page, "f"));
    assert!(close(h.x, 400.0) && close(top(h), 25.0));
    assert!(close(f.x, 10.0) && close(top(f), 800.0));
}

#[test]
fn builder_matches_json() {
    let built = DocumentDefinition::new().content(nodes![
        text("a").absolute_position(100.0, 120.0),
        text("b").relative_position(5.0, 6.0),
    ]);
    let parsed = json(
        r#"{ "content": [
            { "text": "a", "absolutePosition": { "x": 100, "y": 120 } },
            { "text": "b", "relativePosition": { "x": 5, "y": 6 } }
        ] }"#,
    );
    let place = |laid: LayoutResult| {
        laid.pages[0]
            .spans()
            .map(|s| (s.text.clone(), s.x, s.y_baseline))
            .collect::<Vec<_>>()
    };
    assert_eq!(place(lay_out(&built)), place(lay_out(&parsed)));
}
