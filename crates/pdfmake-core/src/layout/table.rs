//! Table layout: column width calculation, row/col spans, borders, fills,
//! repeated header rows, `dontBreakRows` and `keepWithHeaderRows`.

use std::rc::Rc;

use super::canvas::dash_pattern;
use super::engine::LayoutEngine;
use super::{Fill, PageItem, PositionedLine, PositionedRect, ResolvedStyle};
use crate::callbacks::{CallbackResolver, TableNodeInfo};
use crate::model::{
    Alignment, CallbackId, Color, ColorSpec, ContentNode, ContentObject, Dimension,
    InlineTableLayout, LayoutColor, LayoutLineStyle, LayoutNumber, LineStyle, TableDefinition,
    TableHeights, TableLayoutSpec, TableWidths, VerticalAlignment,
};

/// A line's dash pattern, `([dash, gap], phase)`.
type Dash = Option<([f32; 2], f32)>;
use crate::table_layouts::{builtin_table_layout, TableLayout, DEFAULT_TABLE_LAYOUT};
use crate::PdfMakeError;

type Res<T> = Result<T, PdfMakeError>;

#[derive(Clone, Copy)]
enum LayoutRef<'a> {
    Native(&'a dyn TableLayout),
    Inline(&'a InlineTableLayout),
}

/// Resolves layout values from a native `TableLayout` or an inline/JS layout definition.
/// Inline layouts fall back to pdfmake's default layout for missing properties.
#[derive(Clone, Copy)]
struct TableStyler<'a> {
    layout: LayoutRef<'a>,
    callbacks: &'a dyn CallbackResolver,
}

impl TableStyler<'_> {
    fn number(
        &self,
        v: Option<&LayoutNumber>,
        idx: usize,
        node: &TableNodeInfo,
        col: Option<usize>,
        default: f32,
    ) -> Res<f32> {
        match v {
            None => Ok(default),
            Some(LayoutNumber::Static(n)) => Ok(*n),
            Some(LayoutNumber::Callback(cb)) => Ok(self
                .callbacks
                .resolve_table_number(CallbackId(cb.cb_id), idx, node, col)?
                .unwrap_or(default)),
            Some(LayoutNumber::Fn(f)) => Ok(f(idx, node, col)),
        }
    }

    fn color(
        &self,
        v: Option<&LayoutColor>,
        idx: usize,
        node: &TableNodeInfo,
        col: Option<usize>,
        default: Option<Color>,
    ) -> Res<Option<Color>> {
        match v {
            None => Ok(default),
            Some(LayoutColor::Static(s)) => Ok(s.as_ref().and_then(ColorSpec::color)),
            Some(LayoutColor::Callback(cb)) => Ok(self
                .callbacks
                .resolve_table_color(CallbackId(cb.cb_id), idx, node, col)?
                .as_ref()
                .and_then(ColorSpec::color)),
            Some(LayoutColor::Fn(f)) => Ok(f(idx, node, col)),
        }
    }

    fn line_style(
        &self,
        v: Option<&LayoutLineStyle>,
        idx: usize,
        node: &TableNodeInfo,
    ) -> Res<Dash> {
        let style = match v {
            None | Some(LayoutLineStyle::Static(None)) => None,
            Some(LayoutLineStyle::Static(Some(s))) => Some(*s),
            Some(LayoutLineStyle::Callback(cb)) => {
                self.callbacks
                    .resolve_table_line_style(CallbackId(cb.cb_id), idx, node)?
            }
            Some(LayoutLineStyle::Fn(f)) => f(idx, node),
        };
        Ok(dash_of(style))
    }

    fn h_line_style(&self, i: usize, node: &TableNodeInfo) -> Res<Dash> {
        match self.layout {
            LayoutRef::Native(l) => Ok(dash_of(l.h_line_style(i, node))),
            LayoutRef::Inline(s) => self.line_style(s.h_line_style.as_ref(), i, node),
        }
    }

    fn v_line_style(&self, i: usize, node: &TableNodeInfo) -> Res<Dash> {
        match self.layout {
            LayoutRef::Native(l) => Ok(dash_of(l.v_line_style(i, node))),
            LayoutRef::Inline(s) => self.line_style(s.v_line_style.as_ref(), i, node),
        }
    }

    fn h_line_width(&self, i: usize, node: &TableNodeInfo) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.h_line_width(i, node)),
            LayoutRef::Inline(s) => self.number(s.h_line_width.as_ref(), i, node, None, 1.0),
        }
    }

    fn v_line_width(&self, i: usize, node: &TableNodeInfo) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.v_line_width(i, node)),
            LayoutRef::Inline(s) => self.number(s.v_line_width.as_ref(), i, node, None, 1.0),
        }
    }

    fn h_line_color(&self, i: usize, node: &TableNodeInfo) -> Res<Option<Color>> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.h_line_color(i, node)),
            LayoutRef::Inline(s) => {
                self.color(s.h_line_color.as_ref(), i, node, None, Some(Color::BLACK))
            }
        }
    }

    fn v_line_color(&self, i: usize, node: &TableNodeInfo) -> Res<Option<Color>> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.v_line_color(i, node)),
            LayoutRef::Inline(s) => {
                self.color(s.v_line_color.as_ref(), i, node, None, Some(Color::BLACK))
            }
        }
    }

    fn padding_left(&self, i: usize, node: &TableNodeInfo) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.padding_left(i, node)),
            LayoutRef::Inline(s) => self.number(s.padding_left.as_ref(), i, node, None, 4.0),
        }
    }

    fn padding_right(&self, i: usize, node: &TableNodeInfo) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.padding_right(i, node)),
            LayoutRef::Inline(s) => self.number(s.padding_right.as_ref(), i, node, None, 4.0),
        }
    }

    fn padding_top(&self, i: usize, node: &TableNodeInfo) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.padding_top(i, node)),
            LayoutRef::Inline(s) => self.number(s.padding_top.as_ref(), i, node, None, 2.0),
        }
    }

    fn padding_bottom(&self, i: usize, node: &TableNodeInfo) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.padding_bottom(i, node)),
            LayoutRef::Inline(s) => self.number(s.padding_bottom.as_ref(), i, node, None, 2.0),
        }
    }

    fn fill_color(&self, row: usize, node: &TableNodeInfo, col: usize) -> Res<Option<Fill>> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.fill_color(row, node, col).map(Fill::solid)),
            LayoutRef::Inline(s) => match s.fill_color.as_ref() {
                Some(LayoutColor::Static(spec)) => Ok(spec.as_ref().and_then(Fill::from_spec)),
                Some(LayoutColor::Callback(cb)) => Ok(self
                    .callbacks
                    .resolve_table_color(CallbackId(cb.cb_id), row, node, Some(col))?
                    .as_ref()
                    .and_then(Fill::from_spec)),
                v => Ok(self.color(v, row, node, Some(col), None)?.map(Fill::solid)),
            },
        }
    }

    fn fill_opacity(&self, row: usize, node: &TableNodeInfo, col: usize) -> Res<f32> {
        match self.layout {
            LayoutRef::Native(l) => Ok(l.fill_opacity(row, node, col)),
            LayoutRef::Inline(s) => self.number(s.fill_opacity.as_ref(), row, node, Some(col), 1.0),
        }
    }

    fn default_border(&self) -> bool {
        match self.layout {
            LayoutRef::Native(l) => l.default_border(),
            LayoutRef::Inline(s) => s.default_border.unwrap_or(true),
        }
    }
}

fn dash_of(style: Option<LineStyle>) -> Dash {
    style.and_then(|s| s.dash).as_ref().and_then(dash_pattern)
}

/// A non-placeholder cell (top-left corner of its span).
struct Anchor<'a> {
    node: &'a ContentNode,
    obj: Option<&'a ContentObject>,
    row: usize,
    col: usize,
    col_span: usize,
    row_span: usize,
}

struct Grid<'a> {
    rows: usize,
    cols: usize,
    anchors: Vec<Anchor<'a>>,
    /// Anchor indices starting in each row.
    row_anchors: Vec<Vec<usize>>,
    /// Anchor index covering each grid slot (`None` for missing cells).
    cover: Vec<Vec<Option<usize>>>,
}

fn build_grid(table: &TableDefinition) -> Grid<'_> {
    let rows = table.body.len();
    let cols = match &table.widths {
        Some(TableWidths::PerColumn(w)) if !w.is_empty() => w.len(),
        _ => table.body.iter().map(|r| r.len()).max().unwrap_or(0),
    };
    let mut cover: Vec<Vec<Option<usize>>> = vec![vec![None; cols]; rows];
    let mut anchors = Vec::new();
    let mut row_anchors = vec![Vec::new(); rows];

    for r in 0..rows {
        for c in 0..cols {
            if cover[r][c].is_some() {
                continue;
            }
            let Some(node) = table.body[r].get(c) else {
                continue;
            };
            let obj = match node {
                ContentNode::Object(o) => Some(o.as_ref()),
                _ => None,
            };
            let col_span = obj
                .and_then(|o| o.props.cell.col_span)
                .unwrap_or(1)
                .clamp(1, cols - c);
            let row_span = obj
                .and_then(|o| o.props.cell.row_span)
                .unwrap_or(1)
                .clamp(1, rows - r);
            for row in cover.iter_mut().skip(r).take(row_span) {
                for slot in row.iter_mut().skip(c).take(col_span) {
                    *slot = Some(anchors.len());
                }
            }
            row_anchors[r].push(anchors.len());
            anchors.push(Anchor {
                node,
                obj,
                row: r,
                col: c,
                col_span,
                row_span,
            });
        }
    }
    Grid {
        rows,
        cols,
        anchors,
        row_anchors,
        cover,
    }
}

impl Grid<'_> {
    /// Whether the cell covering `(row, col)` draws the given border side
    /// (`0` left, `1` top, `2` right, `3` bottom).
    fn side_drawn_by(&self, row: usize, col: usize, side: usize, default: bool) -> bool {
        match self
            .cover
            .get(row)
            .and_then(|r| r.get(col))
            .copied()
            .flatten()
        {
            Some(ai) => self.anchors[ai]
                .obj
                .and_then(|o| o.props.cell.border)
                .map_or(default, |b| b[side]),
            None => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ColSpec {
    Fixed(f32),
    Percent(f32),
    Auto,
    Fill,
}

pub(super) fn parse_dimension(d: Option<&Dimension>) -> ColSpec {
    match d {
        Some(Dimension::Fixed(w)) => ColSpec::Fixed(*w),
        Some(Dimension::Auto) => ColSpec::Auto,
        Some(Dimension::Fill) => ColSpec::Fill,
        Some(Dimension::Percent(p)) => ColSpec::Percent(*p),
        None => ColSpec::Auto,
    }
}

fn column_spec(table: &TableDefinition, col: usize) -> ColSpec {
    match &table.widths {
        Some(TableWidths::PerColumn(w)) => parse_dimension(w.get(col)),
        Some(TableWidths::All(d)) => parse_dimension(Some(d)),
        None => ColSpec::Auto,
    }
}

/// Table data for percentage widths: pdfmake takes the percentage of the table's full width
/// (offsets included) and subtracts the column's own paddings and share of the borders.
pub(super) struct PercentBase<'p> {
    pub offsets: f32,
    pub vlw: &'p [f32],
    pub pl: &'p [f32],
    pub pr: &'p [f32],
}

impl PercentBase<'_> {
    /// `reservedWidth` in pdfmake's `buildColumnWidths`.
    fn reserved(&self, c: usize, cols: usize) -> f32 {
        let (left, right) = (self.vlw[c], self.vlw[c + 1]);
        let borders = if c == 0 {
            left + right / 2.0
        } else if c == cols - 1 {
            left / 2.0 + right
        } else {
            (left + right) / 2.0
        };
        self.pl[c] + self.pr[c] + borders
    }
}

/// pdfmake's `ColumnCalculator.buildColumnWidths` (shared by tables and columns).
pub(super) fn compute_widths(
    specs: &[ColSpec],
    mins: &[f32],
    maxs: &[f32],
    avail: f32,
    table: Option<&PercentBase>,
) -> Vec<f32> {
    let n = specs.len();
    let mut w = vec![0.0f32; n];
    let mut remaining = avail;
    let mut autos = Vec::new();
    let mut stars = Vec::new();

    for (i, spec) in specs.iter().enumerate() {
        match *spec {
            ColSpec::Fixed(v) => {
                w[i] = v;
                remaining -= v;
            }
            ColSpec::Percent(p) => {
                w[i] = match table {
                    Some(t) => (avail + t.offsets) * p / 100.0 - t.reserved(i, n),
                    None => avail * p / 100.0,
                };
                remaining -= w[i];
            }
            ColSpec::Auto => autos.push(i),
            ColSpec::Fill => stars.push(i),
        }
    }

    let star_max_min = stars.iter().map(|&i| mins[i]).fold(0.0f32, f32::max);
    let auto_min: f32 = autos.iter().map(|&i| mins[i]).sum();
    let auto_max: f32 = autos.iter().map(|&i| maxs[i]).sum();
    let min_w = auto_min + star_max_min * stars.len() as f32;
    let star_max_max = stars.iter().map(|&i| maxs[i]).fold(0.0f32, f32::max);
    let max_w = auto_max + star_max_max * stars.len() as f32;

    if min_w >= remaining {
        for &i in &autos {
            w[i] = mins[i];
        }
        for &i in &stars {
            w[i] = star_max_min;
        }
    } else {
        if max_w < remaining {
            for &i in &autos {
                w[i] = maxs[i];
                remaining -= w[i];
            }
        } else {
            let extra = remaining - min_w;
            let spread = (max_w - min_w).max(f32::EPSILON);
            for &i in &autos {
                w[i] = mins[i] + (maxs[i] - mins[i]) * extra / spread;
                remaining -= w[i];
            }
        }
        if !stars.is_empty() {
            let size = remaining.max(0.0) / stars.len() as f32;
            for &i in &stars {
                w[i] = size;
            }
        }
    }
    w
}

/// Everything needed to lay out (and re-lay out header) rows of one table.
pub(super) struct TableCtx<'a> {
    grid: Grid<'a>,
    styler: TableStyler<'a>,
    node: TableNodeInfo,
    style: ResolvedStyle,
    /// `style` with the column's `columnAlignments` entry, for columns that have one.
    col_styles: Vec<Option<ResolvedStyle>>,
    header_rows: usize,
    /// Left edge of each vertical line (`cols + 1` entries).
    col_x: Vec<f32>,
    /// `col_dx` when the table started, and the move of `col_x` by snaking columns.
    dx0: f32,
    dx: std::cell::Cell<f32>,
    vlw: Vec<f32>,
    hlw: Vec<f32>,
    pl: Vec<f32>,
    pr: Vec<f32>,
    pt: Vec<f32>,
    pb: Vec<f32>,
    h_colors: Vec<Option<Color>>,
    v_colors: Vec<Option<Color>>,
    h_dash: Vec<Dash>,
    v_dash: Vec<Dash>,
    min_heights: Vec<f32>,
    dont_break: bool,
    /// Per page, where the table's cell fills go: below everything the table drew there
    /// (pdfmake inserts fills at the page's background index).
    fill_base: std::cell::RefCell<std::collections::HashMap<usize, usize>>,
}

struct Prep<'a> {
    grid: Grid<'a>,
    styler: TableStyler<'a>,
    node: TableNodeInfo,
    vlw: Vec<f32>,
    pl: Vec<f32>,
    pr: Vec<f32>,
    mins: Vec<f32>,
    maxs: Vec<f32>,
}

/// A row-spanning cell waiting for its last row.
struct ActiveSpan {
    anchor: usize,
    start_page: usize,
    top: f32,
    last_row: usize,
    /// Horizontal line index drawn above the span (see RowOut::top_line).
    top_line: usize,
    content_end: (usize, f32),
    item_lens: Vec<usize>,
}

struct RowOut {
    start_page: usize,
    top: f32,
    end_page: usize,
    bottom: f32,
    /// Horizontal line index above the row: the row index, or `headerRows` for the first
    /// row after repeated header rows (pdfmake draws the header's bottom line there).
    top_line: usize,
    /// Item counts of pages `start_page..` before the row (fill insertion points).
    item_lens: Vec<usize>,
}

impl TableCtx<'_> {
    /// Left edge of vertical line `i`, moved with the snaking column.
    fn x(&self, i: usize) -> f32 {
        self.col_x[i] + self.dx.get()
    }
}

fn later(a: (usize, f32), b: (usize, f32)) -> bool {
    a.0 > b.0 || (a.0 == b.0 && a.1 > b.1)
}

fn collect<T>(range: std::ops::Range<usize>, f: impl FnMut(usize) -> Res<T>) -> Res<Vec<T>> {
    range.map(f).collect()
}

impl<'a> LayoutEngine<'a> {
    fn table_styler(&self, spec: Option<&'a TableLayoutSpec>) -> TableStyler<'a> {
        let layout = match spec {
            Some(TableLayoutSpec::Inline(l)) => LayoutRef::Inline(l),
            Some(TableLayoutSpec::Name(name)) => {
                if let Some(l) = self.opts.custom_table_layouts.and_then(|m| m.get(name)) {
                    LayoutRef::Inline(l)
                } else if let Some(l) = self.opts.table_layouts.and_then(|m| m.get(name)) {
                    LayoutRef::Native(l.as_ref())
                } else if let Some(l) = builtin_table_layout(name) {
                    LayoutRef::Native(l)
                } else {
                    LayoutRef::Native(&DEFAULT_TABLE_LAYOUT)
                }
            }
            None => LayoutRef::Native(&DEFAULT_TABLE_LAYOUT),
        };
        TableStyler {
            layout,
            callbacks: self.opts.callbacks,
        }
    }

    fn prepare_table(
        &self,
        table: &'a TableDefinition,
        spec: Option<&'a TableLayoutSpec>,
        style: &ResolvedStyle,
    ) -> Res<Prep<'a>> {
        let grid = build_grid(table);
        let styler = self.table_styler(spec);
        let cols = grid.cols;
        let node = TableNodeInfo {
            row_count: grid.rows,
            col_count: cols,
            widths: Vec::new(),
            header_rows: table.header_rows.unwrap_or(0),
        };
        let vlw = collect(0..cols + 1, |i| styler.v_line_width(i, &node))?;
        let pl = collect(0..cols, |i| styler.padding_left(i, &node))?;
        let pr = collect(0..cols, |i| styler.padding_right(i, &node))?;

        let mut mins = vec![0.0f32; cols];
        let mut maxs = vec![0.0f32; cols];
        for a in grid.anchors.iter().filter(|a| a.col_span == 1) {
            let (mn, mx) = self.measure_min_max(a.node, style)?;
            mins[a.col] = mins[a.col].max(mn);
            maxs[a.col] = maxs[a.col].max(mx);
        }
        // Widen spanned columns when a col-spanning cell needs more room.
        for a in grid.anchors.iter().filter(|a| a.col_span > 1) {
            let (mn, mx) = self.measure_min_max(a.node, style)?;
            let range = a.col..a.col + a.col_span;
            let inner: f32 = (a.col..a.col + a.col_span - 1)
                .map(|k| pr[k] + vlw[k + 1] + pl[k + 1])
                .sum();
            let span = a.col_span as f32;
            let cur_min: f32 = mins[range.clone()].iter().sum::<f32>() + inner;
            if mn > cur_min {
                let extra = (mn - cur_min) / span;
                mins[range.clone()].iter_mut().for_each(|m| *m += extra);
            }
            let cur_max: f32 = maxs[range.clone()].iter().sum::<f32>() + inner;
            if mx > cur_max {
                let extra = (mx - cur_max) / span;
                maxs[range].iter_mut().for_each(|m| *m += extra);
            }
        }
        for (mx, mn) in maxs.iter_mut().zip(&mins) {
            *mx = mx.max(*mn);
        }

        Ok(Prep {
            grid,
            styler,
            node,
            vlw,
            pl,
            pr,
            mins,
            maxs,
        })
    }

    /// Intrinsic (min, max) width of a table, including paddings and lines.
    pub(super) fn measure_table(
        &self,
        table: &'a TableDefinition,
        spec: Option<&'a TableLayoutSpec>,
        style: &ResolvedStyle,
    ) -> Res<(f32, f32)> {
        let p = self.prepare_table(table, spec, style)?;
        let offsets: f32 =
            p.vlw.iter().sum::<f32>() + p.pl.iter().sum::<f32>() + p.pr.iter().sum::<f32>();
        let mut out = (offsets, offsets);
        for c in 0..p.grid.cols {
            match column_spec(table, c) {
                ColSpec::Fixed(w) => {
                    out.0 += w;
                    out.1 += w;
                }
                _ => {
                    out.0 += p.mins[c];
                    out.1 += p.maxs[c];
                }
            }
        }
        Ok(out)
    }

    pub(super) fn layout_table(
        &mut self,
        table: &'a TableDefinition,
        spec: Option<&'a TableLayoutSpec>,
        style: &ResolvedStyle,
        alignment: Option<Alignment>,
    ) -> Res<()> {
        let prep = self.prepare_table(table, spec, style)?;
        let (rows, cols) = (prep.grid.rows, prep.grid.cols);
        if rows == 0 || cols == 0 {
            return Ok(());
        }

        let offsets: f32 = prep.vlw.iter().sum::<f32>()
            + prep.pl.iter().sum::<f32>()
            + prep.pr.iter().sum::<f32>();
        let avail = (self.area_width - offsets).max(0.0);
        let specs: Vec<ColSpec> = (0..cols).map(|c| column_spec(table, c)).collect();
        let base = PercentBase {
            offsets,
            vlw: &prep.vlw,
            pl: &prep.pl,
            pr: &prep.pr,
        };
        let widths = compute_widths(&specs, &prep.mins, &prep.maxs, avail, Some(&base));

        let mut node = prep.node;
        node.widths = widths.clone();
        let styler = prep.styler;

        // pdfmake `tableAlignment`: a narrower table moves right by part of the free width.
        let table_width = prep.vlw.iter().sum::<f32>()
            + prep.pl.iter().sum::<f32>()
            + prep.pr.iter().sum::<f32>()
            + widths.iter().sum::<f32>();
        let free = (self.area_width - table_width).max(0.0);
        let align_offset = match alignment {
            Some(Alignment::Center) => free / 2.0,
            Some(Alignment::Right) => free,
            _ => 0.0,
        };
        let mut col_x = Vec::with_capacity(cols + 1);
        let mut x = self.area_left + align_offset;
        col_x.push(x);
        for c in 0..cols {
            x += prep.vlw[c] + prep.pl[c] + widths[c] + prep.pr[c];
            col_x.push(x);
        }

        let hlw = collect(0..rows + 1, |i| styler.h_line_width(i, &node))?;
        let pt = collect(0..rows, |i| styler.padding_top(i, &node))?;
        let pb = collect(0..rows, |i| styler.padding_bottom(i, &node))?;
        let h_colors = collect(0..rows + 1, |i| styler.h_line_color(i, &node))?;
        let v_colors = collect(0..cols + 1, |i| styler.v_line_color(i, &node))?;
        let h_dash = collect(0..rows + 1, |i| styler.h_line_style(i, &node))?;
        let v_dash = collect(0..cols + 1, |i| styler.v_line_style(i, &node))?;
        let min_heights = match &table.heights {
            None => vec![0.0; rows],
            Some(TableHeights::Uniform(h)) => vec![*h; rows],
            Some(TableHeights::PerRow(v)) => (0..rows)
                .map(|r| v.get(r).copied().unwrap_or(0.0))
                .collect(),
            Some(TableHeights::Callback(cb)) => collect(0..rows, |r| {
                Ok(self
                    .opts
                    .callbacks
                    .resolve_table_number(CallbackId(cb.cb_id), r, &node, None)?
                    .unwrap_or(0.0))
            })?,
            Some(TableHeights::Fn(f)) => (0..rows).map(|r| f(r, &node, None)).collect(),
        };

        let header_rows = table.header_rows.unwrap_or(0).min(rows);
        let keep = table.keep_with_header_rows.unwrap_or(0);
        let dont_break = table.dont_break_rows.unwrap_or(false);
        let group_end = if header_rows > 0 {
            (header_rows + keep).min(rows)
        } else {
            0
        };

        let col_styles = (0..cols)
            .map(|c| {
                let align = table
                    .column_alignments
                    .as_ref()?
                    .get(c)
                    .copied()
                    .flatten()?;
                let mut s = style.clone();
                s.alignment = align;
                Some(s)
            })
            .collect();
        let ctx = Rc::new(TableCtx {
            grid: prep.grid,
            styler,
            node,
            style: style.clone(),
            col_styles,
            header_rows,
            col_x,
            dx0: self.col_dx,
            dx: std::cell::Cell::new(0.0),
            vlw: prep.vlw,
            hlw,
            pl: prep.pl,
            pr: prep.pr,
            pt,
            pb,
            h_colors,
            v_colors,
            h_dash,
            v_dash,
            min_heights,
            dont_break,
            fill_base: Default::default(),
        });

        let table_snap = self.snapshot();
        let mut restarted = false;
        'table: loop {
            let table_at_top = self.at_flow_top();
            let table_page = self.current_page;
            let table_breaks = self.flow_breaks;
            let mut spans: Vec<ActiveSpan> = Vec::new();
            let mut pushed = false;
            let mut r = 0;
            // Height of the last row that stayed on one page.
            let mut last_row_h = 0.0f32;
            while r < rows {
                if header_rows > 0 && r == header_rows && !pushed {
                    self.table_stack.push(ctx.clone());
                    pushed = true;
                }
                // pdfmake: in snaking columns, a row starts in the next column when less space
                // is left than the last row took (or one line of text).
                if r > 0 && self.snake.is_some() && self.snake_nested == 0 {
                    let min_h = if last_row_h > 0.0 {
                        last_row_h
                    } else {
                        ctx.pt[r] + 14.0 + ctx.pb[r] + ctx.hlw[r + 1] + ctx.hlw[r]
                    };
                    // pdfmake has moved below the line above the row by now.
                    if self.max_y() - self.cursor_y - ctx.hlw[r] < min_h {
                        self.flow_break()?;
                    }
                }
                // A row whose first line does not fit starts on the next page together with
                // its top line and padding (pdfmake never splits a row before its first line).
                if !self.at_flow_top() {
                    let first_line = self.measure_run("M", &ctx.style)?.1;
                    let min_h =
                        ctx.hlw[r] + ctx.pt[r] + first_line.max(ctx.min_heights[r]) + ctx.pb[r];
                    if self.cursor_y + min_h > self.max_y() {
                        self.flow_break()?;
                    }
                }
                ctx.dx.set(self.col_dx - ctx.dx0);
                let row_snap = self.snapshot();
                let spans_len = spans.len();
                let row_at_top = self.at_flow_top();
                let after_repeated_header = pushed
                    && r >= header_rows
                    && row_at_top
                    && (self.current_page > table_page || self.flow_breaks > table_breaks);
                let top_line = if after_repeated_header {
                    header_rows
                } else {
                    r
                };
                let out = self.layout_row(&ctx, r, top_line, &mut spans)?;
                let broke = out.end_page > out.start_page;

                // Header rows (+ keepWithHeaderRows) stay together: restart the table on a new page.
                if broke && r < group_end && !restarted && !table_at_top {
                    if pushed {
                        self.table_stack.pop();
                    }
                    self.restore(&table_snap);
                    ctx.fill_base.borrow_mut().clear();
                    self.flow_break()?;
                    restarted = true;
                    continue 'table;
                }
                // dontBreakRows: move the whole row to the next page (headers repeat there).
                if broke && dont_break && !row_at_top && r >= header_rows {
                    self.restore(&row_snap);
                    spans.truncate(spans_len);
                    self.flow_break()?;
                    continue;
                }
                self.draw_row(&ctx, r, &out, &mut spans)?;
                if self.current_page == row_snap.current_page {
                    last_row_h = self.cursor_y - row_snap.cursor_y;
                }
                r += 1;
            }
            if pushed {
                self.table_stack.pop();
            }
            break;
        }
        self.cursor_y += ctx.hlw[rows];
        Ok(())
    }

    fn layout_row(
        &mut self,
        ctx: &TableCtx<'a>,
        r: usize,
        top_line: usize,
        spans: &mut Vec<ActiveSpan>,
    ) -> Res<RowOut> {
        let start_page = self.current_page;
        let top = self.cursor_y;
        let item_lens: Vec<usize> = self.pages[start_page..]
            .iter()
            .map(|p| p.items.len())
            .collect();
        let content_top = top + ctx.hlw[top_line] + ctx.pt[r];
        let saved_left = self.area_left;
        let saved_width = self.area_width;
        let saved_reserved = self.reserved_bottom;
        let saved_offset = self.row_break_offset;
        // Cells break pages within the snaking column.
        let saved_nested = self.snake_nested;
        self.snake_nested += 1;
        self.pages[start_page].break_y = None;
        // pdfmake `reservedAtBottom`: cell content stops above the row's bottom padding and
        // line on every page the row covers; `onRowBreak`: on a continuation page it starts
        // below the row's top padding and its top line, which is the repeated header's bottom
        // line when the table has header rows.
        self.reserved_bottom += ctx.pb[r] + ctx.hlw[r + 1];
        let top_line_w = if ctx.header_rows == 0 {
            ctx.hlw[r]
        } else {
            ctx.hlw[ctx.header_rows]
        };
        self.row_break_offset += ctx.pt[r] + top_line_w;
        let mut end = (start_page, content_top);
        // Cells to move down: (factor of the free height, item range on `start_page`, height).
        let mut aligned: Vec<(f32, std::ops::Range<usize>, f32)> = Vec::new();

        for &ai in &ctx.grid.row_anchors[r] {
            let a = &ctx.grid.anchors[ai];
            self.current_page = start_page;
            self.cursor_y = content_top;
            let left = ctx.x(a.col) + ctx.vlw[a.col] + ctx.pl[a.col];
            let right = ctx.x(a.col + a.col_span) - ctx.pr[a.col + a.col_span - 1];
            self.area_left = left;
            self.area_width = (right - left).max(1.0);
            let cell_style = ctx.col_styles[a.col].as_ref().unwrap_or(&ctx.style);
            let items_before = self.pages[start_page].items.len();
            let laid = self.layout_node(a.node, cell_style);
            if laid.is_err() {
                self.reserved_bottom = saved_reserved;
                self.row_break_offset = saved_offset;
                self.snake_nested = saved_nested;
            }
            laid?;
            let cell_end = (self.current_page, self.cursor_y);
            let factor = match a.obj.and_then(|o| o.props.cell.vertical_alignment) {
                Some(VerticalAlignment::Middle) => 0.5,
                Some(VerticalAlignment::Bottom) => 1.0,
                _ => 0.0,
            };
            // pdfmake moves a cell's content only when it stays on one page.
            if factor > 0.0 && a.row_span == 1 && cell_end.0 == start_page {
                aligned.push((
                    factor,
                    items_before..self.pages[start_page].items.len(),
                    cell_end.1 - content_top,
                ));
            }
            if a.row_span > 1 {
                spans.push(ActiveSpan {
                    anchor: ai,
                    start_page,
                    top,
                    last_row: r + a.row_span - 1,
                    top_line,
                    content_end: cell_end,
                    item_lens: item_lens.clone(),
                });
            } else if later(cell_end, end) {
                end = cell_end;
            }
        }
        self.area_left = saved_left;
        self.area_width = saved_width;
        self.reserved_bottom = saved_reserved;
        self.row_break_offset = saved_offset;
        self.snake_nested = saved_nested;

        if end.0 == start_page {
            end.1 = end.1.max(content_top + ctx.min_heights[r]);
        }
        let mut bottom = (end.0, end.1 + ctx.pb[r]);
        for s in spans.iter().filter(|s| s.last_row == r) {
            let sb = (s.content_end.0, s.content_end.1 + ctx.pb[r]);
            if later(sb, bottom) {
                bottom = sb;
            }
        }
        // pdfmake `verticalAlignment`: within the row's height (without its paddings).
        if bottom.0 == start_page {
            let row_h = bottom.1 - ctx.pb[r] - content_top;
            for (factor, range, h) in aligned {
                let dy = (row_h - h) * factor;
                if dy > 0.0 {
                    for item in &mut self.pages[start_page].items[range] {
                        item.translate_y(dy);
                    }
                }
            }
        }
        self.current_page = bottom.0;
        self.cursor_y = bottom.1;
        Ok(RowOut {
            start_page,
            top,
            end_page: bottom.0,
            bottom: bottom.1,
            top_line,
            item_lens,
        })
    }

    fn draw_row(
        &mut self,
        ctx: &TableCtx<'a>,
        r: usize,
        out: &RowOut,
        spans: &mut Vec<ActiveSpan>,
    ) -> Res<()> {
        let bottom = (out.end_page, out.bottom);
        for &ai in &ctx.grid.row_anchors[r] {
            let a = &ctx.grid.anchors[ai];
            if a.row_span == 1 {
                self.draw_cell(
                    ctx,
                    a,
                    (out.start_page, out.top),
                    bottom,
                    out.top_line,
                    &out.item_lens,
                )?;
            }
        }
        let mut i = 0;
        while i < spans.len() {
            if spans[i].last_row == r {
                let s = spans.remove(i);
                let a = &ctx.grid.anchors[s.anchor];
                self.draw_cell(
                    ctx,
                    a,
                    (s.start_page, s.top),
                    bottom,
                    s.top_line,
                    &s.item_lens,
                )?;
            } else {
                i += 1;
            }
        }
        Ok(())
    }

    /// Draws a cell's fill (inserted below its content) and borders, split per page.
    fn draw_cell(
        &mut self,
        ctx: &TableCtx<'a>,
        a: &Anchor<'a>,
        top: (usize, f32),
        bottom: (usize, f32),
        top_line: usize,
        item_lens: &[usize],
    ) -> Res<()> {
        let c_end = a.col + a.col_span;
        let r_end = a.row + a.row_span;
        let x0 = ctx.x(a.col);
        let x1 = ctx.x(c_end);

        let mut frags = Vec::new();
        for p in top.0..=bottom.0.min(self.pages.len().saturating_sub(1)) {
            let y0 = if p == top.0 {
                top.1
            } else {
                self.pages[p].flow_top
            };
            let y1 = if p == bottom.0 {
                bottom.1
            } else if let (1, Some(y)) = (a.row_span, self.pages[p].break_y) {
                // pdfmake: a row split across pages ends where its content left the page,
                // plus its bottom padding.
                y + ctx.pb[a.row]
            } else {
                self.page_bottom(p)
            };
            frags.push((p, y0, y1));
        }

        // Fill
        // pdfmake reads an object cell's fill through the style stack (the cell, its styles,
        // the table, enclosing nodes, `defaultStyle`); other cells use the layout's.
        let cell_style = a.obj.map(|o| {
            let mut s = ctx.style.clone();
            s.apply_object(o, self.named_styles);
            s
        });
        let fill = match cell_style.as_ref().and_then(|s| s.fill_color.clone()) {
            Some(f) => Some(f),
            None => ctx.styler.fill_color(a.row, &ctx.node, a.col)?,
        };
        // pdfmake's fill (and overlay) rectangle: from the middle of the cell's left and top
        // lines to the middle of its right and bottom lines (whole lines with dontBreakRows; a
        // first or last column without its own right line reaches across it).
        let default_border = ctx.styler.default_border();
        let raw = a
            .obj
            .and_then(|o| o.props.cell.border)
            .unwrap_or([default_border; 4]);
        let cols = ctx.col_x.len() - 1;
        let left_line =
            raw[0] || (a.col > 0 && ctx.grid.side_drawn_by(a.row, a.col - 1, 2, default_border));
        let right_line =
            raw[2] || (c_end < cols && ctx.grid.side_drawn_by(a.row, c_end, 0, default_border));
        let (wl, wr) = (ctx.vlw[a.col], ctx.vlw[c_end]);
        let (wt, wb) = (ctx.hlw[top_line], ctx.hlw[r_end]);
        let half = if ctx.dont_break { 1.0 } else { 0.5 };
        let fx0 = x0 + if left_line { wl * half } else { 0.0 };
        let fx1 = x1
            + if (a.col == 0 || c_end == cols) && !right_line {
                wr
            } else if right_line {
                wr / 2.0
            } else {
                0.0
            };
        let fill_rects: Vec<(usize, f32, f32)> = frags
            .iter()
            .enumerate()
            .map(|(i, &(p, y0, y1))| {
                let top = if ctx.dont_break {
                    y0 + if i == 0 { wt } else { 0.0 }
                } else if i == 0 {
                    y0 + wt / 2.0
                } else if ctx.header_rows > 0 {
                    y0 - wt / 2.0
                } else {
                    y0
                };
                (p, top, y1 + wb * half)
            })
            .collect();
        if let Some(Fill { color, pattern }) = fill {
            let opacity = match cell_style.as_ref().and_then(|s| s.fill_opacity) {
                Some(o) => o,
                None => ctx.styler.fill_opacity(a.row, &ctx.node, a.col)?,
            }
            .clamp(0.0, 1.0);
            for &(p, y0, y1) in &fill_rects {
                if y1 <= y0 {
                    continue;
                }
                let row_start = p
                    .checked_sub(top.0)
                    .and_then(|i| item_lens.get(i).copied())
                    .unwrap_or(0);
                let idx = (*ctx.fill_base.borrow_mut().entry(p).or_insert(row_start))
                    .min(self.pages[p].items.len());
                self.pages[p].items.insert(
                    idx,
                    PageItem::Rect(PositionedRect {
                        x: fx0,
                        y: y0,
                        width: fx1 - fx0,
                        height: y1 - y0,
                        color,
                        opacity,
                        pattern: pattern.clone(),
                    }),
                );
            }
        }
        // Borders: [left, top, right, bottom]
        let mut flags = a
            .obj
            .and_then(|o| o.props.cell.border)
            .unwrap_or([default_border; 4]);
        // Shared edges are drawn once: by the cell above (its bottom) / to the left (its right),
        // unless this row starts a page.
        let row_starts_page = self.is_flow_top(top.0, top.1);
        if a.row > 0
            && !row_starts_page
            && (a.col..c_end).all(|c| ctx.grid.side_drawn_by(a.row - 1, c, 3, default_border))
        {
            flags[1] = false;
        }
        if a.col > 0
            && (a.row..r_end).all(|r| ctx.grid.side_drawn_by(r, a.col - 1, 2, default_border))
        {
            flags[0] = false;
        }
        let custom = a.obj.and_then(|o| o.props.cell.border_color.as_ref());
        let pick = |i: usize, default: Option<Color>| -> Option<Color> {
            match custom.and_then(|b| b[i].as_ref()) {
                Some(s) => s.color().or(default),
                None => default,
            }
        };
        let (wl, wt, wr, wb) = (
            ctx.vlw[a.col],
            ctx.hlw[top_line],
            ctx.vlw[c_end],
            ctx.hlw[r_end],
        );
        let cl = pick(0, ctx.v_colors[a.col]).filter(|_| flags[0] && wl > 0.0);
        let ct = pick(1, ctx.h_colors[top_line]).filter(|_| flags[1] && wt > 0.0);
        let cr = pick(2, ctx.v_colors[c_end]).filter(|_| flags[2] && wr > 0.0);
        let cb = pick(3, ctx.h_colors[r_end]).filter(|_| flags[3] && wb > 0.0);

        // pdfmake `overlayPattern`: painted over the cell's content and its top and left lines;
        // the right and bottom lines are drawn after it.
        let overlay = a
            .obj
            .and_then(|o| o.props.cell.overlay_pattern.as_ref())
            .and_then(Fill::from_spec)
            .map(|f| {
                let opacity = a
                    .obj
                    .and_then(|o| o.props.cell.overlay_opacity)
                    .unwrap_or(1.0);
                (f, opacity.clamp(0.0, 1.0))
            });
        let n = frags.len();
        for (i, &(p, y0, y1)) in frags.iter().enumerate() {
            let last = i + 1 == n;
            let v_bottom = if last { y1 + wb } else { y1 };
            let items = &mut self.pages[p].items;
            let line = |items: &mut Vec<PageItem>,
                        x1: f32,
                        y1: f32,
                        x2: f32,
                        y2: f32,
                        width: f32,
                        color: Color,
                        dash: Dash| {
                items.push(PageItem::Line(PositionedLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    width,
                    color,
                    dash,
                }));
            };
            let (dt, db) = (ctx.h_dash[top_line], ctx.h_dash[r_end]);
            let (dl, dr) = (ctx.v_dash[a.col], ctx.v_dash[c_end]);
            if let Some(c) = ct {
                line(items, x0, y0 + wt / 2.0, x1 + wr, y0 + wt / 2.0, wt, c, dt);
            }
            if let Some(c) = cl {
                line(items, x0 + wl / 2.0, y0, x0 + wl / 2.0, v_bottom, wl, c, dl);
            }
            if let Some((Fill { color, pattern }, opacity)) = &overlay {
                let (_, fy0, fy1) = fill_rects[i];
                if fy1 > fy0 {
                    items.push(PageItem::Rect(PositionedRect {
                        x: fx0,
                        y: fy0,
                        width: fx1 - fx0,
                        height: fy1 - fy0,
                        color: *color,
                        opacity: *opacity,
                        pattern: pattern.clone(),
                    }));
                }
            }
            if let Some(c) = cr {
                line(items, x1 + wr / 2.0, y0, x1 + wr / 2.0, v_bottom, wr, c, dr);
            }
            if let Some(c) = cb {
                line(items, x0, y1 + wb / 2.0, x1 + wr, y1 + wb / 2.0, wb, c, db);
            }
        }
        Ok(())
    }

    /// Re-lays out header rows of the active tables `table_stack[from..]` at the top of a
    /// freshly created page (`page_top`) or snaking column.
    pub(super) fn repeat_table_headers(&mut self, from: usize, page_top: bool) -> Res<()> {
        self.repeating_headers = true;
        let saved = (self.area_left, self.area_width);
        let stack = self.table_stack[from..].to_vec();
        // Tables around the snaking columns stay where they are; the group's own tables
        // move with the columns.
        let own_from = self.snake.as_ref().map_or(0, |s| s.table_depth);
        let outer_dx = self.snake.as_ref().map_or(self.col_dx, |s| s.dx_start);
        for (i, ctx) in stack.iter().enumerate() {
            let base = if from + i < own_from {
                outer_dx
            } else {
                self.col_dx
            };
            ctx.dx.set(base - ctx.dx0);
        }
        let mut result = Ok(());
        'outer: for ctx in &stack {
            for r in 0..ctx.header_rows {
                let mut spans = Vec::new();
                let out = match self.layout_row(ctx, r, r, &mut spans) {
                    Ok(o) => o,
                    Err(e) => {
                        result = Err(e);
                        break 'outer;
                    }
                };
                if let Err(e) = self.draw_row(ctx, r, &out, &mut spans) {
                    result = Err(e);
                    break 'outer;
                }
            }
        }
        self.area_left = saved.0;
        self.area_width = saved.1;
        let cp = self.current_page;
        if page_top {
            self.pages[cp].flow_top = self.cursor_y;
        }
        self.repeating_headers = false;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_auto_fit_and_stars_share_rest() {
        let specs = [
            ColSpec::Fixed(50.0),
            ColSpec::Auto,
            ColSpec::Fill,
            ColSpec::Fill,
        ];
        let w = compute_widths(
            &specs,
            &[0.0, 10.0, 5.0, 5.0],
            &[0.0, 40.0, 80.0, 80.0],
            300.0,
            None,
        );
        assert_eq!(w[0], 50.0);
        assert_eq!(w[1], 40.0);
        assert!((w[2] - 105.0).abs() < 1e-3 && (w[3] - 105.0).abs() < 1e-3);
    }

    #[test]
    fn widths_auto_shrink_proportionally() {
        let specs = [ColSpec::Auto, ColSpec::Auto];
        let w = compute_widths(&specs, &[10.0, 10.0], &[110.0, 60.0], 100.0, None);
        // extra = 80 over spread 150
        assert!((w[0] - (10.0 + 100.0 * 80.0 / 150.0)).abs() < 1e-3);
        assert!((w[0] + w[1] - 100.0).abs() < 1e-3);
    }

    #[test]
    fn table_percent_widths_reserve_paddings_and_borders() {
        // Three columns, borders 1, paddings 4: offsets = 4 * 1 + 3 * 8 = 28.
        let vlw = [1.0; 4];
        let pad = [4.0; 3];
        let base = PercentBase {
            offsets: 28.0,
            vlw: &vlw,
            pl: &pad,
            pr: &pad,
        };
        let specs = [
            ColSpec::Percent(25.0),
            ColSpec::Percent(25.0),
            ColSpec::Fill,
        ];
        let w = compute_widths(&specs, &[0.0; 3], &[0.0; 3], 472.0, Some(&base));
        // 25% of 500, minus 8 padding and 1.5 (first) / 1 (middle) of the borders.
        assert!((w[0] - 115.5).abs() < 1e-3);
        assert!((w[1] - 116.0).abs() < 1e-3);
        assert!((w[2] - (472.0 - 115.5 - 116.0)).abs() < 1e-3);
    }
}
