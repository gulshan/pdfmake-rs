use std::collections::HashMap;
use std::sync::Arc;

use crate::callbacks::TableNodeInfo;
use crate::model::Color;

/// Custom or built-in table border, padding, and fill styling.
pub trait TableLayout: Send + Sync {
    fn h_line_width(&self, row_idx: usize, node: &TableNodeInfo) -> f32;
    fn v_line_width(&self, col_idx: usize, node: &TableNodeInfo) -> f32;
    fn h_line_color(&self, row_idx: usize, node: &TableNodeInfo) -> Option<Color>;
    fn v_line_color(&self, col_idx: usize, node: &TableNodeInfo) -> Option<Color>;
    fn padding_left(&self, col_idx: usize, node: &TableNodeInfo) -> f32;
    fn padding_right(&self, col_idx: usize, node: &TableNodeInfo) -> f32;
    fn padding_top(&self, row_idx: usize, node: &TableNodeInfo) -> f32;
    fn padding_bottom(&self, row_idx: usize, node: &TableNodeInfo) -> f32;
    fn fill_color(&self, row_idx: usize, node: &TableNodeInfo, col_idx: usize) -> Option<Color>;
    fn fill_opacity(&self, row_idx: usize, node: &TableNodeInfo, col_idx: usize) -> f32;
    fn default_border(&self) -> bool {
        true
    }
}

/// Default `pdfmake` table layout (1pt black borders, 4pt horizontal / 2pt vertical padding).
#[derive(Debug, Default)]
pub struct DefaultTableLayout;

impl TableLayout for DefaultTableLayout {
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
}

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
    fn h_line_color(&self, _row_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        None
    }
    fn v_line_color(&self, _col_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        None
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
        false
    }
}

/// Built-in `headerLineOnly` table layout.
#[derive(Debug, Default)]
pub struct HeaderLineOnlyLayout;

impl TableLayout for HeaderLineOnlyLayout {
    fn h_line_width(&self, row_idx: usize, node: &TableNodeInfo) -> f32 {
        if row_idx == 0 || row_idx == node.row_count {
            0.0
        } else if row_idx == 1 {
            2.0
        } else {
            0.0
        }
    }
    fn v_line_width(&self, _col_idx: usize, _node: &TableNodeInfo) -> f32 {
        0.0
    }
    fn h_line_color(&self, _row_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        Some(Color::BLACK)
    }
    fn v_line_color(&self, _col_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        None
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
        false
    }
}

/// Built-in `lightHorizontalLines` table layout.
#[derive(Debug, Default)]
pub struct LightHorizontalLinesLayout;

impl TableLayout for LightHorizontalLinesLayout {
    fn h_line_width(&self, row_idx: usize, node: &TableNodeInfo) -> f32 {
        if row_idx == 0 || row_idx == node.row_count {
            0.0
        } else if row_idx == 1 {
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
            Color::parse("#aaaaaa")
        }
    }
    fn v_line_color(&self, _col_idx: usize, _node: &TableNodeInfo) -> Option<Color> {
        None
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
        false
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
