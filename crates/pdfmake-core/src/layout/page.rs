//! Laid-out pages and the items positioned on them.

use std::rc::Rc;

use crate::fonts::FontStyle;
use crate::layout::shaping::ShapedGlyph;
use crate::model::{
    AttachmentRef, Color, Decoration, DecorationStyle, LinkTargets, PageMargins, PageSize,
};

use super::canvas::{Fill, Paint, PathOp, PositionedVector};
use super::style::ResolvedStyle;

/// A positioned, shaped text span on a page (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedSpan {
    pub x: f32,
    pub y_baseline: f32,
    pub width: f32,
    /// Height and ascender of the whole line.
    pub height: f32,
    pub ascender: f32,
    /// Height and ascender of this span's own font and size (pdfmake's inline metrics).
    pub run_height: f32,
    pub run_ascender: f32,
    pub text: String,
    pub shaped: Vec<ShapedGlyph>,
    pub font_name: String,
    pub font_style: FontStyle,
    pub font_size: f32,
    pub color: Color,
    pub background: Option<Fill>,
    pub decoration: Option<Decoration>,
    pub decoration_style: DecorationStyle,
    pub decoration_color: Color,
    pub decoration_thickness: Option<f32>,
    pub opacity: f32,
    /// `sup` / `sub` offset of the glyphs from `y_baseline` (down is positive).
    pub baseline_shift: f32,
    /// A page number placeholder, replaced after layout.
    pub page_ref: Option<Box<PageRef>>,
}

/// The destination whose page number replaces a span's placeholder text, and the style the
/// number is shaped and aligned with.
#[derive(Debug, Clone)]
pub struct PageRef {
    pub target: Rc<str>,
    pub style: ResolvedStyle,
}

/// A stroked line segment (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedLine {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub width: f32,
    pub color: Color,
    /// `([dash, gap], phase)`.
    pub dash: Option<([f32; 2], f32)>,
}

/// A filled rectangle; `y` is the top edge (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Color,
    pub opacity: f32,
    /// A document `patterns` entry painted in `color`.
    pub pattern: Option<Rc<str>>,
}

/// A placed image/SVG; `y` is the top edge (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedImage {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Index into `LayoutResult::images`.
    pub image: usize,
    pub opacity: f32,
    /// Clip rectangle `[x, y, width, height]` (used by `cover`).
    pub clip: Option<[f32; 4]>,
}

/// An ellipse (list bullets); center coordinates are top-down PDF points.
#[derive(Debug, Clone)]
pub struct PositionedEllipse {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub fill: Option<Color>,
    pub stroke: Option<Color>,
    pub line_width: f32,
}

/// A link annotation; `rect` is `[x, y, width, height]` with `y` the top edge (top-down).
#[derive(Debug, Clone)]
pub struct LinkArea {
    pub rect: [f32; 4],
    pub targets: Rc<LinkTargets>,
}

/// A named destination (`id` of a text node) at a top-down point of its page.
#[derive(Debug, Clone)]
pub struct NamedDestination {
    pub name: String,
    pub x: f32,
    pub y: f32,
}

/// A PDF outline (bookmark) entry: the first line of a text node with `outline`, at the
/// top-down point of its first inline.
#[derive(Debug, Clone)]
pub struct OutlineEntry {
    /// The node's `id`, for entries nested in this one.
    pub id: Option<String>,
    pub parent_id: Option<String>,
    pub title: String,
    pub expanded: bool,
    pub x: f32,
    pub y: f32,
}

/// A file attachment annotation (pdfkit `fileAnnotation`); `rect` is `[x, y, width, height]`
/// with `y` the top edge (top-down).
#[derive(Debug, Clone)]
pub struct PositionedAttachment {
    pub rect: [f32; 4],
    pub file: AttachmentRef,
    /// `Name`: the icon.
    pub icon: Option<String>,
    /// `linkToFile` on an image: pdfkit's empty appearance with this `BBox` (top-down values,
    /// as pdfmake passes them).
    pub appearance_bbox: Option<[f32; 4]>,
}

/// A drawable item on a page; items are painted in order. `Link`, `Destination`,
/// `Outline` and `Attachment` are not painted: they become annotations, named destinations
/// and outline entries.
#[derive(Debug, Clone)]
pub enum PageItem {
    Text(PositionedSpan),
    Line(PositionedLine),
    Rect(PositionedRect),
    Image(PositionedImage),
    Ellipse(PositionedEllipse),
    /// A `canvas` vector.
    Vector(PositionedVector),
    Link(LinkArea),
    Destination(NamedDestination),
    Outline(OutlineEntry),
    Attachment(PositionedAttachment),
}

impl PageItem {
    /// Moves the item down by `dy` (a table cell's `verticalAlignment`).
    pub(super) fn translate_y(&mut self, dy: f32) {
        match self {
            PageItem::Text(s) => s.y_baseline += dy,
            PageItem::Line(l) => {
                l.y1 += dy;
                l.y2 += dy;
            }
            PageItem::Rect(r) => r.y += dy,
            PageItem::Image(i) => {
                i.y += dy;
                if let Some(c) = i.clip.as_mut() {
                    c[1] += dy;
                }
            }
            PageItem::Ellipse(e) => e.cy += dy,
            PageItem::Vector(v) => {
                for op in &mut v.path {
                    match op {
                        PathOp::Move(_, y) | PathOp::Line(_, y) => *y += dy,
                        PathOp::Cubic(_, y1, _, y2, _, y) => {
                            *y1 += dy;
                            *y2 += dy;
                            *y += dy;
                        }
                        PathOp::Rect(_, y, _, _) => *y += dy,
                        PathOp::Close => {}
                    }
                }
                if let Some(Paint::LinearGradient { y1, y2, .. }) = v.fill.as_mut() {
                    *y1 += dy;
                    *y2 += dy;
                }
            }
            PageItem::Link(l) => l.rect[1] += dy,
            PageItem::Destination(d) => d.y += dy,
            PageItem::Outline(o) => o.y += dy,
            PageItem::Attachment(a) => a.rect[1] += dy,
        }
    }
}

/// A laid-out page ready for PDF rendering.
#[derive(Debug, Clone)]
pub struct LaidOutPage {
    pub size: PageSize,
    pub margins: PageMargins,
    /// Index of the section this page belongs to (0 when `sections` is unused).
    pub section: usize,
    pub items: Vec<PageItem>,
    /// Y where body flow starts on this page (below repeated table headers).
    pub(crate) flow_top: f32,
    /// Lowest y at which flow left this page for the next one (pdfmake `pageBreak.prevY`);
    /// reset when a table row starts, so a split row's frame can end below its content.
    pub(crate) break_y: Option<f32>,
    /// Drawn over everything else on the page.
    pub watermark: Option<PositionedWatermark>,
}

/// A page watermark: `span` is placed unrotated (centered on the page) and drawn rotated
/// by `angle` degrees (clockwise) around the page center.
#[derive(Debug, Clone)]
pub struct PositionedWatermark {
    pub span: PositionedSpan,
    pub angle: f32,
}

impl LaidOutPage {
    pub(super) fn new(size: PageSize, margins: PageMargins, section: usize) -> Self {
        Self {
            size,
            margins,
            section,
            items: Vec::new(),
            flow_top: margins.top,
            break_y: None,
            watermark: None,
        }
    }

    pub fn spans(&self) -> impl Iterator<Item = &PositionedSpan> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Text(s) => Some(s),
            _ => None,
        })
    }

    pub fn lines(&self) -> impl Iterator<Item = &PositionedLine> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Line(l) => Some(l),
            _ => None,
        })
    }

    pub fn rects(&self) -> impl Iterator<Item = &PositionedRect> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Rect(r) => Some(r),
            _ => None,
        })
    }

    pub fn images(&self) -> impl Iterator<Item = &PositionedImage> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Image(img) => Some(img),
            _ => None,
        })
    }

    pub fn vectors(&self) -> impl Iterator<Item = &PositionedVector> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Vector(v) => Some(v),
            _ => None,
        })
    }

    pub fn links(&self) -> impl Iterator<Item = &LinkArea> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Link(l) => Some(l),
            _ => None,
        })
    }

    pub fn attachments(&self) -> impl Iterator<Item = &PositionedAttachment> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Attachment(a) => Some(a),
            _ => None,
        })
    }

    pub fn destinations(&self) -> impl Iterator<Item = &NamedDestination> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Destination(d) => Some(d),
            _ => None,
        })
    }

    pub fn outlines(&self) -> impl Iterator<Item = &OutlineEntry> {
        self.items.iter().filter_map(|i| match i {
            PageItem::Outline(o) => Some(o),
            _ => None,
        })
    }
}
