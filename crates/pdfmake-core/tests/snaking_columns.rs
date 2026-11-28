//! `snakingColumns`: the first column's content flows through the columns, then onto the
//! next page.
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LayoutResult, PositionedSpan};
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

fn lay_out(doc: &DocumentDefinition) -> LayoutResult {
    let pm = roboto();
    layout_document(doc, pm.fonts(), pm.vfs()).unwrap()
}

/// The span with this text and the index of its page.
fn find<'a>(laid: &'a LayoutResult, text: &str) -> (usize, &'a PositionedSpan) {
    laid.pages
        .iter()
        .enumerate()
        .find_map(|(i, p)| p.spans().find(|s| s.text == text).map(|s| (i, s)))
        .unwrap_or_else(|| panic!("no span {text:?}"))
}

fn lines(n: usize) -> Vec<ContentNode> {
    (1..=n).map(|i| format!("Line {i}").into()).collect()
}

#[test]
fn content_fills_the_columns_then_the_next_page() {
    // A4: 515.28 wide inside the margins; two columns of (515.28 - 20) / 2.
    let doc = DocumentDefinition::new().content(nodes![
        "Title",
        columns([stack(lines(130)).into_node(), text("ignored").into_node()])
            .column_gap(20.0)
            .snaking_columns(),
        "After",
    ]);
    let laid = lay_out(&doc);
    assert!(laid
        .pages
        .iter()
        .all(|p| p.spans().all(|s| s.text != "ignored")));

    let (p1, first) = find(&laid, "Line 1");
    let col2_x = 40.0 + (515.28 - 20.0) / 2.0 + 20.0;
    // The second column starts where the columns start, not at the top of the page.
    let second_col: Vec<_> = laid.pages[0]
        .spans()
        .filter(|s| (s.x - col2_x).abs() < 0.5)
        .collect();
    assert!(!second_col.is_empty());
    assert!((second_col[0].y_baseline - first.y_baseline).abs() < 0.01);
    assert_eq!(p1, 0);

    // Then the first column of the next page, at its top.
    let (p, last) = find(&laid, "Line 130");
    assert_eq!(p, 1);
    assert!((last.x - 40.0).abs() < 0.01);
    // The flow continues below the lowest column of that page.
    let (pa, after) = find(&laid, "After");
    assert_eq!(pa, 1);
    assert!(after.y_baseline > last.y_baseline);
    assert!((after.x - 40.0).abs() < 0.01);
}

#[test]
fn text_reflows_in_a_wider_column() {
    let long = "word ".repeat(1200);
    let doc = DocumentDefinition::new().content(nodes![
        columns([
            text(long).width(100.0).into_node(),
            text("").width(Dimension::Fill).into_node(),
        ])
        .snaking_columns(),
        "After",
    ]);
    let laid = lay_out(&doc);
    let page = &laid.pages[0];
    let widest = |left: f32, right: f32| {
        page.spans()
            .filter(|s| s.x >= left && s.x < right && s.text.starts_with("word"))
            .map(|s| s.width)
            .fold(0.0f32, f32::max)
    };
    assert!(widest(40.0, 139.0) <= 100.5);
    assert!(widest(139.0, 600.0) > 300.0, "lines fill the wide column");
}

#[test]
fn unbreakable_blocks_move_to_the_next_column() {
    let card = |i: usize| {
        stack(vec![
            text(format!("Card {i}")).font_size(14.0).into_node(),
            text("body").into_node(),
        ])
        .margin_bottom(10.0)
        .unbreakable()
        .into_node()
    };
    let doc = DocumentDefinition::new().content(nodes![columns([
        stack((1..=30).map(card).collect::<Vec<_>>()).into_node(),
        text("").into_node(),
    ])
    .snaking_columns()]);
    let laid = lay_out(&doc);
    for i in 1..=30 {
        let (p, title) = find(&laid, &format!("Card {i}"));
        let body = laid.pages[p]
            .spans()
            .filter(|s| s.text == "body" && (s.x - title.x).abs() < 0.01)
            .any(|s| s.y_baseline > title.y_baseline && s.y_baseline - title.y_baseline < 30.0);
        assert!(body, "card {i} is split");
    }
    assert_eq!(laid.pages.len(), 1);
}
