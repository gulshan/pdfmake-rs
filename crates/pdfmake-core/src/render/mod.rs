mod files;
mod meta;
mod outline;
mod patterns;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::{
    ActionType, AnnotationFlags, AnnotationType, CidFontType, ColorSpaceOperand, FontFlags,
    FunctionShadingType, LineCapStyle, LineJoinStyle, SystemInfo, UnicodeCmap,
};
use pdf_writer::{Content, Filter, Finish, Name, Null, Pdf, Rect, Ref, Str, TextStr};
use subsetter::GlyphRemapper;
use ttf_parser::Face;

use crate::callbacks::CallbackResolver;
use crate::fonts::{FontMetrics, FontRegistry, FontSource, FontStyle};
use crate::images::{ImageData, ImagePixels};
use crate::layout::{LaidOutPage, LayoutResult, PageItem, Paint, PathOp, PositionedSpan};
use crate::model::{Decoration, DecorationStyle, DocumentDefinition};
use crate::standard_fonts::StandardFont;
use crate::vfs::VirtualFileSystem;
use crate::{Color, CreatePdfOptions, PdfMakeError};

/// Quantizes an opacity to an ExtGState key (per-mille).
fn opacity_key(opacity: f32) -> u16 {
    (opacity.clamp(0.0, 1.0) * 1000.0).round() as u16
}

fn maybe_compress(data: &[u8], compress: bool) -> (Vec<u8>, bool) {
    if compress {
        (compress_to_vec_zlib(data, 6), true)
    } else {
        (data.to_vec(), false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FontKey {
    family: String,
    style: FontStyle,
}

struct EmbeddedFont {
    bytes: Vec<u8>,
    metrics: FontMetrics,
    /// Original glyph id -> text it represents (empty: no ToUnicode entry).
    used_gids: BTreeMap<u16, String>,
    /// Old -> new glyph ids when the font was subset.
    remap: Option<GlyphRemapper>,
    /// Per original glyph id: CID in the embedded font and default horizontal advance (font
    /// units), filled for the used glyphs when the font is written (hot `TJ` lookups).
    cids: Vec<u16>,
    advances: Vec<u16>,
}

impl EmbeddedFont {
    fn cid(&self, gid: u16) -> u16 {
        self.remap.as_ref().and_then(|r| r.get(gid)).unwrap_or(gid)
    }
}

/// An operand written verbatim (a prebuilt `TJ` array).
struct RawOperand<'a>(&'a [u8]);

impl pdf_writer::Primitive for RawOperand<'_> {
    fn write(self, buf: &mut Vec<u8>) {
        buf.extend_from_slice(self.0);
    }
}

/// Builds the `TJ` array of `span`'s glyphs in `tj`: hex glyph runs (2 bytes per code for
/// standard fonts, 4 per CID for embedded ones: pdf-writer's literal strings escape the 0x00
/// high bytes of small CIDs as `\000`), with adjustments wherever the shaped advance
/// (kerning, character spacing, justification) differs from the glyph's default width.
fn write_tj(tj: &mut Vec<u8>, span: &PositionedSpan, kind: &FontKind) {
    tj.clear();
    tj.push(b'[');
    let mut open = false;
    for g in &span.shaped {
        if !open {
            tj.push(b'<');
            open = true;
        }
        let default = match kind {
            FontKind::Standard(font) => {
                push_hex_u8(tj, g.gid as u8);
                font.width(g.gid as u8) as f32 * span.font_size / 1000.0
            }
            FontKind::Embedded(font) => {
                let gid = g.gid as usize;
                push_hex_u16(tj, font.cids.get(gid).copied().unwrap_or(g.gid));
                font.advances.get(gid).copied().unwrap_or(0) as f32 * span.font_size
                    / font.metrics.units_per_em.max(1) as f32
            }
        };
        let adjust = tj_adjust(default, g.x_advance, span.font_size);
        if adjust.abs() > 0.01 {
            tj.extend_from_slice(b"> ");
            pdf_writer::Primitive::write(adjust, &mut *tj);
            tj.push(b' ');
            open = false;
        }
    }
    if open {
        tj.push(b'>');
    }
    tj.push(b']');
}

/// `TJ` adjustment (1/1000 em, positive moves left) turning a glyph's default advance into
/// the shaped one, rounded to 1/100 unit so f32 noise does not bloat the content stream.
fn tj_adjust(default: f32, advance: f32, font_size: f32) -> f32 {
    ((default - advance) / font_size * 100_000.0).round() / 100.0
}

/// pdfkit's link annotations (no border, printable): one per target of each link area. A
/// `linkToPage` beyond the last page is skipped.
fn write_link_annotations(
    pdf: &mut Pdf,
    alloc: &mut impl FnMut() -> Ref,
    page: &LaidOutPage,
    page_ids: &[Ref],
) -> Vec<Ref> {
    let page_h = page.size.height;
    let mut refs = Vec::new();
    for link in page.links() {
        let [x, y, w, h] = link.rect;
        let rect = Rect::new(x, page_h - y - h, x + w, page_h - y);
        let target_page = link
            .targets
            .page
            .and_then(|p| page_ids.get(p as usize - 1))
            .copied();
        let mut annotate = |pdf: &mut Pdf, write: &dyn Fn(&mut pdf_writer::writers::Annotation)| {
            let id = alloc();
            let mut annotation = pdf.annotation(id);
            annotation
                .subtype(AnnotationType::Link)
                .rect(rect)
                .border(0.0, 0.0, 0.0, None)
                .flags(AnnotationFlags::PRINT);
            write(&mut annotation);
            annotation.finish();
            refs.push(id);
        };
        if let Some(ref url) = link.targets.url {
            annotate(pdf, &|a| {
                a.action()
                    .action_type(ActionType::Uri)
                    .uri(Str(url.as_bytes()));
            });
        }
        if let Some(page_ref) = target_page {
            annotate(pdf, &|a| {
                a.insert(Name(b"Dest"))
                    .array()
                    .item(page_ref)
                    .item(Name(b"XYZ"))
                    .item(Null)
                    .item(Null)
                    .item(Null);
            });
        }
        if let Some(ref name) = link.targets.destination {
            annotate(pdf, &|a| {
                a.action()
                    .action_type(ActionType::GoTo)
                    .pair(Name(b"D"), Str(name.as_bytes()));
            });
        }
    }
    refs
}

/// pdfkit's `linearGradient` with evenly spaced stops: an axial shading pattern whose
/// function stitches one linear interpolation per pair of stops. `axis` is in PDF space.
fn write_linear_gradient(
    pdf: &mut Pdf,
    alloc: &mut impl FnMut() -> Ref,
    axis: [f32; 4],
    stops: &[Color],
) -> Ref {
    let rgb = |c: &Color| [c.r, c.g, c.b];
    let parts: Vec<Ref> = stops
        .windows(2)
        .map(|pair| {
            let id = alloc();
            pdf.exponential_function(id)
                .domain([0.0, 1.0])
                .c0(rgb(&pair[0]))
                .c1(rgb(&pair[1]))
                .n(1.0);
            id
        })
        .collect();
    let segments = parts.len();
    let function = alloc();
    pdf.stitching_function(function)
        .domain([0.0, 1.0])
        .functions(parts)
        .bounds((1..segments).map(|i| i as f32 / segments as f32))
        .encode((0..segments).flat_map(|_| [0.0, 1.0]));
    let pattern = alloc();
    let mut shading_pattern = pdf.shading_pattern(pattern);
    let mut shading = shading_pattern.function_shading();
    shading.shading_type(FunctionShadingType::Axial);
    shading.color_space().device_rgb();
    shading.coords(axis).function(function).extend([true, true]);
    shading.finish();
    shading_pattern.finish();
    pattern
}

/// A text decoration line centred on `y` (top-down coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
struct DecorationLine {
    x: f32,
    y: f32,
    width: f32,
    thickness: f32,
    color: Color,
    style: DecorationStyle,
    /// Font size of the group's biggest span (`double` line gap).
    font_size: f32,
}

impl DecorationLine {
    /// pdfmake `TextDecorator._drawDecoration` for each `decorationStyle`.
    fn draw(&self, content: &mut Content, page_h: f32) {
        let (x, y, w, lw) = (self.x, self.y, self.width, self.thickness);
        let c = self.color;
        // Top-down rectangle.
        let rect = |content: &mut Content, rx: f32, ry: f32, rw: f32, rh: f32| {
            content.rect(rx, page_h - ry - rh, rw, rh);
        };
        let clip = |content: &mut Content, rx: f32, ry: f32, rw: f32, rh: f32| {
            rect(content, rx, ry, rw, rh);
            content.clip_nonzero();
            content.end_path();
        };
        content.save_state();
        match self.style {
            DecorationStyle::Double => {
                let gap = 0.5f32.max(lw).max(self.font_size * 0.15);
                content.set_fill_rgb(c.r, c.g, c.b);
                rect(content, x, y - lw / 2.0, w, lw / 2.0);
                content.fill_nonzero();
                rect(content, x, y + gap - lw / 2.0, w, lw / 2.0);
                content.fill_nonzero();
            }
            DecorationStyle::Dashed => {
                let count = (w / (3.96 + 2.84)).ceil() as usize;
                clip(content, x, y, w, lw);
                content.set_fill_rgb(c.r, c.g, c.b);
                let mut dx = x;
                for _ in 0..count {
                    rect(content, dx, y - lw / 2.0, 3.96, lw);
                    content.fill_nonzero();
                    dx += 3.96 + 2.84;
                }
            }
            DecorationStyle::Dotted => {
                let count = if lw > 0.0 {
                    (w / (lw * 3.0)).ceil() as usize
                } else {
                    0
                };
                clip(content, x, y, w, lw);
                content.set_fill_rgb(c.r, c.g, c.b);
                let mut dx = x;
                for _ in 0..count {
                    rect(content, dx, y - lw / 2.0, lw, lw);
                    content.fill_nonzero();
                    dx += lw * 3.0;
                }
            }
            DecorationStyle::Wavy => {
                let (sh, sv) = (0.7f32, 1.0f32);
                let count = (w / (sh * 2.0)).ceil() as usize + 1;
                clip(content, x, y - sv, w, 2.0 * sv);
                content.set_line_width(lw / 3.0);
                let py = |v: f32| page_h - v;
                let mut wx = x - 1.0;
                content.move_to(wx, py(y));
                for _ in 0..count {
                    content.cubic_to(
                        wx + sh,
                        py(y - sv),
                        wx + sh * 2.0,
                        py(y - sv),
                        wx + sh * 3.0,
                        py(y),
                    );
                    content.cubic_to(
                        wx + sh * 4.0,
                        py(y + sv),
                        wx + sh * 5.0,
                        py(y + sv),
                        wx + sh * 6.0,
                        py(y),
                    );
                    wx += sh * 6.0;
                }
                content.set_stroke_rgb(c.r, c.g, c.b);
                content.stroke();
            }
            _ => {
                content.set_fill_rgb(c.r, c.g, c.b);
                rect(content, x, y - lw / 2.0, w, lw);
                content.fill_nonzero();
            }
        }
        content.restore_state();
    }
}

/// pdfmake's `TextDecorator`: consecutive spans on a line with the same decoration, style,
/// colour and thickness form one group, drawn with the metrics of its biggest span. Returns
/// each group's line, keyed by the index of its last span so it is drawn right after that
/// span's text.
fn decoration_groups(items: &[PageItem]) -> HashMap<usize, DecorationLine> {
    const EPS: f32 = 0.01;
    struct Group<'s> {
        kind: Decoration,
        first: &'s PositionedSpan,
        big: &'s PositionedSpan,
        width: f32,
        end: f32,
        last: usize,
    }
    let mut out = HashMap::new();
    let mut group: Option<Group> = None;
    let flush = |g: Option<Group>, out: &mut HashMap<usize, DecorationLine>| {
        let Some(g) = g else {
            return;
        };
        let ascent = g.big.run_ascender;
        let descent = g.big.run_height - ascent;
        let y = g.first.y_baseline
            + g.first.baseline_shift
            + match g.kind {
                Decoration::Underline => descent * 0.45,
                Decoration::Overline => -ascent * 0.85,
                Decoration::LineThrough => -ascent * 0.25,
                _ => return,
            };
        let thickness = g
            .first
            .decoration_thickness
            .unwrap_or(0.5 + ((g.big.font_size - 8.0).max(0.0) / 2.0).floor() * 0.12);
        out.insert(
            g.last,
            DecorationLine {
                x: g.first.x,
                y,
                width: g.width,
                thickness,
                color: g.first.decoration_color,
                style: g.first.decoration_style,
                font_size: g.big.font_size,
            },
        );
    };
    for (idx, item) in items.iter().enumerate() {
        let span = match item {
            PageItem::Text(span) => span,
            // Not drawn: they do not end a line's decoration.
            PageItem::Link(_) | PageItem::Destination(_) | PageItem::Outline(_) => continue,
            _ => {
                flush(group.take(), &mut out);
                continue;
            }
        };
        let Some(kind) = span.decoration else {
            flush(group.take(), &mut out);
            continue;
        };
        let joins = group.as_ref().is_some_and(|g| {
            g.kind == kind
                && g.first.decoration_color == span.decoration_color
                && g.first.decoration_style == span.decoration_style
                && g.first.decoration_thickness == span.decoration_thickness
                && (g.first.y_baseline - span.y_baseline).abs() < EPS
                && (g.end - span.x).abs() < EPS
        });
        if joins {
            let g = group.as_mut().expect("joined a group");
            if span.font_size > g.big.font_size {
                g.big = span;
            }
            g.width += span.width;
            g.end = span.x + span.width;
            g.last = idx;
        } else {
            flush(group.take(), &mut out);
            group = Some(Group {
                kind,
                first: span,
                big: span,
                width: span.width,
                end: span.x + span.width,
                last: idx,
            });
        }
    }
    flush(group, &mut out);
    out
}

/// Appends `v` as two uppercase hex digits.
fn push_hex_u8(buf: &mut Vec<u8>, v: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    buf.extend_from_slice(&[HEX[(v >> 4) as usize], HEX[(v & 0xF) as usize]]);
}

/// Appends `v` as four uppercase hex digits.
fn push_hex_u16(buf: &mut Vec<u8>, v: u16) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    buf.extend_from_slice(&[
        HEX[(v >> 12) as usize],
        HEX[(v >> 8 & 0xF) as usize],
        HEX[(v >> 4 & 0xF) as usize],
        HEX[(v & 0xF) as usize],
    ]);
}

enum FontKind {
    /// A standard 14 font: not embedded, text in single-byte character codes.
    Standard(&'static StandardFont),
    Embedded(Box<EmbeddedFont>),
}

struct FontResource {
    pdf_name: String,
    font_ref: Ref,
    kind: FontKind,
}

/// Deterministic 6-letter subset tag derived from the glyph set.
fn subset_tag(gids: &BTreeMap<u16, String>, name: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name
        .bytes()
        .chain(gids.keys().flat_map(|g| g.to_be_bytes()))
    {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (0..6)
        .map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char)
        .collect()
}

/// Renders a laid-out document into PDF bytes using `pdf-writer`.
pub fn render_pdf(
    doc: &DocumentDefinition,
    layout: &LayoutResult,
    fonts: &FontRegistry,
    vfs: &VirtualFileSystem,
    options: &CreatePdfOptions,
    callbacks: &dyn CallbackResolver,
) -> Result<Vec<u8>, PdfMakeError> {
    let compress = doc.compress.unwrap_or(true);
    let encrypting = doc.user_password.is_some() || doc.owner_password.is_some();
    let mut pdf = Pdf::new();
    let settings = meta::DocSettings::new(doc, encrypting);
    pdf.set_version(settings.version.0, settings.version.1);

    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);
    let mut next_id = 3i32;
    let mut alloc = || {
        let r = Ref::new(next_id);
        next_id += 1;
        r
    };

    // Distinct opacities (fills and images) -> ExtGState resources
    let mut gs_map: BTreeMap<u16, (String, Ref)> = BTreeMap::new();
    let mut vector_gs: BTreeMap<(u16, u16), (String, Ref)> = BTreeMap::new();
    let mut used_images: BTreeSet<usize> = BTreeSet::new();
    for page in &layout.pages {
        let opacities = page
            .rects()
            .map(|r| r.opacity)
            .chain(page.images().map(|i| i.opacity))
            .chain(page.spans().map(|s| s.opacity))
            .chain(page.watermark.iter().map(|w| w.span.opacity));
        for o in opacities {
            let k = opacity_key(o);
            if k < 1000 && !gs_map.contains_key(&k) {
                let name = format!("GS{}", gs_map.len() + 1);
                gs_map.insert(k, (name, alloc()));
            }
        }
        used_images.extend(page.images().map(|i| i.image));
        // Canvas vectors set fill (`ca`) and stroke (`CA`) opacity separately.
        for v in page.vectors() {
            let k = (opacity_key(v.fill_opacity), opacity_key(v.stroke_opacity));
            if k != (1000, 1000) && !vector_gs.contains_key(&k) {
                let name = format!("GV{}", vector_gs.len() + 1);
                vector_gs.insert(k, (name, alloc()));
            }
        }
    }

    // Collect distinct fonts (in order of first use) and used glyphs across all pages
    let mut font_list: Vec<(FontKey, FontResource)> = Vec::new();
    let mut font_index: HashMap<FontKey, usize> = HashMap::new();
    let mut last_font: Option<usize> = None;
    for page in &layout.pages {
        for span in page.spans().chain(page.watermark.iter().map(|w| &w.span)) {
            let idx = match last_font {
                Some(i)
                    if font_list[i].0.style == span.font_style
                        && font_list[i].0.family == span.font_name =>
                {
                    i
                }
                _ => {
                    let key = FontKey {
                        family: span.font_name.clone(),
                        style: span.font_style,
                    };
                    match font_index.get(&key) {
                        Some(&i) => i,
                        None => {
                            let pdf_name = format!("F{}", font_list.len() + 1);
                            let font_ref = alloc();
                            let kind = match fonts.resolve(&key.family, key.style, vfs)? {
                                FontSource::File { bytes, .. } => {
                                    FontKind::Embedded(Box::new(EmbeddedFont {
                                        bytes: bytes.to_vec(),
                                        metrics: FontMetrics::parse(bytes)?,
                                        used_gids: BTreeMap::new(),
                                        remap: None,
                                        cids: Vec::new(),
                                        advances: Vec::new(),
                                    }))
                                }
                                FontSource::Standard(font) => FontKind::Standard(font),
                            };
                            font_index.insert(key.clone(), font_list.len());
                            font_list.push((
                                key,
                                FontResource {
                                    pdf_name,
                                    font_ref,
                                    kind,
                                },
                            ));
                            font_list.len() - 1
                        }
                    }
                }
            };
            last_font = Some(idx);
            if let FontKind::Embedded(f) = &mut font_list[idx].1.kind {
                for g in &span.shaped {
                    // The first glyph with text for a gid wins; build the text only then.
                    match f.used_gids.entry(g.gid) {
                        std::collections::btree_map::Entry::Vacant(e) => {
                            e.insert(g.unicode().map(|u| u.into_owned()).unwrap_or_default());
                        }
                        std::collections::btree_map::Entry::Occupied(mut e) => {
                            if e.get().is_empty() {
                                if let Some(u) = g.unicode() {
                                    *e.get_mut() = u.into_owned();
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Page objects are allocated up front: links and destinations refer to any page.
    let page_ids: Vec<Ref> = layout.pages.iter().map(|_| alloc()).collect();
    // Named destinations (first line of each text node with an `id`); a name repeated, for
    // example by a header on every page, keeps its first occurrence. Sorted for the name tree.
    let mut destinations: BTreeMap<&[u8], (Ref, usize, f32, f32)> = BTreeMap::new();
    for (page_idx, page) in layout.pages.iter().enumerate() {
        for d in page.destinations() {
            if !destinations.contains_key(d.name.as_bytes()) {
                destinations.insert(d.name.as_bytes(), (alloc(), page_idx, d.x, d.y));
            }
        }
    }

    let outlines = outline::write(&mut pdf, &mut alloc, layout, &page_ids);
    let files = files::EmbeddedFiles::collect(doc, layout, vfs, &mut alloc)?;
    let (embedded_tree, associated_files) = files.catalog_entries();

    // Write Catalog & Document Info
    let catalog_refs = meta::write_catalog_objects(&mut pdf, &mut alloc, doc, &settings, compress);
    {
        let print_action = options.open_action_as_print.then(&mut alloc);
        let mut catalog = pdf.catalog(catalog_id);
        catalog.pages(pages_id);
        if let Some(ref lang) = doc.language {
            catalog.lang(TextStr(lang));
        }
        if let Some(outlines) = outlines {
            // pdfkit: documents with an outline open with it shown.
            catalog.outlines(outlines);
            catalog.page_mode(pdf_writer::types::PageMode::UseOutlines);
        }
        let entries: [(&[u8], Option<Ref>); 4] = [
            (b"MarkInfo", catalog_refs.mark_info),
            (b"StructTreeRoot", catalog_refs.struct_tree_root),
            (b"ViewerPreferences", catalog_refs.viewer_preferences),
            (b"Metadata", catalog_refs.metadata),
        ];
        for (key, r) in entries {
            if let Some(r) = r {
                catalog.pair(Name(key), r);
            }
        }
        if let Some(intent) = catalog_refs.output_intent {
            catalog.insert(Name(b"OutputIntents")).array().item(intent);
        }
        if !destinations.is_empty() || !embedded_tree.is_empty() {
            let mut names = catalog.names();
            if !destinations.is_empty() {
                let mut tree = names.destinations();
                let mut entries = tree.names();
                for (name, (r, ..)) in &destinations {
                    entries.insert(Str(name), *r);
                }
            }
            if !embedded_tree.is_empty() {
                let mut tree = names.embedded_files();
                let mut entries = tree.names();
                for (name, r) in &embedded_tree {
                    entries.insert(Str(name.as_bytes()), *r);
                }
            }
        }
        if !associated_files.is_empty() {
            catalog
                .insert(Name(b"AF"))
                .array()
                .items(associated_files.iter().copied());
        }
        if encrypting {
            // AES-256 (R6) is an Adobe extension level 8 feature of PDF 1.7.
            let mut ext = catalog.insert(Name(b"Extensions")).dict();
            ext.insert(Name(b"ADBE"))
                .dict()
                .pair(Name(b"BaseVersion"), Name(b"1.7"))
                .pair(Name(b"ExtensionLevel"), 8);
            ext.finish();
        }
        if let Some(action_ref) = print_action {
            catalog.pair(Name(b"OpenAction"), action_ref);
            catalog.finish();
            pdf.indirect(action_ref)
                .dict()
                .pair(Name(b"Type"), Name(b"Action"))
                .pair(Name(b"S"), Name(b"Named"))
                .pair(Name(b"N"), Name(b"Print"));
        }
    }
    files.write(&mut pdf, compress);
    for (r, page_idx, x, y) in destinations.values() {
        let page_h = layout.pages[*page_idx].size.height;
        pdf.destination(*r)
            .page(page_ids[*page_idx])
            .xyz(*x, page_h - y, None);
    }
    for (&k, (_, gs_ref)) in &gs_map {
        pdf.ext_graphics(*gs_ref)
            .non_stroking_alpha(k as f32 / 1000.0)
            .stroking_alpha(k as f32 / 1000.0);
    }
    for (&(fill, stroke), (_, gs_ref)) in &vector_gs {
        pdf.ext_graphics(*gs_ref)
            .non_stroking_alpha(fill as f32 / 1000.0)
            .stroking_alpha(stroke as f32 / 1000.0);
    }
    let mut pattern_count = 0usize;
    let mut tiling = patterns::TilingPatterns::new(doc.patterns.as_ref(), compress);
    if let Some(ref info) = doc.info {
        meta::write_info(&mut pdf, &mut alloc, info);
    }

    // Write Font objects (subset to the used glyphs)
    for (_, res) in font_list.iter_mut() {
        match &mut res.kind {
            FontKind::Standard(font) => {
                let mut type1 = pdf.type1_font(res.font_ref);
                type1.base_font(Name(font.name.as_bytes()));
                if !font.builtin_encoding {
                    type1.encoding_predefined(Name(b"WinAnsiEncoding"));
                }
            }
            FontKind::Embedded(font) => {
                let cid_set = settings.subset.is_some_and(meta::Subset::needs_cid_set);
                write_embedded_font(&mut pdf, &mut alloc, res.font_ref, font, compress, cid_set)?;
            }
        }
    }

    // Write image XObjects
    let mut image_res: BTreeMap<usize, (String, Ref)> = BTreeMap::new();
    for &idx in &used_images {
        let data = layout
            .images
            .get(idx)
            .ok_or_else(|| PdfMakeError::Render(format!("missing image {idx}")))?;
        let r = write_image(&mut pdf, &mut alloc, data, compress)?;
        image_res.insert(idx, (format!("Im{}", idx + 1), r));
    }

    // Write Pages
    let mut tj: Vec<u8> = Vec::new();
    let mut page_refs = Vec::with_capacity(layout.pages.len());
    let total_pages = layout.pages.len().max(1);
    for (page_idx, page) in layout.pages.iter().enumerate() {
        let page_id = page_ids[page_idx];
        let content_id = alloc();
        page_refs.push(page_id);
        let page_h = page.size.height;
        // Gradient fills of canvas vectors on this page: (resource name, pattern).
        let mut page_patterns: Vec<(String, Ref)> = Vec::new();
        tiling.page.clear();

        let mut content = Content::new();
        // Graphics state set outside `q`/`Q` in this content stream.
        let mut cur_fill: Option<(f32, f32, f32)> = None;
        let mut cur_stroke: Option<(f32, f32, f32)> = None;
        let mut cur_line_width: Option<f32> = None;
        let mut cur_dash: Option<([f32; 2], f32)> = None;
        let mut cur_font: Option<(usize, f32)> = None;
        let decorations = decoration_groups(&page.items);
        for (item_idx, item) in page.items.iter().enumerate() {
            let span = match item {
                PageItem::Text(span) => span,
                PageItem::Line(l) => {
                    // Stroke color and width are only set by lines outside `q`/`Q`, so they
                    // are emitted when they change.
                    let stroke = (l.color.r, l.color.g, l.color.b);
                    if cur_stroke != Some(stroke) {
                        content.set_stroke_rgb(stroke.0, stroke.1, stroke.2);
                        cur_stroke = Some(stroke);
                    }
                    if cur_line_width != Some(l.width) {
                        content.set_line_width(l.width);
                        cur_line_width = Some(l.width);
                    }
                    if cur_dash != l.dash {
                        match l.dash {
                            Some((array, phase)) => content.set_dash_pattern(array, phase),
                            None => content.set_dash_pattern([], 0.0),
                        };
                        cur_dash = l.dash;
                    }
                    content.move_to(l.x1, page_h - l.y1);
                    content.line_to(l.x2, page_h - l.y2);
                    content.stroke();
                    continue;
                }
                PageItem::Rect(r) => {
                    content.save_state();
                    if let Some((name, _)) = gs_map.get(&opacity_key(r.opacity)) {
                        content.set_parameters(Name(name.as_bytes()));
                    }
                    let pattern = r.pattern.as_deref();
                    tiling.set_fill(&mut content, r.color, pattern, &mut pdf, &mut alloc, page_h);
                    content.rect(r.x, page_h - r.y - r.height, r.width, r.height);
                    content.fill_nonzero();
                    content.restore_state();
                    continue;
                }
                PageItem::Ellipse(e) => {
                    // Four cubic Bézier arcs.
                    const K: f32 = 0.552_284_8;
                    let (cx, cy) = (e.cx, page_h - e.cy);
                    let (ox, oy) = (e.rx * K, e.ry * K);
                    content.save_state();
                    content.move_to(cx + e.rx, cy);
                    content.cubic_to(cx + e.rx, cy + oy, cx + ox, cy + e.ry, cx, cy + e.ry);
                    content.cubic_to(cx - ox, cy + e.ry, cx - e.rx, cy + oy, cx - e.rx, cy);
                    content.cubic_to(cx - e.rx, cy - oy, cx - ox, cy - e.ry, cx, cy - e.ry);
                    content.cubic_to(cx + ox, cy - e.ry, cx + e.rx, cy - oy, cx + e.rx, cy);
                    content.close_path();
                    if let Some(c) = e.fill {
                        content.set_fill_rgb(c.r, c.g, c.b);
                    }
                    if let Some(c) = e.stroke {
                        content.set_stroke_rgb(c.r, c.g, c.b);
                        content.set_line_width(e.line_width);
                    }
                    match (e.fill.is_some(), e.stroke.is_some()) {
                        (true, true) => content.fill_nonzero_and_stroke(),
                        (true, false) => content.fill_nonzero(),
                        _ => content.stroke(),
                    };
                    content.restore_state();
                    continue;
                }
                // Annotations and destinations are written outside the content stream.
                PageItem::Link(_)
                | PageItem::Destination(_)
                | PageItem::Outline(_)
                | PageItem::Attachment(_) => continue,
                PageItem::Vector(v) => {
                    content.save_state();
                    let gs_key = (opacity_key(v.fill_opacity), opacity_key(v.stroke_opacity));
                    if let Some((name, _)) = vector_gs.get(&gs_key) {
                        content.set_parameters(Name(name.as_bytes()));
                    }
                    content.set_line_width(v.line_width);
                    if let Some((array, phase)) = v.dash {
                        content.set_dash_pattern(array, phase);
                    }
                    match v.line_join {
                        1 => content.set_line_join(LineJoinStyle::RoundJoin),
                        2 => content.set_line_join(LineJoinStyle::BevelJoin),
                        _ => &mut content,
                    };
                    match v.line_cap {
                        1 => content.set_line_cap(LineCapStyle::RoundCap),
                        2 => content.set_line_cap(LineCapStyle::ProjectingSquareCap),
                        _ => &mut content,
                    };
                    for op in &v.path {
                        match *op {
                            PathOp::Move(x, y) => content.move_to(x, page_h - y),
                            PathOp::Line(x, y) => content.line_to(x, page_h - y),
                            PathOp::Cubic(x1, y1, x2, y2, x, y) => {
                                content.cubic_to(x1, page_h - y1, x2, page_h - y2, x, page_h - y)
                            }
                            PathOp::Rect(x, y, w, h) => content.rect(x, page_h - y - h, w, h),
                            PathOp::Close => content.close_path(),
                        };
                    }
                    match &v.fill {
                        Some(Paint::Solid(c)) => {
                            content.set_fill_rgb(c.r, c.g, c.b);
                        }
                        Some(Paint::Pattern { color, name }) => {
                            let name = Some(&**name);
                            tiling.set_fill(
                                &mut content,
                                *color,
                                name,
                                &mut pdf,
                                &mut alloc,
                                page_h,
                            );
                        }
                        Some(Paint::LinearGradient {
                            x1,
                            y1,
                            x2,
                            y2,
                            stops,
                        }) => {
                            pattern_count += 1;
                            let name = format!("P{pattern_count}");
                            let axis = [*x1, page_h - y1, *x2, page_h - y2];
                            let pattern = write_linear_gradient(&mut pdf, &mut alloc, axis, stops);
                            content.set_fill_color_space(ColorSpaceOperand::Pattern);
                            content.set_fill_pattern(None, Name(name.as_bytes()));
                            page_patterns.push((name, pattern));
                        }
                        None => {}
                    }
                    if let Some(c) = v.stroke {
                        content.set_stroke_rgb(c.r, c.g, c.b);
                    }
                    match (v.fill.is_some(), v.stroke.is_some()) {
                        (true, true) => content.fill_nonzero_and_stroke(),
                        (true, false) => content.fill_nonzero(),
                        _ => content.stroke(),
                    };
                    content.restore_state();
                    continue;
                }
                PageItem::Image(img) => {
                    let Some((name, _)) = image_res.get(&img.image) else {
                        continue;
                    };
                    content.save_state();
                    if let Some([cx, cy, cw, ch]) = img.clip {
                        content.rect(cx, page_h - cy - ch, cw, ch);
                        content.clip_nonzero();
                        content.end_path();
                    }
                    if let Some((gs, _)) = gs_map.get(&opacity_key(img.opacity)) {
                        content.set_parameters(Name(gs.as_bytes()));
                    }
                    content.transform([
                        img.width,
                        0.0,
                        0.0,
                        img.height,
                        img.x,
                        page_h - img.y - img.height,
                    ]);
                    content.x_object(Name(name.as_bytes()));
                    content.restore_state();
                    continue;
                }
            };
            let pdf_y = page_h - span.y_baseline;

            if let Some(ref bg) = span.background {
                let rect_y = pdf_y - (span.height - span.ascender);
                content.save_state();
                let pattern = bg.pattern.as_deref();
                tiling.set_fill(
                    &mut content,
                    bg.color,
                    pattern,
                    &mut pdf,
                    &mut alloc,
                    page_h,
                );
                content.rect(span.x, rect_y, span.width, span.height);
                content.fill_nonzero();
                content.restore_state();
            }

            let idx = match last_font {
                Some(i)
                    if font_list[i].0.style == span.font_style
                        && font_list[i].0.family == span.font_name =>
                {
                    i
                }
                _ => {
                    font_index[&FontKey {
                        family: span.font_name.clone(),
                        style: span.font_style,
                    }]
                }
            };
            last_font = Some(idx);
            let res = &font_list[idx].1;

            // pdfmake sets the text's opacity before drawing it; its decoration keeps it.
            let faded = gs_map.get(&opacity_key(span.opacity));
            let saved = (cur_fill, cur_font);
            if let Some((gs, _)) = faded {
                content.save_state();
                content.set_parameters(Name(gs.as_bytes()));
            }
            content.begin_text();
            // Fill color and font persist across `BT`/`ET` (everything else that changes
            // them is wrapped in `q`/`Q`), so they are emitted when they change.
            let fill = (span.color.r, span.color.g, span.color.b);
            if cur_fill != Some(fill) {
                content.set_fill_rgb(fill.0, fill.1, fill.2);
                cur_fill = Some(fill);
            }
            if cur_font != Some((idx, span.font_size)) {
                content.set_font(Name(res.pdf_name.as_bytes()), span.font_size);
                cur_font = Some((idx, span.font_size));
            }
            content.next_line(span.x, pdf_y - span.baseline_shift);
            write_tj(&mut tj, span, &res.kind);
            content.op("TJ").operand(RawOperand(&tj));
            content.end_text();

            if let Some(d) = decorations.get(&item_idx) {
                d.draw(&mut content, page_h);
            }
            if faded.is_some() {
                content.restore_state();
                (cur_fill, cur_font) = saved;
            }
        }

        if let Some(w) = &page.watermark {
            // pdfmake \`renderWatermark\`: drawn last, rotated around the page center.
            let span = &w.span;
            let key = FontKey {
                family: span.font_name.clone(),
                style: span.font_style,
            };
            let res = &font_list[font_index[&key]].1;
            content.save_state();
            if let Some((gs, _)) = gs_map.get(&opacity_key(span.opacity)) {
                content.set_parameters(Name(gs.as_bytes()));
            }
            let (s, c) = (-w.angle).to_radians().sin_cos();
            let (cx, cy) = (page.size.width / 2.0, page_h / 2.0);
            content.transform([c, s, -s, c, cx - cx * c + cy * s, cy - cx * s - cy * c]);
            content.set_fill_rgb(span.color.r, span.color.g, span.color.b);
            content.begin_text();
            content.set_font(Name(res.pdf_name.as_bytes()), span.font_size);
            content.next_line(span.x, page_h - span.y_baseline);
            write_tj(&mut tj, span, &res.kind);
            content.op("TJ").operand(RawOperand(&tj));
            content.end_text();
            content.restore_state();
        }

        let (stream_bytes, compressed) = maybe_compress(&content.finish(), compress);
        let mut content_stream = pdf.stream(content_id, &stream_bytes);
        if compressed {
            content_stream.filter(Filter::FlateDecode);
        }
        content_stream.finish();

        let mut annotations = write_link_annotations(&mut pdf, &mut alloc, page, &page_ids);
        for (a, &spec) in page.attachments().zip(&files.page_specs[page_idx]) {
            let id = alloc();
            files.write_annotation(&mut pdf, id, a, spec, page_h);
            annotations.push(id);
        }

        let mut page_writer = pdf.page(page_id);
        page_writer.parent(pages_id);
        page_writer.media_box(Rect::new(0.0, 0.0, page.size.width, page.size.height));
        page_writer.contents(content_id);
        if settings.tagged {
            // pdfkit: pages of documents with a `MarkInfo` use the structure order.
            page_writer.pair(Name(b"Tabs"), Name(b"S"));
        }
        if !annotations.is_empty() {
            page_writer.annotations(annotations);
        }
        let mut resources = page_writer.resources();
        let mut font_dict = resources.fonts();
        for (_, res) in &font_list {
            font_dict.pair(Name(res.pdf_name.as_bytes()), res.font_ref);
        }
        font_dict.finish();
        if !gs_map.is_empty() || !vector_gs.is_empty() {
            let mut gs_dict = resources.ext_g_states();
            for (name, gs_ref) in gs_map.values().chain(vector_gs.values()) {
                gs_dict.pair(Name(name.as_bytes()), *gs_ref);
            }
            gs_dict.finish();
        }
        if !page_patterns.is_empty() || !tiling.page.is_empty() {
            let mut patterns = resources.patterns();
            for (name, pattern) in page_patterns.iter().chain(&tiling.page) {
                patterns.pair(Name(name.as_bytes()), *pattern);
            }
            patterns.finish();
        }
        if !tiling.page.is_empty() {
            resources
                .color_spaces()
                .insert(Name(patterns::PATTERN_SPACE.as_bytes()))
                .array()
                .items([Name(b"Pattern"), Name(b"DeviceRGB")]);
        }
        let page_images: BTreeSet<usize> = page.images().map(|i| i.image).collect();
        if !page_images.is_empty() {
            let mut xobjects = resources.x_objects();
            for idx in page_images {
                if let Some((name, r)) = image_res.get(&idx) {
                    xobjects.pair(Name(name.as_bytes()), *r);
                }
            }
            xobjects.finish();
        }
        resources.finish();
        page_writer.finish();
        callbacks.on_progress((page_idx + 1) as f64 / total_pages as f64);
    }

    let mut pages_writer = pdf.pages(pages_id);
    pages_writer.count(page_refs.len() as i32);
    pages_writer.kids(page_refs);
    pages_writer.finish();

    Ok(pdf.finish())
}

/// Writes a Type0/CID font, subsetting it to the used glyphs when possible.
fn write_embedded_font(
    pdf: &mut Pdf,
    alloc: &mut impl FnMut() -> Ref,
    font_ref: Ref,
    font: &mut EmbeddedFont,
    compress: bool,
    cid_set: bool,
) -> Result<(), PdfMakeError> {
    let cid_font_ref = alloc();
    let descriptor_ref = alloc();
    let stream_ref = alloc();
    let cmap_ref = alloc();

    let face =
        Face::parse(&font.bytes, 0).map_err(|e| PdfMakeError::InvalidFont(format!("{e}")))?;
    let is_cff = face.tables().cff.is_some();
    let scale = 1000.0 / font.metrics.units_per_em.max(1) as f32;

    // Subset (falls back to the full font if the subsetter rejects it, e.g. CFF2).
    let gids: Vec<u16> = font.used_gids.keys().copied().collect();
    let remapper = GlyphRemapper::new_from_glyphs_sorted(&gids);
    let (font_data, base_name) = match subsetter::subset(&font.bytes, 0, &remapper) {
        Ok(data) => {
            font.remap = Some(remapper);
            let tag = subset_tag(&font.used_gids, &font.metrics.postscript_name);
            (data, format!("{tag}+{}", font.metrics.postscript_name))
        }
        Err(_) => (font.bytes.clone(), font.metrics.postscript_name.clone()),
    };
    let base_name = base_name.replace(' ', "");

    pdf.type0_font(font_ref)
        .base_font(Name(base_name.as_bytes()))
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_font_ref)
        .to_unicode(cmap_ref);

    let system_info = SystemInfo {
        registry: Str(b"Adobe"),
        ordering: Str(b"Identity"),
        supplement: 0,
    };

    let mut cid = pdf.cid_font(cid_font_ref);
    cid.subtype(if is_cff {
        CidFontType::Type0
    } else {
        CidFontType::Type2
    });
    cid.base_font(Name(base_name.as_bytes()));
    cid.system_info(system_info);
    cid.font_descriptor(descriptor_ref);
    cid.default_width(500.0);
    let mut widths = cid.widths();
    let table_len = font
        .used_gids
        .keys()
        .next_back()
        .map_or(0, |&g| g as usize + 1);
    font.cids = (0..table_len as u32).map(|g| g as u16).collect();
    font.advances = vec![0; table_len];
    for &gid in font.used_gids.keys() {
        let units = face
            .glyph_hor_advance(ttf_parser::GlyphId(gid))
            .unwrap_or(0);
        let c = font.cid(gid);
        font.advances[gid as usize] = units;
        font.cids[gid as usize] = c;
        let adv = units as f32 * scale;
        widths.same(c, c, adv);
    }
    widths.finish();
    if !is_cff {
        cid.cid_to_gid_map_predefined(Name(b"Identity"));
    }
    cid.finish();

    let m = &font.metrics;
    let mut desc = pdf.font_descriptor(descriptor_ref);
    desc.name(Name(base_name.as_bytes()));
    desc.flags(FontFlags::SYMBOLIC);
    desc.bbox(Rect::new(
        m.bbox[0] as f32 * scale,
        m.bbox[1] as f32 * scale,
        m.bbox[2] as f32 * scale,
        m.bbox[3] as f32 * scale,
    ));
    desc.italic_angle(m.italic_angle);
    desc.ascent(m.ascender as f32 * scale);
    desc.descent(m.descender as f32 * scale);
    desc.cap_height(m.cap_height as f32 * scale);
    desc.stem_v(80.0);
    if is_cff {
        desc.font_file3(stream_ref);
    } else {
        desc.font_file2(stream_ref);
    }
    // pdfkit (PDF/A-1, PDF/UA): the CIDs present in the font.
    let cid_set_ref = cid_set.then(&mut *alloc);
    if let Some(r) = cid_set_ref {
        desc.pair(Name(b"CIDSet"), r);
    }
    desc.finish();
    if let Some(r) = cid_set_ref {
        let max_cid = font.cids.iter().copied().max().unwrap_or(0) as usize;
        let mut bits = vec![0u8; max_cid / 8 + 1];
        bits[0] |= 0x80; // .notdef
        for &gid in font.used_gids.keys() {
            let c = font.cids[gid as usize] as usize;
            bits[c / 8] |= 0x80 >> (c % 8);
        }
        pdf.stream(r, &bits);
    }

    let (payload, compressed) = maybe_compress(&font_data, compress);
    let mut font_stream = pdf.stream(stream_ref, &payload);
    if is_cff {
        font_stream.pair(Name(b"Subtype"), Name(b"OpenType"));
    } else {
        font_stream.pair(Name(b"Length1"), font_data.len() as i32);
    }
    if compressed {
        font_stream.filter(Filter::FlateDecode);
    }
    font_stream.finish();

    let mut cmap = UnicodeCmap::new(Name(b"Custom"), system_info);
    for (&gid, text) in &font.used_gids {
        if !text.is_empty() {
            cmap.pair_with_multiple(font.cid(gid), text.chars());
        }
    }
    let (cmap_payload, cmap_compressed) = maybe_compress(&cmap.finish(), compress);
    let mut cmap_stream = pdf.stream(cmap_ref, &cmap_payload);
    if cmap_compressed {
        cmap_stream.filter(Filter::FlateDecode);
    }
    cmap_stream.finish();
    Ok(())
}

/// Writes an image (or SVG form) XObject of unit size and returns its reference.
fn write_image(
    pdf: &mut Pdf,
    alloc: &mut impl FnMut() -> Ref,
    data: &ImageData,
    compress: bool,
) -> Result<Ref, PdfMakeError> {
    let (w, h) = (data.pixel_width as i32, data.pixel_height as i32);
    match &data.pixels {
        ImagePixels::Jpeg {
            data: jpg,
            components,
            invert_cmyk,
        } => {
            let r = alloc();
            let mut x = pdf.image_xobject(r, jpg);
            x.filter(Filter::DctDecode);
            x.width(w);
            x.height(h);
            match components {
                1 => x.color_space().device_gray(),
                4 => x.color_space().device_cmyk(),
                _ => x.color_space().device_rgb(),
            }
            x.bits_per_component(8);
            if *invert_cmyk {
                x.decode([1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0]);
            }
            x.finish();
            Ok(r)
        }
        ImagePixels::Raw {
            color,
            channels,
            alpha,
        } => {
            let r = alloc();
            let smask_ref = alpha.as_ref().map(|_| alloc());
            let (payload, compressed) = maybe_compress(color, compress);
            let mut x = pdf.image_xobject(r, &payload);
            if compressed {
                x.filter(Filter::FlateDecode);
            }
            x.width(w);
            x.height(h);
            if *channels == 1 {
                x.color_space().device_gray();
            } else {
                x.color_space().device_rgb();
            }
            x.bits_per_component(8);
            if let Some(s) = smask_ref {
                x.s_mask(s);
            }
            x.finish();
            if let (Some(s), Some(a)) = (smask_ref, alpha) {
                let (payload, compressed) = maybe_compress(a, compress);
                let mut m = pdf.image_xobject(s, &payload);
                if compressed {
                    m.filter(Filter::FlateDecode);
                }
                m.width(w);
                m.height(h);
                m.color_space().device_gray();
                m.bits_per_component(8);
                m.finish();
            }
            Ok(r)
        }
        #[cfg(feature = "svg")]
        ImagePixels::Svg(tree) => {
            let opts = svg2pdf::ConversionOptions {
                compress,
                ..Default::default()
            };
            let (chunk, svg_ref) = svg2pdf::to_chunk(tree, opts)
                .map_err(|e| PdfMakeError::Render(format!("SVG conversion failed: {e}")))?;
            let mut map: HashMap<Ref, Ref> = HashMap::new();
            let chunk = chunk.renumber(|old| *map.entry(old).or_insert_with(&mut *alloc));
            pdf.extend(&chunk);
            map.get(&svg_ref)
                .copied()
                .ok_or_else(|| PdfMakeError::Render("SVG XObject missing after renumbering".into()))
        }
    }
}
