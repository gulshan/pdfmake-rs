//! Document-level layout: sections, the body passes, page references, and headers, footers,
//! backgrounds and watermarks.

use std::collections::{HashMap, HashSet};

use crate::callbacks::{NodeInfo, PageInfo};
use crate::fonts::FontRegistry;
use crate::model::{
    Alignment, CallbackId, Color, ColorSpec, ContentNode, DecorationStyle, Dimension,
    DocumentDefinition, DynamicContent, Inheritable, NodeKind, PageMargins, PageOrientation,
    PageSize, PageSizeSpec, UnbreakableOverflowPolicy, Watermark, WatermarkSpec,
};
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

use super::engine::LayoutEngine;
use super::page::{LaidOutPage, PageItem, PositionedSpan, PositionedWatermark};
use super::style::ResolvedStyle;
use super::{LayoutOptions, SharedImages};

/// Per-section header/footer/background override.
#[derive(Clone, Copy, Default)]
pub(super) enum Slot<'a> {
    /// Not set on the section: use the document-level value.
    #[default]
    Unset,
    /// Explicit `null`: nothing.
    Off,
    Set(&'a DynamicContent),
}

impl<'a> Slot<'a> {
    /// Resolves a section property (`"inherit"` copies the previous section's slot).
    pub(super) fn from_section(
        value: &'a Option<Option<DynamicContent>>,
        previous: Slot<'a>,
    ) -> Self {
        match value {
            None => Slot::Unset,
            Some(None) => Slot::Off,
            Some(Some(dc)) if dc.as_str() == Some("inherit") => previous,
            Some(Some(dc)) => Slot::Set(dc),
        }
    }

    pub(super) fn or_document(self, doc: Option<&'a DynamicContent>) -> Option<&'a DynamicContent> {
        match self {
            Slot::Unset => doc,
            Slot::Off => None,
            Slot::Set(dc) => Some(dc),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct SectionSlots<'a> {
    pub(super) header: Slot<'a>,
    pub(super) footer: Slot<'a>,
    pub(super) background: Slot<'a>,
    pub(super) watermark: MarkSlot<'a>,
}

/// Per-section watermark override (see [`Slot`]).
#[derive(Clone, Copy, Default)]
pub(super) enum MarkSlot<'a> {
    #[default]
    Unset,
    Off,
    Set(&'a WatermarkSpec),
}

impl<'a> MarkSlot<'a> {
    pub(super) fn from_section(value: &'a Option<Option<WatermarkSpec>>, previous: Self) -> Self {
        match value {
            None => Self::Unset,
            Some(None) => Self::Off,
            Some(Some(w)) if w.is_inherit() => previous,
            Some(Some(w)) => Self::Set(w),
        }
    }

    pub(super) fn or_document(self, doc: Option<&'a WatermarkSpec>) -> Option<&'a WatermarkSpec> {
        match self {
            Self::Unset => doc,
            Self::Off => None,
            Self::Set(w) => Some(w),
        }
    }
}

/// Applies a page orientation the way pdfmake does (only swaps when needed).
pub(super) fn with_orientation(size: PageSize, orientation: PageOrientation) -> PageSize {
    let landscape = size.width > size.height;
    match orientation {
        PageOrientation::Landscape if !landscape => PageSize {
            width: size.height,
            height: size.width,
        },
        PageOrientation::Portrait if landscape => PageSize {
            width: size.height,
            height: size.width,
        },
        _ => size,
    }
}

pub(super) type BodyLayout<'a> = (Vec<LaidOutPage>, Vec<NodeRecord>, Vec<SectionSlots<'a>>);

pub(super) fn layout_body<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    forced: &HashSet<usize>,
    base: &ResolvedStyle,
    images: &SharedImages,
) -> Result<BodyLayout<'a>, PdfMakeError> {
    let default_orientation = doc.page_orientation.unwrap_or(PageOrientation::Portrait);
    let default_page_size = with_orientation(
        doc.page_size
            .as_ref()
            .map(|s| s.resolve(PageOrientation::Portrait))
            .unwrap_or_else(PageSize::a4),
        default_orientation,
    );
    let default_margins = doc
        .page_margins
        .as_ref()
        .map(|m| m.resolve())
        .unwrap_or_default();

    let mut engine = LayoutEngine::new(
        fonts,
        vfs,
        doc.styles.as_ref(),
        doc.unbreakable_overflow.unwrap_or_default(),
        opts,
        default_page_size,
        default_margins,
    );
    // Node records (text, positions) only feed `pageBreakBefore`.
    engine.track = doc.page_break_before.is_some();
    engine.forced = forced.clone();
    engine.images = images.clone();
    engine.doc_images = doc.images.as_ref();

    let mut sections: Vec<SectionSlots<'a>> = vec![SectionSlots::default()];
    for node in doc.content.as_slice() {
        let section = match node {
            ContentNode::Object(o) => match o.kind {
                NodeKind::Section(ref s) => Some((o.as_ref(), s.as_ref())),
                _ => None,
            },
            _ => None,
        };
        let Some((obj, props)) = section else {
            if engine.pages.is_empty() {
                engine
                    .pages
                    .push(LaidOutPage::new(default_page_size, default_margins, 0));
            }
            engine.layout_node(node, base)?;
            continue;
        };

        // pdfmake processSection: start a new page unless the current one is empty.
        let current = engine.pages.get(engine.current_page);
        if current.is_none_or(|p| !p.items.is_empty()) {
            let size = match &props.page_size {
                Some(PageSizeSpec::Name(n)) if n == "inherit" => current.map(|p| p.size),
                Some(spec) => Some(spec.resolve(PageOrientation::Portrait)),
                None => None,
            }
            .unwrap_or(default_page_size);
            let size = match obj.props.page_orientation {
                Some(Inheritable::Value(o)) => with_orientation(size, o),
                Some(Inheritable::Inherit(_)) => match current {
                    Some(p) if p.size.width > p.size.height => {
                        with_orientation(size, PageOrientation::Landscape)
                    }
                    Some(_) => with_orientation(size, PageOrientation::Portrait),
                    None => size,
                },
                None => size,
            };
            let margins = match &props.page_margins {
                Some(Inheritable::Inherit(_)) => current.map(|p| p.margins),
                Some(Inheritable::Value(m)) => Some(m.resolve()),
                None => None,
            }
            .unwrap_or(default_margins);
            let previous = current.map(|p| sections[p.section]).unwrap_or_default();
            sections.push(SectionSlots {
                header: Slot::from_section(&props.header, previous.header),
                footer: Slot::from_section(&props.footer, previous.footer),
                background: Slot::from_section(&props.background, previous.background),
                watermark: MarkSlot::from_section(&props.watermark, previous.watermark),
            });

            engine.set_geometry(size, margins);
            engine.section = sections.len() - 1;
            if engine.pages.is_empty() {
                engine
                    .pages
                    .push(LaidOutPage::new(size, margins, engine.section));
                engine.current_page = 0;
                engine.cursor_y = margins.top;
            } else {
                engine.current_page = engine.pages.len() - 1;
                engine.new_page()?;
            }
        }
        engine.layout_node(&props.content, base)?;
    }
    if engine.pages.is_empty() {
        engine
            .pages
            .push(LaidOutPage::new(default_page_size, default_margins, 0));
    }

    Ok((engine.pages, engine.records, sections))
}

pub(super) fn build_node_infos(pages: &[LaidOutPage], records: &[NodeRecord]) -> Vec<NodeInfo> {
    records
        .iter()
        .map(|rec| {
            let mut info = rec.info.clone();
            info.page_numbers = (rec.start_page..=rec.end_page).map(|p| p + 1).collect();
            info.pages = pages.len();
            info
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DynamicKind {
    Header,
    Footer,
    Background,
}

/// Replaces page number placeholders with the page numbers, moved like pdfmake's
/// `preparePageNodeRefLine`: right-aligned text keeps its right edge, centered text its
/// center. A link on the placeholder shrinks to the number.
pub(super) fn resolve_page_refs<'a>(
    pages: &mut [LaidOutPage],
    first_page: &HashMap<String, usize>,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
) -> Result<(), PdfMakeError> {
    let has_refs = |p: &LaidOutPage| p.spans().any(|s| s.page_ref.is_some());
    let Some(first) = pages.first() else {
        return Ok(());
    };
    if !pages.iter().any(has_refs) {
        return Ok(());
    }
    let engine = LayoutEngine::new(
        fonts,
        vfs,
        None,
        UnbreakableOverflowPolicy::AllowBreak,
        opts,
        first.size,
        first.margins,
    );
    for page in pages.iter_mut() {
        for i in 0..page.items.len() {
            let PageItem::Text(span) = &mut page.items[i] else {
                continue;
            };
            let Some(page_ref) = span.page_ref.take() else {
                continue;
            };
            let number = first_page.get(&*page_ref.target).ok_or_else(|| {
                PdfMakeError::InvalidDocument(format!(
                    "Page reference id not found: {}",
                    page_ref.target
                ))
            })?;
            let text = number.to_string();
            let font = engine.font_for(&page_ref.style)?;
            let shaped = engine.shaped_run(&text, &page_ref.style, &font);
            let (old_x, old_w) = (span.x, span.width);
            let diff = old_w - shaped.width;
            span.x += match page_ref.style.alignment {
                Alignment::Right => diff,
                Alignment::Center => diff / 2.0,
                _ => 0.0,
            };
            span.width = shaped.width;
            span.shaped = shaped.glyphs.clone();
            span.text = text;
            let (x, width) = (span.x, span.width);
            if let Some(PageItem::Link(link)) = page.items.get_mut(i + 1) {
                if (link.rect[0] - old_x).abs() < 0.01 {
                    link.rect[0] = x;
                    link.rect[2] = width;
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_dynamic_content<'a>(
    doc: &'a DocumentDefinition,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    opts: LayoutOptions<'a>,
    base: &ResolvedStyle,
    images: &SharedImages,
    sections: &[SectionSlots<'a>],
    pages: &mut [LaidOutPage],
) -> Result<(), PdfMakeError> {
    let count = pages.len();
    let mut mark_engine: Option<LayoutEngine<'a>> = None;
    for (i, page) in pages.iter_mut().enumerate() {
        let (size, margins) = (page.size, page.margins);
        let slots = sections.get(page.section).copied().unwrap_or_default();
        let header = slots.header.or_document(doc.header.as_ref());
        let footer = slots.footer.or_document(doc.footer.as_ref());
        let background = slots.background.or_document(doc.background.as_ref());

        let ctx = DynamicCtx {
            doc,
            fonts,
            vfs,
            opts,
            base,
            images,
            page_index: i,
            page_count: count,
            size,
            margins,
        };
        if let Some(bg) = background {
            let items = ctx.layout(bg, DynamicKind::Background, 0.0)?;
            page.items.splice(0..0, items);
        }
        if let Some(h) = header {
            let items = ctx.layout(h, DynamicKind::Header, 0.0)?;
            page.items.extend(items);
        }
        if let Some(f) = footer {
            let items = ctx.layout(f, DynamicKind::Footer, size.height - margins.bottom)?;
            page.items.extend(items);
        }
        let mark = slots.watermark.or_document(doc.watermark.as_ref());
        if let Some(w) = mark.and_then(WatermarkSpec::options) {
            let engine = mark_engine.get_or_insert_with(|| {
                LayoutEngine::new(
                    fonts,
                    vfs,
                    doc.styles.as_ref(),
                    UnbreakableOverflowPolicy::AllowBreak,
                    opts,
                    size,
                    margins,
                )
            });
            page.watermark = Some(engine.watermark(&w, base, size)?);
        }
    }
    Ok(())
}

pub(super) struct DynamicCtx<'a, 'b> {
    pub(super) doc: &'a DocumentDefinition,
    pub(super) fonts: &'a FontRegistry,
    pub(super) vfs: &'a VirtualFileSystem,
    pub(super) opts: LayoutOptions<'a>,
    pub(super) base: &'b ResolvedStyle,
    pub(super) images: &'b SharedImages,
    pub(super) page_index: usize,
    pub(super) page_count: usize,
    pub(super) size: PageSize,
    pub(super) margins: PageMargins,
}

impl<'a> DynamicCtx<'a, '_> {
    pub(super) fn layout(
        &self,
        dc: &'a DynamicContent,
        kind: DynamicKind,
        y: f32,
    ) -> Result<Vec<PageItem>, PdfMakeError> {
        match dc {
            DynamicContent::Static(input) => self.layout_fixed(&input.as_slice(), y),
            DynamicContent::Callback(cb) => {
                let id = CallbackId(cb.cb_id);
                let node = if kind == DynamicKind::Background {
                    self.opts
                        .callbacks
                        .resolve_background(id, self.page_index + 1, self.size)?
                } else {
                    self.opts.callbacks.resolve_dynamic_content(
                        id,
                        self.page_index + 1,
                        self.page_count,
                        self.size,
                    )?
                };
                match node {
                    Some(n) => self.layout_fixed(&[&n], y),
                    None => Ok(Vec::new()),
                }
            }
            DynamicContent::Fn(f) => {
                let page = PageInfo {
                    current_page: self.page_index + 1,
                    page_count: self.page_count,
                    page_size: self.size,
                };
                match f(&page) {
                    Some(n) => self.layout_fixed(&[&n], y),
                    None => Ok(Vec::new()),
                }
            }
        }
    }

    /// Lays out nodes in a non-paginating area spanning the full page width at `y`.
    pub(super) fn layout_fixed<'n>(
        &self,
        nodes: &[&'n ContentNode],
        y: f32,
    ) -> Result<Vec<PageItem>, PdfMakeError>
    where
        'a: 'n,
    {
        let mut engine: LayoutEngine<'n> = LayoutEngine::new(
            self.fonts,
            self.vfs,
            self.doc.styles.as_ref(),
            UnbreakableOverflowPolicy::AllowBreak,
            self.opts,
            self.size,
            self.margins,
        );
        engine.fixed_area = true;
        engine.images = self.images.clone();
        engine.doc_images = self.doc.images.as_ref();
        engine.area_left = 0.0;
        engine.area_width = self.size.width.max(1.0);
        engine
            .pages
            .push(LaidOutPage::new(self.size, self.margins, 0));
        engine.cursor_y = y;
        for node in nodes {
            engine.layout_node(node, self.base)?;
        }
        Ok(std::mem::take(&mut engine.pages[0].items))
    }
}

/// Node bookkeeping for `pageBreakBefore`.
pub(super) struct NodeRecord {
    pub(super) key: usize,
    pub(super) info: NodeInfo,
    pub(super) start_page: usize,
    pub(super) end_page: usize,
    pub(super) has_explicit_break: bool,
}

impl<'a> LayoutEngine<'a> {
    /// pdfmake `addWatermark`: the text centered on the page, rotated by `angle` (default: the
    /// page diagonal), at the biggest font size whose rotated box fits the page unless a size
    /// is given. Only `font`, `bold` and `italics` style the text.
    pub(super) fn watermark(
        &self,
        w: &Watermark,
        base: &ResolvedStyle,
        size: PageSize,
    ) -> Result<PositionedWatermark, PdfMakeError> {
        let text = w.text.as_deref().unwrap_or_default();
        let mut style = base.clone();
        style.font = w.font.clone().unwrap_or_else(|| base.font.clone());
        style.bold = w.bold.unwrap_or(false);
        style.italics = w.italics.unwrap_or(false);
        style.character_spacing = 0.0;
        style.line_height = 1.0;
        let font = self.font_for(&style)?;
        let angle = w.angle.unwrap_or_else(|| {
            -((size.height as f64).atan2(size.width as f64).to_degrees() as f32)
        });
        let rad = angle as f64 * std::f64::consts::PI / -180.0;
        let (sin, cos) = (rad.sin().abs(), rad.cos().abs());
        let mut measure = |font_size: f64| {
            style.font_size = font_size as f32;
            let width = self.shaped_run(text, &style, &font).width as f64;
            let height = font.metrics.line_height_pt(style.font_size, 1.0) as f64;
            (width, height)
        };
        let font_size = match w.font_size {
            Some(Dimension::Fixed(v)) if v != 0.0 => v as f64,
            _ => {
                let (pw, ph) = (size.width as f64, size.height as f64);
                let (mut a, mut b) = (0.0f64, 1000.0f64);
                let mut c = (a + b) / 2.0;
                while (a - b).abs() > 1.0 {
                    let (tw, th) = measure(c);
                    let (rw, rh) = (th * sin + tw * cos, tw * sin + th * cos);
                    if rw > pw || (rw < pw && rh > ph) {
                        b = c;
                    } else if rw < pw {
                        a = c;
                    } else {
                        break;
                    }
                    c = (a + b) / 2.0;
                }
                c
            }
        };
        let (width, height) = measure(font_size);
        let shaped = self.shaped_run(text, &style, &font);
        let ascender = font.metrics.ascender_pt(style.font_size);
        let top = size.height / 2.0 - height as f32 / 2.0;
        let color = w
            .color
            .as_ref()
            .and_then(ColorSpec::color)
            .unwrap_or(Color::BLACK);
        Ok(PositionedWatermark {
            span: PositionedSpan {
                x: size.width / 2.0 - width as f32 / 2.0,
                y_baseline: top + ascender,
                width: width as f32,
                height: height as f32,
                ascender,
                run_height: height as f32,
                run_ascender: ascender,
                text: text.to_string(),
                shaped: shaped.glyphs.clone(),
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color,
                background: None,
                decoration: None,
                decoration_style: DecorationStyle::Solid,
                decoration_color: color,
                decoration_thickness: None,
                opacity: w.opacity.unwrap_or(0.6).clamp(0.0, 1.0),
                baseline_shift: 0.0,
                page_ref: None,
            },
            angle,
        })
    }
}
