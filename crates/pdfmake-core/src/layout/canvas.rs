//! `canvas` nodes: pdfmake's `DocMeasure.measureCanvas` and `ElementWriter.addCanvas`, and the
//! paths pdfkit draws for each vector type (`rect`, `ellipse`, `line`, `polyline`, `path`).

use crate::model::{
    Alignment, CanvasDash, CanvasKind, CanvasVector, Color, ColorSpec, CornerRadius, LineCap,
    LineJoin,
};
use crate::PdfMakeError;

use super::engine::LayoutEngine;
use super::page::PageItem;
use super::style::ResolvedStyle;

/// pdfkit `dash(length, { space: space || length, phase })` as `([dash, gap], phase)`;
/// `None` for a dash pdfkit cannot draw.
pub fn dash_pattern(d: &CanvasDash) -> Option<([f32; 2], f32)> {
    let space = d.space.filter(|s| *s != 0.0).unwrap_or(d.length);
    let valid = |n: f32| n.is_finite() && n > 0.0;
    (valid(d.length) && valid(space)).then_some(([d.length, space], d.phase.unwrap_or(0.0)))
}

/// One path segment, top-down page coordinates in PDF points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathOp {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    /// A whole rectangle (`re`): x, top y, width, height.
    Rect(f32, f32, f32, f32),
    Close,
}

/// A fill color, or a document `patterns` entry painted in a color.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub color: Color,
    pub pattern: Option<std::rc::Rc<str>>,
}

impl Fill {
    pub fn solid(color: Color) -> Self {
        Self {
            color,
            pattern: None,
        }
    }

    /// A color or pattern fill; `None` for a value that is not a color.
    pub fn from_spec(spec: &ColorSpec) -> Option<Self> {
        match spec.pattern() {
            Some((name, color)) => Some(Self {
                color,
                pattern: Some(name.into()),
            }),
            None => spec.color().map(Self::solid),
        }
    }
}

/// Fill of a vector.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// A tiling pattern painted in a color.
    Pattern {
        color: Color,
        name: std::rc::Rc<str>,
    },
    /// Axial gradient from `(x1, y1)` to `(x2, y2)` (top-down), stops evenly spaced.
    LinearGradient {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stops: Vec<Color>,
    },
}

/// A placed canvas vector, ready to paint.
#[derive(Debug, Clone)]
pub struct PositionedVector {
    pub path: Vec<PathOp>,
    pub fill: Option<Paint>,
    pub stroke: Option<Color>,
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
    pub line_width: f32,
    /// `([dash, gap], phase)`.
    pub dash: Option<([f32; 2], f32)>,
    /// PDF line join: 0 miter, 1 round, 2 bevel.
    pub line_join: u8,
    /// PDF line cap: 0 butt, 1 round, 2 projecting square.
    pub line_cap: u8,
}

const KAPPA: f32 = 4.0 * ((std::f32::consts::SQRT_2 - 1.0) / 3.0);

/// Width and height of a canvas: the furthest extent of its vectors (`path` is not counted).
pub fn measure(vectors: &[CanvasVector]) -> (f32, f32) {
    let (mut w, mut h) = (0.0f32, 0.0f32);
    for v in vectors {
        let (x, y) = (v.x.unwrap_or(0.0), v.y.unwrap_or(0.0));
        match v.kind {
            CanvasKind::Ellipse => {
                let r1 = v.r1.unwrap_or(0.0);
                w = w.max(x + r1);
                h = h.max(y + v.r2.unwrap_or(r1));
            }
            CanvasKind::Rect => {
                w = w.max(x + v.w.unwrap_or(0.0));
                h = h.max(y + v.h.unwrap_or(0.0));
            }
            CanvasKind::Line => {
                w = w.max(v.x1.unwrap_or(0.0)).max(v.x2.unwrap_or(0.0));
                h = h.max(v.y1.unwrap_or(0.0)).max(v.y2.unwrap_or(0.0));
            }
            CanvasKind::Polyline => {
                for p in v.points.iter().flatten() {
                    w = w.max(p.x);
                    h = h.max(p.y);
                }
            }
            _ => {}
        }
    }
    (w, h)
}

/// Places `v` with its canvas's top-left corner at `(dx, dy)`. `None` when it draws nothing.
pub fn position(v: &CanvasVector, dx: f32, dy: f32) -> Option<PositionedVector> {
    let (x, y) = (v.x.unwrap_or(0.0) + dx, v.y.unwrap_or(0.0) + dy);
    let mut path = Vec::new();
    let mut gradient_axis = None;
    match v.kind {
        CanvasKind::Ellipse => {
            let r1 = v.r1.unwrap_or(0.0);
            let r2 = v.r2.unwrap_or(r1);
            ellipse(&mut path, x, y, r1, r2);
            gradient_axis = Some((x - r1, y, x + r1, y));
        }
        CanvasKind::Rect => {
            let (w, h) = (v.w.unwrap_or(0.0), v.h.unwrap_or(0.0));
            match v.r {
                Some(CornerRadius::All(r)) if r != 0.0 => {
                    rounded_rect(&mut path, x, y, w, h, [r; 4])
                }
                Some(CornerRadius::Corners(ref r)) => {
                    let at = |i: usize| r.get(i).copied().unwrap_or(0.0);
                    rounded_rect(&mut path, x, y, w, h, [at(0), at(1), at(2), at(3)]);
                }
                _ => path.push(PathOp::Rect(x, y, w, h)),
            }
            gradient_axis = Some((x, y, x + w, y));
        }
        CanvasKind::Line => {
            path.push(PathOp::Move(
                v.x1.unwrap_or(0.0) + dx,
                v.y1.unwrap_or(0.0) + dy,
            ));
            path.push(PathOp::Line(
                v.x2.unwrap_or(0.0) + dx,
                v.y2.unwrap_or(0.0) + dy,
            ));
        }
        CanvasKind::Polyline => {
            let points = v.points.as_deref().unwrap_or_default();
            if let Some((first, rest)) = points.split_first() {
                path.push(PathOp::Move(first.x + dx, first.y + dy));
                for p in rest {
                    path.push(PathOp::Line(p.x + dx, p.y + dy));
                }
                let last = points[points.len() - 1];
                if points.len() > 1
                    && (v.close_path.unwrap_or(false) || (first.x == last.x && first.y == last.y))
                {
                    path.push(PathOp::Close);
                }
            }
        }
        // pdfmake does not offset paths: `d` is in page coordinates.
        CanvasKind::Path => svg_path(&mut path, v.d.as_deref().unwrap_or("")),
        _ => {}
    }
    if path.is_empty() {
        return None;
    }

    let color = |c: &ColorSpec| c.color().unwrap_or(Color::BLACK);
    let gradient = match (&v.linear_gradient, gradient_axis) {
        (Some(colors), Some((x1, y1, x2, y2))) if !colors.is_empty() => {
            Some(if colors.len() == 1 {
                Paint::Solid(color(&colors[0]))
            } else {
                Paint::LinearGradient {
                    x1,
                    y1,
                    x2,
                    y2,
                    stops: colors.iter().map(color).collect(),
                }
            })
        }
        _ => None,
    };
    fn set(c: &Option<ColorSpec>) -> Option<&ColorSpec> {
        c.as_ref().filter(|c| !c.is_empty())
    }
    // pdfmake: fill and stroke when both colors are set, fill with only `color` (or a
    // gradient), otherwise stroke with `lineColor` (black by default).
    let fill = gradient.or_else(|| {
        let c = v.color.as_ref()?;
        let color = c.fill()?;
        Some(match c.pattern_name() {
            Some(name) => Paint::Pattern {
                color,
                name: name.into(),
            },
            None => Paint::Solid(color),
        })
    });
    let stroke = match (&fill, set(&v.line_color)) {
        (Some(_), Some(c)) => Some(color(c)),
        (Some(_), None) => None,
        (None, c) => Some(c.map_or(Color::BLACK, color)),
    };
    let opacity = |o: Option<f32>| o.map_or(1.0, |o| o.clamp(0.0, 1.0));
    let dash = v.dash.as_ref().and_then(dash_pattern);
    Some(PositionedVector {
        path,
        fill,
        stroke,
        fill_opacity: opacity(v.fill_opacity),
        stroke_opacity: opacity(v.stroke_opacity),
        line_width: v.line_width.filter(|w| *w != 0.0).unwrap_or(1.0),
        dash,
        line_join: match v.line_join {
            Some(LineJoin::Round) => 1,
            Some(LineJoin::Bevel) => 2,
            _ => 0,
        },
        line_cap: match v.line_cap {
            Some(LineCap::Round) => 1,
            Some(LineCap::Square) => 2,
            _ => 0,
        },
    })
}

/// pdfkit `ellipse(x, y, r1, r2)` (centre and radii).
fn ellipse(path: &mut Vec<PathOp>, x: f32, y: f32, r1: f32, r2: f32) {
    let (x, y) = (x - r1, y - r2);
    let (ox, oy) = (r1 * KAPPA, r2 * KAPPA);
    let (xe, ye) = (x + r1 * 2.0, y + r2 * 2.0);
    let (xm, ym) = (x + r1, y + r2);
    path.push(PathOp::Move(x, ym));
    path.push(PathOp::Cubic(x, ym - oy, xm - ox, y, xm, y));
    path.push(PathOp::Cubic(xm + ox, y, xe, ym - oy, xe, ym));
    path.push(PathOp::Cubic(xe, ym + oy, xm + ox, ye, xm, ye));
    path.push(PathOp::Cubic(xm - ox, ye, x, ym + oy, x, ym));
    path.push(PathOp::Close);
}

/// pdfkit `roundedRect(x, y, w, h, [topLeft, topRight, bottomRight, bottomLeft])`.
fn rounded_rect(path: &mut Vec<PathOp>, x: f32, y: f32, w: f32, h: f32, radii: [f32; 4]) {
    let limit = (0.5 * w).min(0.5 * h);
    let [tl, tr, br, bl] = radii.map(|r| r.min(limit).max(0.0));
    let cp = |r: f32| r * (1.0 - KAPPA);
    path.push(PathOp::Move(x + tl, y));
    path.push(PathOp::Line(x + w - tr, y));
    if tr > 0.0 {
        path.push(PathOp::Cubic(
            x + w - cp(tr),
            y,
            x + w,
            y + cp(tr),
            x + w,
            y + tr,
        ));
    }
    path.push(PathOp::Line(x + w, y + h - br));
    if br > 0.0 {
        path.push(PathOp::Cubic(
            x + w,
            y + h - cp(br),
            x + w - cp(br),
            y + h,
            x + w - br,
            y + h,
        ));
    }
    path.push(PathOp::Line(x + bl, y + h));
    if bl > 0.0 {
        path.push(PathOp::Cubic(
            x + cp(bl),
            y + h,
            x,
            y + h - cp(bl),
            x,
            y + h - bl,
        ));
    }
    path.push(PathOp::Line(x, y + tl));
    if tl > 0.0 {
        path.push(PathOp::Cubic(x, y + cp(tl), x + cp(tl), y, x + tl, y));
    }
    path.push(PathOp::Close);
}

// ---------------------------------------------------------------- SVG path data (pdfkit SVGPath)

fn arg_count(command: u8) -> Option<usize> {
    Some(match command.to_ascii_uppercase() {
        b'A' => 7,
        b'C' => 6,
        b'H' | b'V' => 1,
        b'L' | b'M' | b'T' => 2,
        b'Q' | b'S' => 4,
        b'Z' => 0,
        _ => return None,
    })
}

/// pdfkit `readNumber`: the number starting at `i` and the index of its last character.
fn read_number(s: &[u8], i: usize) -> Option<(usize, f64)> {
    #[derive(PartialEq, Clone, Copy)]
    enum State {
        None,
        Sign,
        Whole,
        DecimalPoint,
        Decimal,
        E,
        ExponentSign,
        Exponent,
    }
    use State::*;
    let mut state = None;
    let mut end = i;
    while end < s.len() {
        let c = s[end];
        state = match c {
            b'+' | b'-' if state == None => Sign,
            b'+' | b'-' if state == E => ExponentSign,
            b'0'..=b'9' if matches!(state, None | Sign | Whole) => Whole,
            b'0'..=b'9' if matches!(state, DecimalPoint | Decimal) => Decimal,
            b'0'..=b'9' if matches!(state, E | ExponentSign | Exponent) => Exponent,
            b'.' if matches!(state, None | Sign | Whole) => DecimalPoint,
            b'e' | b'E' if matches!(state, Whole | DecimalPoint | Decimal) => E,
            _ => break,
        };
        end += 1;
    }
    // `Number.parseFloat` reads the longest valid prefix.
    let text = std::str::from_utf8(&s[i..end]).ok()?;
    let value = (1..=text.len())
        .rev()
        .find_map(|n| text[..n].parse::<f64>().ok())?;
    Some((end - 1, value))
}

/// pdfkit `parse`: commands with their arguments; stops at the first error.
fn parse_path(d: &str) -> Vec<(u8, Vec<f64>)> {
    let s = d.as_bytes();
    let mut out = Vec::new();
    let mut command: Option<u8> = None;
    let mut args: Vec<f64> = Vec::new();
    let mut count = 0;
    let mut can_have_comma = false;
    let mut had_comma = false;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
            continue;
        }
        if can_have_comma && c == b',' {
            if had_comma {
                break;
            }
            had_comma = true;
            i += 1;
            continue;
        }
        if let Some(n) = arg_count(c) {
            if had_comma {
                return out;
            }
            match command {
                None if c != b'M' && c != b'm' => return out,
                Some(_) if !args.is_empty() => return out,
                _ => {}
            }
            command = Some(c);
            args = Vec::new();
            count = n;
            can_have_comma = false;
            if n == 0 {
                out.push((c, Vec::new()));
            }
            i += 1;
            continue;
        }
        let Some(cmd) = command else {
            return out;
        };
        let mut next = i;
        let mut number = None;
        if cmd == b'A' || cmd == b'a' {
            match args.len() {
                0 | 1 if c != b'+' && c != b'-' => {
                    if let Some((n, v)) = read_number(s, i) {
                        (next, number) = (n, Some(v));
                    }
                }
                2 | 5 | 6 => {
                    if let Some((n, v)) = read_number(s, i) {
                        (next, number) = (n, Some(v));
                    }
                }
                3 | 4 => {
                    number = match c {
                        b'0' => Some(0.0),
                        b'1' => Some(1.0),
                        _ => None,
                    }
                }
                _ => {}
            }
        } else if let Some((n, v)) = read_number(s, i) {
            (next, number) = (n, Some(v));
        }
        let Some(value) = number else {
            return out;
        };
        args.push(value);
        can_have_comma = true;
        had_comma = false;
        i = next + 1;
        if args.len() == count {
            out.push((cmd, std::mem::take(&mut args)));
            command = Some(match cmd {
                b'M' => b'L',
                b'm' => b'l',
                c => c,
            });
        }
    }
    out
}

/// pdfkit `SVGPath.apply`: runs the parsed commands (including its arc approximation).
fn svg_path(path: &mut Vec<PathOp>, d: &str) {
    let (mut cx, mut cy, mut sx, mut sy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    // Last control point for S/T; `None` after anything that is not a curve.
    let mut p: Option<(f64, f64)> = None;
    let f = |v: f64| v as f32;
    let cubic = |path: &mut Vec<PathOp>, a: [f64; 6]| {
        path.push(PathOp::Cubic(
            f(a[0]),
            f(a[1]),
            f(a[2]),
            f(a[3]),
            f(a[4]),
            f(a[5]),
        ));
    };
    // pdfkit draws quadratic curves as the equivalent cubic.
    let quad = |path: &mut Vec<PathOp>, cx: f64, cy: f64, a: [f64; 4]| {
        cubic(
            path,
            [
                cx + 2.0 / 3.0 * (a[0] - cx),
                cy + 2.0 / 3.0 * (a[1] - cy),
                a[2] + 2.0 / 3.0 * (a[0] - a[2]),
                a[3] + 2.0 / 3.0 * (a[1] - a[3]),
                a[2],
                a[3],
            ],
        );
    };
    for (cmd, a) in parse_path(d) {
        match cmd {
            b'M' | b'm' => {
                if cmd == b'M' {
                    (cx, cy) = (a[0], a[1]);
                } else {
                    (cx, cy) = (cx + a[0], cy + a[1]);
                }
                p = None;
                (sx, sy) = (cx, cy);
                path.push(PathOp::Move(f(cx), f(cy)));
            }
            b'C' => {
                cubic(path, [a[0], a[1], a[2], a[3], a[4], a[5]]);
                p = Some((a[2], a[3]));
                (cx, cy) = (a[4], a[5]);
            }
            b'c' => {
                cubic(
                    path,
                    [
                        a[0] + cx,
                        a[1] + cy,
                        a[2] + cx,
                        a[3] + cy,
                        a[4] + cx,
                        a[5] + cy,
                    ],
                );
                p = Some((cx + a[2], cy + a[3]));
                (cx, cy) = (cx + a[4], cy + a[5]);
            }
            b'S' | b's' => {
                let (px, py) = p.unwrap_or((cx, cy));
                let (ox, oy) = if cmd == b's' { (cx, cy) } else { (0.0, 0.0) };
                cubic(
                    path,
                    [
                        cx - (px - cx),
                        cy - (py - cy),
                        ox + a[0],
                        oy + a[1],
                        ox + a[2],
                        oy + a[3],
                    ],
                );
                p = Some((ox + a[0], oy + a[1]));
                (cx, cy) = (ox + a[2], oy + a[3]);
            }
            b'Q' | b'q' | b'T' | b't' => {
                let q = match cmd {
                    b'Q' => [a[0], a[1], a[2], a[3]],
                    b'q' => [a[0] + cx, a[1] + cy, a[2] + cx, a[3] + cy],
                    _ => {
                        let (px, py) = match p {
                            None => (cx, cy),
                            Some((px, py)) => (cx - (px - cx), cy - (py - cy)),
                        };
                        let (ex, ey) = if cmd == b't' {
                            (cx + a[0], cy + a[1])
                        } else {
                            (a[0], a[1])
                        };
                        [px, py, ex, ey]
                    }
                };
                quad(path, cx, cy, q);
                p = Some((q[0], q[1]));
                (cx, cy) = (q[2], q[3]);
            }
            b'A' | b'a' => {
                let (ex, ey) = if cmd == b'a' {
                    (a[5] + cx, a[6] + cy)
                } else {
                    (a[5], a[6])
                };
                let (segments, last_p) =
                    arc_to_segments(ex, ey, a[0], a[1], a[3], a[4], a[2], cx, cy);
                for s in segments {
                    cubic(path, segment_to_bezier(s));
                }
                // pdfkit's arc code overwrites the shared control point (a quirk kept for parity).
                p = Some(last_p);
                (cx, cy) = (ex, ey);
            }
            b'L' | b'l' | b'H' | b'h' | b'V' | b'v' => {
                match cmd {
                    b'L' => (cx, cy) = (a[0], a[1]),
                    b'l' => (cx, cy) = (cx + a[0], cy + a[1]),
                    b'H' => cx = a[0],
                    b'h' => cx += a[0],
                    b'V' => cy = a[0],
                    _ => cy += a[0],
                }
                p = None;
                path.push(PathOp::Line(f(cx), f(cy)));
            }
            b'Z' | b'z' => {
                path.push(PathOp::Close);
                (cx, cy) = (sx, sy);
            }
            _ => {}
        }
    }
}

/// pdfkit `arcToSegments`; also returns the values it leaves in pdfkit's shared `px`/`py`.
#[allow(clippy::too_many_arguments)]
fn arc_to_segments(
    x: f64,
    y: f64,
    rx: f64,
    ry: f64,
    large: f64,
    sweep: f64,
    rotate_x: f64,
    ox: f64,
    oy: f64,
) -> (Vec<[f64; 8]>, (f64, f64)) {
    let th = rotate_x * (std::f64::consts::PI / 180.0);
    let (sin_th, cos_th) = th.sin_cos();
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    let px = cos_th * (ox - x) * 0.5 + sin_th * (oy - y) * 0.5;
    let py = cos_th * (oy - y) * 0.5 - sin_th * (ox - x) * 0.5;
    let mut pl = px * px / (rx * rx) + py * py / (ry * ry);
    if pl > 1.0 {
        pl = pl.sqrt();
        rx *= pl;
        ry *= pl;
    }
    let (a00, a01, a10, a11) = (cos_th / rx, sin_th / rx, -sin_th / ry, cos_th / ry);
    let (x0, y0) = (a00 * ox + a01 * oy, a10 * ox + a11 * oy);
    let (x1, y1) = (a00 * x + a01 * y, a10 * x + a11 * y);
    let d = (x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0);
    let mut sfactor = (1.0 / d - 0.25).max(0.0).sqrt();
    if sweep == large {
        sfactor = -sfactor;
    }
    let xc = 0.5 * (x0 + x1) - sfactor * (y1 - y0);
    let yc = 0.5 * (y0 + y1) + sfactor * (x1 - x0);
    let th0 = (y0 - yc).atan2(x0 - xc);
    let th1 = (y1 - yc).atan2(x1 - xc);
    let mut th_arc = th1 - th0;
    if th_arc < 0.0 && sweep == 1.0 {
        th_arc += 2.0 * std::f64::consts::PI;
    } else if th_arc > 0.0 && sweep == 0.0 {
        th_arc -= 2.0 * std::f64::consts::PI;
    }
    let segments = (th_arc / (std::f64::consts::PI * 0.5 + 0.001)).abs().ceil() as usize;
    let result = (0..segments)
        .map(|i| {
            let th2 = th0 + i as f64 * th_arc / segments as f64;
            let th3 = th0 + (i + 1) as f64 * th_arc / segments as f64;
            [xc, yc, th2, th3, rx, ry, sin_th, cos_th]
        })
        .collect();
    (result, (px, py))
}

/// pdfkit `segmentToBezier`.
fn segment_to_bezier([cx, cy, th0, th1, rx, ry, sin_th, cos_th]: [f64; 8]) -> [f64; 6] {
    let (a00, a01, a10, a11) = (cos_th * rx, -sin_th * ry, sin_th * rx, cos_th * ry);
    let th_half = 0.5 * (th1 - th0);
    let t = 8.0 / 3.0 * (th_half * 0.5).sin() * (th_half * 0.5).sin() / th_half.sin();
    let x1 = cx + th0.cos() - t * th0.sin();
    let y1 = cy + th0.sin() + t * th0.cos();
    let x3 = cx + th1.cos();
    let y3 = cy + th1.sin();
    let x2 = x3 + t * th1.sin();
    let y2 = y3 - t * th1.cos();
    [
        a00 * x1 + a01 * y1,
        a10 * x1 + a11 * y1,
        a00 * x2 + a01 * y2,
        a10 * x2 + a11 * y2,
        a00 * x3 + a01 * y3,
        a10 * x3 + a11 * y3,
    ]
}

impl<'a> LayoutEngine<'a> {
    pub(super) fn layout_canvas(
        &mut self,
        vectors: &[CanvasVector],
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        let (w, h) = measure(vectors);
        self.ensure_space(h)?;
        if self.cursor_y + h > self.max_y() && !self.no_break {
            return Err(PdfMakeError::InvalidDocument(
                "Content cannot fit on a page within the available space.".into(),
            ));
        }
        let offset = match style.alignment {
            Alignment::Right => self.area_width - w,
            Alignment::Center => (self.area_width - w) / 2.0,
            Alignment::Left | Alignment::Justify => 0.0,
        };
        let (x, y) = (self.area_left + offset, self.cursor_y);
        for v in vectors {
            if let Some(placed) = position(v, x, y) {
                self.push_item(PageItem::Vector(placed));
            }
        }
        self.cursor_y += h;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CanvasPoint;

    fn vector(json: &str) -> CanvasVector {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn measures_the_furthest_extent() {
        let vs = [
            vector(r#"{"type":"rect","x":10,"y":5,"w":100,"h":20}"#),
            vector(r#"{"type":"line","x1":0,"y1":40,"x2":50,"y2":0}"#),
            vector(r#"{"type":"ellipse","x":30,"y":30,"r1":20,"r2":15}"#),
            vector(r#"{"type":"path","d":"M 0 0 L 900 900"}"#),
        ];
        assert_eq!(measure(&vs), (110.0, 45.0));
    }

    #[test]
    fn paints_like_pdfmake() {
        let stroke = position(
            &vector(r#"{"type":"line","x1":0,"y1":0,"x2":10,"y2":0}"#),
            5.0,
            7.0,
        )
        .unwrap();
        assert_eq!(
            stroke.path,
            vec![PathOp::Move(5.0, 7.0), PathOp::Line(15.0, 7.0)]
        );
        assert_eq!(
            (stroke.fill.is_none(), stroke.stroke),
            (true, Some(Color::BLACK))
        );
        assert_eq!(stroke.line_width, 1.0);

        let both = position(
            &vector(r#"{"type":"rect","w":4,"h":4,"color":"red","lineColor":"blue"}"#),
            0.0,
            0.0,
        )
        .unwrap();
        assert!(matches!(both.fill, Some(Paint::Solid(_))) && both.stroke.is_some());

        let gradient = position(
            &vector(r#"{"type":"rect","x":1,"w":10,"h":4,"linearGradient":["red","blue"]}"#),
            0.0,
            0.0,
        )
        .unwrap();
        assert!(matches!(
            gradient.fill,
            Some(Paint::LinearGradient {
                x1: 1.0,
                x2: 11.0,
                ..
            })
        ));
        assert!(gradient.stroke.is_none());
    }

    #[test]
    fn closes_polylines_that_end_where_they_start() {
        let mut v = vector(r#"{"type":"polyline"}"#);
        v.points = Some(vec![
            CanvasPoint { x: 0.0, y: 0.0 },
            CanvasPoint { x: 5.0, y: 0.0 },
            CanvasPoint { x: 0.0, y: 0.0 },
        ]);
        assert_eq!(
            position(&v, 0.0, 0.0).unwrap().path.last(),
            Some(&PathOp::Close)
        );
    }

    #[test]
    fn parses_svg_paths_like_pdfkit() {
        let mut p = Vec::new();
        svg_path(&mut p, "M10,10 h5 v5 l-5-5zm1 1 Q 4 4 6 6 T 8 8");
        assert_eq!(p[0], PathOp::Move(10.0, 10.0));
        assert_eq!(p[1], PathOp::Line(15.0, 10.0));
        assert_eq!(p[2], PathOp::Line(15.0, 15.0));
        assert_eq!(p[3], PathOp::Line(10.0, 10.0));
        assert_eq!(p[4], PathOp::Close);
        // `m` after `z` is relative to the subpath start.
        assert_eq!(p[5], PathOp::Move(11.0, 11.0));
        assert_eq!(p.len(), 8);
        // Implicit lineto after moveto, numbers like "1.5.5" and "1e1".
        let mut q = Vec::new();
        svg_path(&mut q, "M0 0 1.5.5 1e1 2");
        assert_eq!(
            q,
            vec![
                PathOp::Move(0.0, 0.0),
                PathOp::Line(1.5, 0.5),
                PathOp::Line(10.0, 2.0)
            ]
        );
        // A half circle arc is split into two cubic segments.
        let mut a = Vec::new();
        svg_path(&mut a, "M0 0 A 10 10 0 0 1 20 0");
        assert_eq!(a.len(), 3);
        assert!(
            matches!(a[2], PathOp::Cubic(.., x, y) if (x - 20.0).abs() < 1e-4 && y.abs() < 1e-4)
        );
        // Errors stop parsing but keep what came before.
        let mut e = Vec::new();
        svg_path(&mut e, "M0 0 L 5 5 X 1 1");
        assert_eq!(e.len(), 2);
    }
}
