use std::collections::HashMap;
use std::sync::Arc;

use crate::callbacks::TableNodeInfo;
use crate::model::{Color, LineStyle};

/// Custom or built-in table border, padding, and fill styling.
///
/// Line indices run `0..=row_count` (horizontal) and `0..=col_count` (vertical),
/// matching pdfmake's `hLineWidth(i, node)` / `vLineWidth(i, node)`.
pub trait TableLayout: Send + Sync {
    fn h_line_width(&self, _row_idx: usize, _node: &TableNodeInfo) -> f32 {
        1.0
    }
    fn v_line_width(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        1.0
    }
    fn h_line_color(&self, _row_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        Some(Color::BLACK)
    }
    fn v_line_color(&self, _col_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        Some(Color::BLACK)
    }
    fn padding_left(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        4.0
    }
    fn padding_right(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        4.0
    }
    fn padding_top(&self, _row_idx: usize, _node: &TableNodeInfo) -> f32 {
        2.0
    }
    fn padding_bottom(&self, _row_idx: usize, _node: &TableNodeInfo) -> f32 {
        2.0
    }
    fn fill_color(&self, _row_idx: usize, _node: &TableNodeInfo, _col_idx: usize) -> Option<Color> {
        None
    }
    fn fill_opacity(&self, _row_idx: usize, _node: &TableNodeInfo, _col_idx: usize) -> f32 {
        1.0
    }
    fn default_border(&self) -> bool {
        true
    }
    /// `hLineStyle`: `None` draws a solid line.
    fn h_line_style(&self, _row_idx: usize, _node: &TableNodeInfo) -> Option<LineStyle> {
        None
    }
    /// `vLineStyle`: `None` draws a solid line.
    fn v_line_style(&self, _col_idx: usize, _node: &TableNodeInfo) -> Option<LineStyle> {
        None
    }
}

/// pdfmake preset padding: no outer left/right padding, `inner` between columns.
fn preset_padding_left(col_idx: usize, inner: f32) -> f32 {
    if col_idx == 0 {
        0.0
    } else {
        inner
    }
}

fn preset_padding_right(col_idx: usize, node: &TableNodeInfo, inner: f32) -> f32 {
    if col_idx + 1 < node.col_count {
        inner
    } else {
        0.0
    }
}

/// Default `pdfmake` table layout (1pt black borders, 4pt horizontal / 2pt vertical padding).
#[derive(Debug, Default)]
pub struct DefaultTableLayout;

impl TableLayout for DefaultTableLayout {}

/// Built-in `noBorders` table layout.
#[derive(Debug, Default)]
pub struct NoBordersLayout;

impl TableLayout for NoBordersLayout {
    fn h_line_width(&self, _row_idx: usize, _node: &TableNodeInfo) -> f32 {
        0.0
    }
    fn v_line_width(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        0.0
    }
    fn padding_left(&self, col_idx: usize, _node: &TableNodeInfo) -> f32 {
        preset_padding_left(col_idx, 4.0)
    }
    fn padding_right(&self, col_idx: usize, node: &TableNodeInfo) -> f32 {
        preset_padding_right(col_idx, node, 4.0)
    }
}

/// Built-in `headerLineOnly` table layout.
#[derive(Debug, Default)]
pub struct HeaderLineOnlyLayout;

impl TableLayout for HeaderLineOnlyLayout {
    fn h_line_width(&self, row_idx: usize, node: &TableNodeInfo) -> f32 {
        if row_idx == 0 || row_idx == node.row_count {
            0.0
        } else if row_idx == node.header_rows {
            2.0
        } else {
            0.0
        }
    }
    fn v_line_width(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        0.0
    }
    fn padding_left(&self, col_idx: usize, _node: &TableNodeInfo) -> f32 {
        preset_padding_left(col_idx, 8.0)
    }
    fn padding_right(&self, col_idx: usize, node: &TableNodeInfo) -> f32 {
        preset_padding_right(col_idx, node, 8.0)
    }
}

/// Built-in `lightHorizontalLines` table layout.
#[derive(Debug, Default)]
pub struct LightHorizontalLinesLayout;

impl TableLayout for LightHorizontalLinesLayout {
    fn h_line_width(&self, row_idx: usize, node: &TableNodeInfo) -> f32 {
        if row_idx == 0 || row_idx == node.row_count {
            0.0
        } else if row_idx == node.header_rows {
            2.0
        } else {
            1.0
        }
    }
    fn v_line_width(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        0.0
    }
    fn h_line_color(&self, row_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        if row_idx == 1 {
            Some(Color::BLACK)
        } else {
            Color::parse("#aaa")
        }
    }
    fn padding_left(&self, col_idx: usize, _node: &TableNodeInfo) -> f32 {
        preset_padding_left(col_idx, 8.0)
    }
    fn padding_right(&self, col_idx: usize, node: &TableNodeInfo) -> f32 {
        preset_padding_right(col_idx, node, 8.0)
    }
}

pub(crate) static DEFAULT_TABLE_LAYOUT: DefaultTableLayout = DefaultTableLayout;
static NO_BORDERS: NoBordersLayout = NoBordersLayout;
static HEADER_LINE_ONLY: HeaderLineOnlyLayout = HeaderLineOnlyLayout;
static LIGHT_HORIZONTAL_LINES: LightHorizontalLinesLayout = LightHorizontalLinesLayout;

/// Looks up a built-in preset by its pdfmake name.
pub fn builtin_table_layout(name: &str) -> Option<&'static dyn TableLayout> {
    match name {
        "noBorders" => Some(&NO_BORDERS),
        "headerLineOnly" => Some(&HEADER_LINE_ONLY),
        "lightHorizontalLines" => Some(&LIGHT_HORIZONTAL_LINES),
        _ => None,
    }
}

/// Returns the built-in `pdfmake` table layout presets.
pub fn builtin_table_layouts() -> HashMap<String, Arc<dyn TableLayout>> {
    let mut map: HashMap<String, Arc<dyn TableLayout>> = HashMap::new();
    map.insert("noBorders".to_string(), Arc::new(NoBordersLayout));
    map.insert("headerLineOnly".to_string(), Arc::new(HeaderLineOnlyLayout));
    map.insert(
        "lightHorizontalLines".to_string(),
        Arc::new(LightHorizontalLinesLayout),
    );
    map
}
