//! `columns` nodes, including snaking (newspaper) columns.

use crate::model::ContentNode;
use crate::PdfMakeError;

use super::engine::{LayoutEngine, Snake};
use super::style::ResolvedStyle;
use super::table;

impl<'a> LayoutEngine<'a> {
    pub(super) fn layout_columns(
        &mut self,
        cols: &'a [ContentNode],
        gap: f32,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if cols.is_empty() {
            return Ok(());
        }

        let total_gaps = gap * (cols.len().saturating_sub(1) as f32);
        let avail = (self.area_width - total_gaps).max(1.0);
        let widths = self.resolve_column_widths(cols, avail, style)?;

        let start_page = self.current_page;
        let start_y = self.cursor_y;
        let saved_left = self.area_left;
        let saved_width = self.area_width;

        let mut max_page = start_page;
        let mut max_y = start_y;
        let mut col_x = saved_left;

        for (col_node, col_w) in cols.iter().zip(widths.iter().copied()) {
            self.current_page = start_page;
            self.cursor_y = start_y;
            self.area_left = col_x;
            self.area_width = col_w.max(1.0);

            self.snake_nested += 1;
            let laid_out = self.layout_node(col_node, style);
            self.snake_nested -= 1;
            laid_out?;

            if self.current_page > max_page
                || (self.current_page == max_page && self.cursor_y > max_y)
            {
                max_page = self.current_page;
                max_y = self.cursor_y;
            }
            col_x += col_w + gap;
        }

        self.area_left = saved_left;
        self.area_width = saved_width;
        self.current_page = max_page;
        self.cursor_y = max_y;
        Ok(())
    }

    /// pdfmake `snakingColumns`: the first column's content fills the columns one after
    /// the other, then continues in the first column of the next page; the flow continues
    /// below the lowest column.
    pub(super) fn layout_snaking_columns(
        &mut self,
        cols: &'a [ContentNode],
        gap: f32,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if cols.is_empty() {
            return Ok(());
        }
        let total_gaps = gap * (cols.len().saturating_sub(1) as f32);
        let avail = (self.area_width - total_gaps).max(1.0);
        let widths = self.resolve_column_widths(cols, avail, style)?;

        let (saved_left, saved_width) = (self.area_left, self.area_width);
        let saved_snake = self.snake.replace(Snake {
            gap,
            column: 0,
            top: self.cursor_y,
            bottom: (self.current_page, self.cursor_y),
            table_depth: self.table_stack.len(),
            dx_start: self.col_dx,
            widths: widths.clone(),
        });
        let saved_nested = std::mem::take(&mut self.snake_nested);
        let saved_flow = (self.col_dx, self.col_dw, self.col_top);
        self.area_width = widths[0].max(1.0);

        let laid_out = self.layout_node(&cols[0], style);

        let snake = std::mem::replace(&mut self.snake, saved_snake);
        self.snake_nested = saved_nested;
        let dx = saved_flow.0 - self.col_dx;
        for m in &mut self.pending_markers {
            m.list_left += dx;
        }
        (self.col_dx, self.col_dw, self.col_top) = saved_flow;
        self.area_left = saved_left;
        self.area_width = saved_width;
        laid_out?;
        if let Some(Snake { bottom, .. }) = snake {
            if bottom.0 > self.current_page
                || (bottom.0 == self.current_page && bottom.1 > self.cursor_y)
            {
                (self.current_page, self.cursor_y) = bottom;
            }
        }
        Ok(())
    }

    pub(super) fn resolve_column_widths(
        &self,
        cols: &'a [ContentNode],
        avail: f32,
        style: &ResolvedStyle,
    ) -> Result<Vec<f32>, PdfMakeError> {
        let (specs, mins, maxs) = self.column_measures(cols, style)?;
        Ok(table::compute_widths(&specs, &mins, &maxs, avail, None))
    }

    /// Width spec (columns without `width` are `*`) and content min/max of each column.
    #[allow(clippy::type_complexity)]
    pub(super) fn column_measures(
        &self,
        cols: &'a [ContentNode],
        style: &ResolvedStyle,
    ) -> Result<(Vec<table::ColSpec>, Vec<f32>, Vec<f32>), PdfMakeError> {
        let mut specs = Vec::with_capacity(cols.len());
        let mut mins = Vec::with_capacity(cols.len());
        let mut maxs = Vec::with_capacity(cols.len());
        for col in cols {
            specs.push(match col {
                ContentNode::Object(obj) if obj.props.width.is_some() => {
                    table::parse_dimension(obj.props.width.as_ref())
                }
                _ => table::ColSpec::Fill,
            });
            let (mn, mx) = self.measure_min_max(col, style)?;
            mins.push(mn);
            maxs.push(mx);
        }
        Ok((specs, mins, maxs))
    }
}
