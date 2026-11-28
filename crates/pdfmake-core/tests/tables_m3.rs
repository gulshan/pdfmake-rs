use std::cell::RefCell;
use std::collections::HashMap;

use pdfmake_core::layout::{layout_document, layout_document_with, LayoutOptions};
use pdfmake_core::{
    CallbackId, CallbackResolver, ColorSpec, ContentNode, CreatePdfOptions, DocumentDefinition,
    InlineTableLayout, NoopCallbackResolver, PageBreakContext, PageSize, PdfMake, PdfMakeError,
    TableNodeInfo,
};

fn doc(json: &str) -> DocumentDefinition {
    serde_json::from_str(json).expect("valid document JSON")
}

fn texts(page: &pdfmake_core::layout::LaidOutPage) -> Vec<String> {
    page.spans().map(|s| s.text.clone()).collect()
}

fn span_x(page: &pdfmake_core::layout::LaidOutPage, text: &str) -> f32 {
    page.spans().find(|s| s.text == text).expect(text).x
}

#[test]
fn table_fixed_star_and_auto_widths() {
    let d = doc(r#"{
        "pageMargins": 40,
        "content": [{
            "table": {
                "widths": [100, "*", "auto"],
                "body": [["A", "B", "C"], ["a", "b", "c"]]
            }
        }]
    }"#);
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let p = &laid.pages[0];
    // default layout: 1pt lines, 4pt horizontal padding
    let xa = span_x(p, "A");
    let xb = span_x(p, "B");
    let xc = span_x(p, "C");
    assert!((xa - (40.0 + 1.0 + 4.0)).abs() < 0.01, "xa = {xa}");
    assert!(
        (xb - (xa + 100.0 + 4.0 + 1.0 + 4.0)).abs() < 0.01,
        "xb = {xb}"
    );
    // star column takes the remaining width, so the auto column is near the right edge
    let right_edge = 595.28 - 40.0;
    assert!(xc > xb + 200.0 && xc < right_edge, "xc = {xc}");
    // shared edges drawn once: 6 cells x (bottom + right) + 3 top + 2 left
    assert_eq!(p.lines().count(), 17);
    assert_eq!(texts(p).len(), 6);
}

#[test]
fn col_span_and_row_span_cells() {
    let d = doc(r#"{
        "content": [{
            "table": {
                "widths": [80, 80, 80],
                "body": [
                    [{ "text": "wide", "colSpan": 2 }, {}, { "text": "tall", "rowSpan": 2 }],
                    ["x", "y", {}]
                ]
            }
        }]
    }"#);
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let p = &laid.pages[0];
    let t = texts(p);
    assert_eq!(t, vec!["wide", "tall", "x", "y"]);
    // the spanned 'tall' cell is in the third column
    assert!(span_x(p, "tall") > span_x(p, "y") + 80.0);
    // wide: 4, tall: top/right/bottom, x: left/right/bottom, y: right/bottom
    assert_eq!(p.lines().count(), 12);
}

#[test]
fn header_rows_repeat_and_fills_are_drawn() {
    let mut body = vec![vec![
        ContentNode::Text("Head 1".into()),
        ContentNode::Text("Head 2".into()),
    ]];
    for i in 0..120 {
        body.push(vec![
            ContentNode::Text(format!("row {i}")),
            ContentNode::Text("value".into()),
        ]);
    }
    let body_json = serde_json::to_string(&body).unwrap();
    let d = doc(&format!(
        r##"{{
        "content": [{{
            "layout": {{ "fillColor": "#eeeeee", "fillOpacity": 0.5 }},
            "table": {{ "headerRows": 1, "widths": ["*", "*"], "body": {body_json} }}
        }}]
    }}"##
    ));
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    assert!(laid.pages.len() >= 3, "pages = {}", laid.pages.len());
    for page in &laid.pages {
        let t = texts(page);
        assert_eq!(t[0], "Head 1", "header repeated at page top");
        assert!(page.rects().all(|r| (r.opacity - 0.5).abs() < 1e-6));
        // fills are painted before the cell text
        assert!(matches!(page.items[0], pdfmake_core::PageItem::Rect(_)));
    }
    let all_rows: usize = laid
        .pages
        .iter()
        .map(|p| texts(p).iter().filter(|t| t.starts_with("row ")).count())
        .sum();
    assert_eq!(all_rows, 120);

    let out = pm
        .create_pdf(&d, &CreatePdfOptions::default(), &NoopCallbackResolver)
        .unwrap();
    let bytes = out.as_bytes();
    assert!(bytes.windows(9).any(|w| w == b"ExtGState"));
}

#[test]
fn dont_break_rows_moves_row_to_next_page() {
    let tall_cell: Vec<ContentNode> = (0..10)
        .map(|i| ContentNode::Text(format!("line {i}")))
        .collect();
    let mut body = Vec::new();
    for i in 0..45 {
        body.push(vec![ContentNode::Text(format!("filler {i}"))]);
    }
    body.push(vec![ContentNode::Array(tall_cell)]);
    let body_json = serde_json::to_string(&body).unwrap();
    let d = doc(&format!(
        r#"{{ "content": [{{ "table": {{ "dontBreakRows": true, "body": {body_json} }} }}] }}"#
    ));
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    assert_eq!(laid.pages.len(), 2);
    let p2 = texts(&laid.pages[1]);
    assert_eq!(p2.first().map(String::as_str), Some("line 0"));
    assert!(!texts(&laid.pages[0]).iter().any(|t| t.starts_with("line ")));
}

#[test]
fn builtin_layouts_resolve_by_name() {
    let d = doc(r#"{ "content": [
            { "layout": "noBorders", "table": { "body": [["a", "b"], ["c", "d"]] } },
            { "layout": "headerLineOnly", "table": { "headerRows": 1, "body": [["h1", "h2"], ["c", "d"]] } }
        ] }"#);
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let lines: Vec<_> = laid.pages[0].lines().collect();
    // only the header line (2pt) of the second table is drawn, once per column
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| (l.width - 2.0).abs() < 1e-6));
    // noBorders has no left padding on the first column
    assert!((span_x(&laid.pages[0], "a") - 40.0).abs() < 0.01);
}

/// Records calls and answers like a JS callback layer would.
#[derive(Default)]
struct TestResolver {
    calls: RefCell<Vec<String>>,
    break_on_text: Option<String>,
}

impl CallbackResolver for TestResolver {
    fn resolve_dynamic_content(
        &self,
        cb_id: CallbackId,
        current_page: usize,
        page_count: usize,
        _page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        self.calls
            .borrow_mut()
            .push(format!("dyn{}:{current_page}/{page_count}", cb_id.0));
        Ok(Some(ContentNode::Text(format!(
            "Page {current_page} of {page_count}"
        ))))
    }

    fn resolve_background(
        &self,
        _cb_id: CallbackId,
        current_page: usize,
        _page_size: PageSize,
    ) -> Result<Option<ContentNode>, PdfMakeError> {
        Ok(Some(ContentNode::Text(format!("bg {current_page}"))))
    }

    fn should_break_before(
        &self,
        _cb_id: CallbackId,
        ctx: &PageBreakContext<'_>,
    ) -> Result<bool, PdfMakeError> {
        let node = ctx.current();
        Ok(self.break_on_text.is_some()
            && node.text == self.break_on_text
            && node.start_position.page_number == 1)
    }

    fn on_progress(&self, progress: f64) {
        self.calls.borrow_mut().push(format!("progress:{progress}"));
    }

    fn resolve_table_number(
        &self,
        _cb_id: CallbackId,
        index: usize,
        node: &TableNodeInfo,
        _col_index: Option<usize>,
    ) -> Result<Option<f32>, PdfMakeError> {
        // hLineWidth: only outer lines
        Ok(Some(if index == 0 || index == node.row_count {
            3.0
        } else {
            0.0
        }))
    }

    fn resolve_table_color(
        &self,
        _cb_id: CallbackId,
        index: usize,
        _node: &TableNodeInfo,
        _col_index: Option<usize>,
    ) -> Result<Option<ColorSpec>, PdfMakeError> {
        Ok(index.is_multiple_of(2).then(|| ColorSpec::parse("#ff0000")))
    }
}

#[test]
fn header_footer_background_callbacks_get_page_numbers() {
    let lines: Vec<String> = (0..80).map(|i| format!("\"line {i}\"")).collect();
    let d = doc(&format!(
        r#"{{
        "header": {{ "__cbId": 1 }},
        "footer": {{ "text": "static footer", "alignment": "right" }},
        "background": {{ "__cbId": 2 }},
        "content": [{}]
    }}"#,
        lines.join(",")
    ));
    let pm = PdfMake::new();
    let resolver = TestResolver::default();
    let opts = LayoutOptions {
        callbacks: &resolver,
        ..Default::default()
    };
    let laid = layout_document_with(&d, pm.fonts(), pm.vfs(), &opts).unwrap();
    let n = laid.pages.len();
    assert!(n >= 2);
    for (i, page) in laid.pages.iter().enumerate() {
        let t = texts(page);
        assert_eq!(t[0], format!("bg {}", i + 1), "background painted first");
        assert!(t.contains(&format!("Page {} of {n}", i + 1)));
        assert_eq!(t.last().map(String::as_str), Some("static footer"));
        let footer = page.spans().last().unwrap();
        assert!(footer.y_baseline > page.size.height - page.margins.bottom);
    }
    assert_eq!(resolver.calls.borrow().len(), n);

    // progress is reported per rendered page
    let resolver = TestResolver::default();
    pm.create_pdf(&d, &CreatePdfOptions::default(), &resolver)
        .unwrap();
    let progress: Vec<String> = resolver
        .calls
        .borrow()
        .iter()
        .filter(|c| c.starts_with("progress"))
        .cloned()
        .collect();
    assert_eq!(progress.len(), n);
    assert_eq!(progress.last().unwrap(), "progress:1");
}

#[test]
fn page_break_before_callback_forces_break() {
    let d = doc(r#"{
        "pageBreakBefore": { "__cbId": 7 },
        "content": ["intro", { "text": "Chapter 2", "headlineLevel": 1 }, "body"]
    }"#);
    let pm = PdfMake::new();
    let resolver = TestResolver {
        break_on_text: Some("Chapter 2".into()),
        ..Default::default()
    };
    let opts = LayoutOptions {
        callbacks: &resolver,
        ..Default::default()
    };
    let laid = layout_document_with(&d, pm.fonts(), pm.vfs(), &opts).unwrap();
    assert_eq!(laid.pages.len(), 2);
    assert_eq!(texts(&laid.pages[1]), vec!["Chapter 2", "body"]);
    let chapter = laid
        .nodes
        .iter()
        .find(|n| n.text.as_deref() == Some("Chapter 2"))
        .unwrap();
    assert_eq!(chapter.page_numbers, vec![2]);
    assert_eq!(chapter.headline_level, Some(1));
}

#[test]
fn inline_and_custom_layout_callbacks() {
    let d = doc(r#"{ "content": [
            { "layout": { "hLineWidth": { "__cbId": 3 }, "vLineWidth": 0, "fillColor": { "__cbId": 4 } },
              "table": { "body": [["a"], ["b"], ["c"]] } },
            { "layout": "zebra", "table": { "body": [["z"]] } }
        ] }"#);
    let mut custom: HashMap<String, InlineTableLayout> = HashMap::new();
    custom.insert(
        "zebra".into(),
        serde_json::from_str(r#"{ "hLineWidth": 0, "vLineWidth": 0, "paddingLeft": 10 }"#).unwrap(),
    );
    let pm = PdfMake::new();
    let resolver = TestResolver::default();
    let opts = LayoutOptions {
        callbacks: &resolver,
        custom_table_layouts: Some(&custom),
        ..Default::default()
    };
    let laid = layout_document_with(&d, pm.fonts(), pm.vfs(), &opts).unwrap();
    let p = &laid.pages[0];
    // rows 0 and 2 filled red (callback returns a color for even rows)
    assert_eq!(p.rects().count(), 2);
    // only the outer 3pt lines: top of row 0 and bottom of row 2
    let lines: Vec<_> = p.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| (l.width - 3.0).abs() < 1e-6));
    // custom named layout applied: paddingLeft 10
    assert!((span_x(p, "z") - 50.0).abs() < 0.01);
}

#[test]
fn print_open_action_is_written() {
    let d = doc(r#"{ "compress": false, "content": ["hi"] }"#);
    let pm = PdfMake::new();
    let opts = CreatePdfOptions {
        open_action_as_print: true,
        ..Default::default()
    };
    let out = pm.create_pdf(&d, &opts, &NoopCallbackResolver).unwrap();
    let s = String::from_utf8_lossy(out.as_bytes());
    assert!(s.contains("/OpenAction"));
    assert!(s.contains("/S /Named"));
    assert!(s.contains("/N /Print"));
}

#[test]
fn table_in_auto_column_has_intrinsic_width() {
    let d = doc(r#"{ "content": [{ "columns": [
            { "width": "auto", "table": { "body": [["short", "cells"]] } },
            { "width": "*", "text": "rest" }
        ] }] }"#);
    let pm = PdfMake::new();
    let laid = layout_document(&d, pm.fonts(), pm.vfs()).unwrap();
    let p = &laid.pages[0];
    let rest = span_x(p, "rest");
    let cells = p.spans().find(|s| s.text == "cells").unwrap();
    assert!(rest >= cells.x + cells.width + 4.0, "rest = {rest}");
    assert!(rest < 300.0);
}
