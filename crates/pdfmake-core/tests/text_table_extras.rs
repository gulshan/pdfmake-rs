//! `sup`/`sub`, `noWrap`, hard wraps, `wordBreak`, preserved spaces, `leadingIndent`, text
//! opacity, decoration styles, cell `verticalAlignment`, `tableAlignment`, table line styles
//! and watermarks.
use pdfmake_core::build::*;
use pdfmake_core::layout::{layout_document, LaidOutPage, LayoutResult};
use pdfmake_core::PdfMake;

fn lay_out(doc: &DocumentDefinition) -> LayoutResult {
    let pm = PdfMake::new();
    layout_document(doc, pm.fonts(), pm.vfs()).unwrap()
}

fn json(src: &str) -> DocumentDefinition {
    serde_json::from_str(src).unwrap()
}

fn texts(page: &LaidOutPage) -> Vec<&str> {
    page.spans().map(|s| s.text.as_str()).collect()
}

#[test]
fn sup_and_sub_are_smaller_and_shifted() {
    let doc = DocumentDefinition::new().content(nodes![text(nodes![
        "x",
        text("2").sup(),
        text("i").sub()
    ])]);
    let laid = lay_out(&doc);
    let spans: Vec<_> = laid.pages[0].spans().collect();
    assert_eq!(spans[0].baseline_shift, 0.0);
    let (sup, sub) = (spans[1], spans[2]);
    assert!((sup.font_size - 12.0 * 0.58).abs() < 1e-4);
    assert!((sup.baseline_shift + sup.font_size * 0.75).abs() < 1e-4);
    assert!((sub.baseline_shift - sub.font_size * 0.35).abs() < 1e-4);
    // Same line: the shift is applied when drawing, not to the line's baseline.
    assert_eq!(sup.y_baseline, spans[0].y_baseline);
}

#[test]
fn long_words_are_hard_wrapped_unless_no_wrap() {
    let word = "Pneumonoultramicroscopicsilicovolcanoconiosis";
    let narrow = |node: Node| {
        DocumentDefinition::new().content(nodes![columns(nodes![node.width(80.0), text("x")])])
    };
    let wrapped = lay_out(&narrow(text(word)));
    let pieces = texts(&wrapped.pages[0]);
    assert!(pieces.len() > 3, "{pieces:?}");
    assert_eq!(pieces[..pieces.len() - 1].concat(), word);
    assert!(wrapped.pages[0].spans().all(|s| s.width <= 80.0 + 0.01));

    let kept = lay_out(&narrow(text(word).no_wrap()));
    assert_eq!(texts(&kept.pages[0]), [word, "x"]);
}

#[test]
fn break_all_breaks_between_characters() {
    let doc = |n: Node| DocumentDefinition::new().content(nodes![columns(nodes![n.width(60.0)])]);
    let normal = lay_out(&doc(text("aaa bbbbbbbbb cc")));
    let all = lay_out(&doc(
        text("aaa bbbbbbbbb cc").word_break(WordBreak::BreakAll)
    ));
    let first = |r: &LayoutResult| r.pages[0].spans().next().unwrap().text.clone();
    assert_eq!(first(&normal), "aaa");
    assert!(first(&all).starts_with("aaa b"), "{}", first(&all));
}

#[test]
fn preserved_spaces_and_leading_indent_move_text() {
    let x = |n: Node| {
        lay_out(&DocumentDefinition::new().content(nodes![n])).pages[0]
            .spans()
            .next()
            .unwrap()
            .x
    };
    let left = x(text("text"));
    // The span includes the spaces: preserved, they are drawn from the left edge; cut, the
    // span starts left of it so the text lines up.
    assert_eq!(x(text("   text").preserve_leading_spaces()), left);
    assert!(x(text("   text")) < left - 5.0);
    assert!((x(text("text").leading_indent(30.0)) - left - 30.0).abs() < 1e-3);
    // Right aligned: preserved trailing spaces push the text left.
    assert!(
        x(text("text   ").right().preserve_trailing_spaces()) < x(text("text   ").right()) - 5.0
    );
}

#[test]
fn opacity_and_decoration_style_reach_spans() {
    let doc = json(
        r#"{ "styles": { "s": { "opacity": 0.4, "decorationStyle": "wavy" } },
             "content": [{ "text": "a", "style": "s", "decoration": "underline",
                           "decorationColor": "red", "decorationThickness": 2 }] }"#,
    );
    let laid = lay_out(&doc);
    let span = laid.pages[0].spans().next().unwrap();
    assert_eq!(span.opacity, 0.4);
    assert_eq!(span.decoration_style, DecorationStyle::Wavy);
    assert_eq!(span.decoration_color, Color::rgb(255, 0, 0));
    assert_eq!(span.decoration_thickness, Some(2.0));
    let pdf = PdfMake::new().render(&doc).unwrap();
    assert_eq!(pdf.page_count(), 1);
}

#[test]
fn cells_align_vertically_within_their_row() {
    let doc =
        DocumentDefinition::new().content(nodes![table([Dimension::Fixed(60.0); 4]).row(nodes![
            text("top"),
            text("mid").vertical_alignment(VerticalAlignment::Middle),
            text("bot").vertical_alignment(VerticalAlignment::Bottom),
            text("one two three four five six"),
        ])]);
    let laid = lay_out(&doc);
    let y = |t: &str| {
        laid.pages[0]
            .spans()
            .find(|s| s.text == t)
            .unwrap()
            .y_baseline
    };
    let line = y("top");
    let rows = laid.pages[0]
        .spans()
        .filter(|s| s.text.starts_with("one") || s.text.starts_with("five"))
        .count();
    assert!(rows >= 1);
    let last = laid.pages[0]
        .spans()
        .map(|s| s.y_baseline)
        .fold(0.0, f32::max);
    assert!(
        (y("bot") - last).abs() < 1e-3,
        "bottom cell on the last line"
    );
    assert!(
        (y("mid") - (line + last) / 2.0).abs() < 1e-3,
        "middle cell centered"
    );
}

#[test]
fn table_alignment_moves_narrow_tables() {
    let x = |t: Table| {
        let laid = lay_out(&DocumentDefinition::new().content(nodes![t]));
        laid.pages[0]
            .lines()
            .map(|l| l.x1.min(l.x2))
            .fold(f32::MAX, f32::min)
    };
    let t = || table([Dimension::Fixed(50.0)]).row(nodes!["a"]);
    let left = x(t());
    let center = x(t().table_alignment(Alignment::Center));
    let right = x(t().table_alignment(Alignment::Right));
    assert!(center > left + 100.0);
    assert!((right - left - 2.0 * (center - left)).abs() < 1e-3);
}

#[test]
fn table_line_styles_dash_lines() {
    let layout = |l: InlineTableLayout| {
        let doc = DocumentDefinition::new().content(nodes![table([Dimension::Auto])
            .rows([nodes!["a"], nodes!["b"]])
            .layout(l)]);
        lay_out(&doc)
    };
    let laid = layout(
        InlineTableLayout::new()
            .h_line_style(LayoutLineStyle::func(|i, _| {
                (i == 1).then(|| LineStyle::dashed(4.0, 2.0))
            }))
            .v_line_style(LineStyle::dashed(1.0, 1.0)),
    );
    let lines: Vec<_> = laid.pages[0].lines().collect();
    let horizontal = |l: &&pdfmake_core::layout::PositionedLine| l.y1 == l.y2;
    assert!(lines
        .iter()
        .filter(|l| !horizontal(l))
        .all(|l| l.dash == Some(([1.0, 1.0], 0.0))));
    let dashed: Vec<_> = lines
        .iter()
        .filter(|l| horizontal(l) && l.dash.is_some())
        .collect();
    assert_eq!(dashed.len(), 1);
    assert_eq!(dashed[0].dash, Some(([4.0, 2.0], 0.0)));

    let json_layout = json(
        r#"{ "content": [{ "table": { "body": [["a"], ["b"]] },
             "layout": { "vLineStyle": { "dash": { "length": 1, "space": 1 } } } }] }"#,
    );
    assert!(lay_out(&json_layout).pages[0]
        .lines()
        .any(|l| l.dash.is_some()));
}

#[test]
fn watermarks_per_document_and_section() {
    let doc = json(
        r#"{ "watermark": "draft", "content": [
               { "section": ["one"] },
               { "section": ["two"], "watermark": { "text": "own", "angle": -30, "fontSize": 40 } },
               { "section": ["three"], "watermark": "inherit" },
               { "section": ["four"], "watermark": null }
           ] }"#,
    );
    let laid = lay_out(&doc);
    let marks: Vec<Option<(&str, f32, f32)>> = laid
        .pages
        .iter()
        .map(|p| {
            p.watermark
                .as_ref()
                .map(|w| (w.span.text.as_str(), w.angle, w.span.font_size))
        })
        .collect();
    let first = marks[0].unwrap();
    assert_eq!(first.0, "draft");
    assert!(
        first.1 < -50.0 && first.1 > -60.0,
        "page diagonal: {}",
        first.1
    );
    assert!(first.2 > 100.0, "auto size fills the page: {}", first.2);
    assert_eq!(marks[1], Some(("own", -30.0, 40.0)));
    assert_eq!(marks[2], Some(("own", -30.0, 40.0)));
    assert_eq!(marks[3], None);

    let built = DocumentDefinition::new()
        .watermark(Watermark::new("draft").opacity(0.6))
        .content(nodes!["one"]);
    let w = lay_out(&built).pages[0].watermark.clone().unwrap();
    assert_eq!((w.span.text.as_str(), w.span.opacity), ("draft", 0.6));
    assert_eq!(PdfMake::new().render(&built).unwrap().page_count(), 1);
}

#[test]
fn builder_matches_json_for_new_properties() {
    let from_json = json(
        r#"{ "watermark": { "text": "W", "color": "red", "bold": true },
             "content": [
               { "text": ["a", { "text": "b", "sup": true }], "noWrap": true,
                 "decoration": "underline", "decorationStyle": "double" },
               { "tableAlignment": "right",
                 "table": { "body": [[{ "text": "c", "verticalAlignment": "bottom" }, "d\ne"]] } }
             ] }"#,
    );
    let built = DocumentDefinition::new()
        .watermark(Watermark::new("W").color("red").bold())
        .content(nodes![
            text(nodes!["a", text("b").sup()])
                .no_wrap()
                .underline()
                .decoration_style(DecorationStyle::Double),
            table([Dimension::Auto, Dimension::Auto])
                .row(nodes![
                    text("c").vertical_alignment(VerticalAlignment::Bottom),
                    "d\ne"
                ])
                .table_alignment(Alignment::Right),
        ]);
    assert_eq!(
        format!("{:?}", lay_out(&from_json).pages),
        format!("{:?}", lay_out(&built).pages)
    );
}
