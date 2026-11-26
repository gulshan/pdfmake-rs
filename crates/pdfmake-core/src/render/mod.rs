use std::collections::{BTreeMap, HashMap};

use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use ttf_parser::Face;

use crate::callbacks::CallbackResolver;
use crate::fonts::{FontMetrics, FontRegistry, FontStyle};
use crate::layout::{LayoutResult, PageItem};
use crate::model::DocumentDefinition;
use crate::vfs::VirtualFileSystem;
use crate::{CreatePdfOptions, PdfMakeError};

/// Quantizes an opacity to an ExtGState key (per-mille).
fn opacity_key(opacity: f32) -> u16 {
    (opacity.clamp(0.0, 1.0) * 1000.0).round() as u16
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FontKey {
    family: String,
    style: FontStyle,
}

enum FontResource {
    Standard14 {
        pdf_name: String,
        font_ref: Ref,
    },
    EmbeddedTtf {
        pdf_name: String,
        font_ref: Ref,
        bytes: Vec<u8>,
        metrics: FontMetrics,
        used_gids: BTreeMap<u16, char>,
    },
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
    let mut pdf = Pdf::new();

    let catalog_id = Ref::new(1);
    let pages_id = Ref::new(2);
    let mut next_id = 3i32;

    let mut alloc = || {
        let r = Ref::new(next_id);
        next_id += 1;
        r
    };

    // Collect distinct fonts and used glyphs across all pages
    let mut font_map: HashMap<FontKey, FontResource> = HashMap::new();
    let mut font_counter = 1usize;

    // Distinct fill opacities -> ExtGState resources
    let mut gs_map: BTreeMap<u16, (String, Ref)> = BTreeMap::new();
    for page in &layout.pages {
        for r in page.rects() {
            let k = opacity_key(r.opacity);
            if k < 1000 && !gs_map.contains_key(&k) {
                let name = format!("GS{}", gs_map.len() + 1);
                gs_map.insert(k, (name, alloc()));
            }
        }
    }

    for page in &layout.pages {
        for span in page.spans() {
            let key = FontKey {
                family: span.font_name.clone(),
                style: span.font_style,
            };
            if !font_map.contains_key(&key) {
                let pdf_name = format!("F{font_counter}");
                font_counter += 1;
                let font_ref = alloc();

                if let Ok((_, bytes)) = fonts.resolve_font(&key.family, key.style, vfs) {
                    let metrics = FontMetrics::parse(bytes)?;
                    font_map.insert(
                        key.clone(),
                        FontResource::EmbeddedTtf {
                            pdf_name,
                            font_ref,
                            bytes: bytes.to_vec(),
                            metrics,
                            used_gids: BTreeMap::new(),
                        },
                    );
                } else {
                    font_map.insert(key.clone(), FontResource::Standard14 { pdf_name, font_ref });
                }
            }

            if let Some(FontResource::EmbeddedTtf { used_gids, .. }) = font_map.get_mut(&key) {
                for g in &span.shaped {
                    used_gids.entry(g.gid).or_insert(g.ch);
                }
            }
        }
    }

    // Write Catalog & Document Info
    {
        let print_action = options.open_action_as_print.then(&mut alloc);
        let mut catalog = pdf.catalog(catalog_id);
        catalog.pages(pages_id);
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
    for (&k, (_, gs_ref)) in &gs_map {
        pdf.ext_graphics(*gs_ref)
            .non_stroking_alpha(k as f32 / 1000.0);
    }
    if let Some(ref info) = doc.info {
        let info_id = alloc();
        let mut info_writer = pdf.document_info(info_id);
        if let Some(ref t) = info.title {
            info_writer.title(TextStr(t));
        }
        if let Some(ref a) = info.author {
            info_writer.author(TextStr(a));
        }
        if let Some(ref s) = info.subject {
            info_writer.subject(TextStr(s));
        }
        if let Some(ref k) = info.keywords {
            info_writer.keywords(TextStr(k));
        }
        if let Some(ref c) = info.creator {
            info_writer.creator(TextStr(c));
        }
        if let Some(ref p) = info.producer {
            info_writer.producer(TextStr(p));
        }
    }

    // Write Font objects
    for (key, res) in &font_map {
        match res {
            FontResource::Standard14 { font_ref, .. } => {
                let base_font = match key.style {
                    FontStyle::Normal => "Helvetica",
                    FontStyle::Bold => "Helvetica-Bold",
                    FontStyle::Italics => "Helvetica-Oblique",
                    FontStyle::BoldItalics => "Helvetica-BoldOblique",
                };
                pdf.type1_font(*font_ref)
                    .base_font(Name(base_font.as_bytes()));
            }
            FontResource::EmbeddedTtf {
                font_ref,
                bytes,
                metrics,
                used_gids,
                ..
            } => {
                let cid_font_ref = alloc();
                let descriptor_ref = alloc();
                let stream_ref = alloc();
                let cmap_ref = alloc();

                let face =
                    Face::parse(bytes, 0).map_err(|e| PdfMakeError::InvalidFont(format!("{e}")))?;
                let scale = 1000.0 / metrics.units_per_em.max(1) as f32;
                let ps_name = metrics.postscript_name.as_bytes();

                pdf.type0_font(*font_ref)
                    .base_font(Name(ps_name))
                    .encoding_predefined(Name(b"Identity-H"))
                    .descendant_font(cid_font_ref)
                    .to_unicode(cmap_ref);

                let system_info = SystemInfo {
                    registry: Str(b"Adobe"),
                    ordering: Str(b"Identity"),
                    supplement: 0,
                };

                let mut cid = pdf.cid_font(cid_font_ref);
                cid.subtype(CidFontType::Type2);
                cid.base_font(Name(ps_name));
                cid.system_info(system_info);
                cid.font_descriptor(descriptor_ref);
                cid.default_width(500.0);
                let mut widths = cid.widths();
                for &gid in used_gids.keys() {
                    let adv = face
                        .glyph_hor_advance(ttf_parser::GlyphId(gid))
                        .unwrap_or(0) as f32
                        * scale;
                    widths.same(gid, gid, adv);
                }
                widths.finish();
                cid.cid_to_gid_map_predefined(Name(b"Identity"));
                cid.finish();

                let mut desc = pdf.font_descriptor(descriptor_ref);
                desc.name(Name(ps_name));
                desc.flags(FontFlags::SYMBOLIC);
                desc.bbox(Rect::new(
                    metrics.bbox[0] as f32 * scale,
                    metrics.bbox[1] as f32 * scale,
                    metrics.bbox[2] as f32 * scale,
                    metrics.bbox[3] as f32 * scale,
                ));
                desc.italic_angle(metrics.italic_angle);
                desc.ascent(metrics.ascender as f32 * scale);
                desc.descent(metrics.descender as f32 * scale);
                desc.cap_height(metrics.cap_height as f32 * scale);
                desc.stem_v(80.0);
                desc.font_file2(stream_ref);
                desc.finish();

                let (font_payload, is_compressed) = if compress {
                    (compress_to_vec_zlib(bytes, 6), true)
                } else {
                    (bytes.clone(), false)
                };
                let mut font_stream = pdf.stream(stream_ref, &font_payload);
                font_stream.pair(Name(b"Length1"), bytes.len() as i32);
                if is_compressed {
                    font_stream.filter(Filter::FlateDecode);
                }
                font_stream.finish();

                let mut cmap = UnicodeCmap::new(Name(b"CustomCmap"), system_info);
                for (&gid, &ch) in used_gids {
                    cmap.pair(gid, ch);
                }
                let cmap_bytes = cmap.finish();
                let (cmap_payload, cmap_compressed) = if compress {
                    (compress_to_vec_zlib(&cmap_bytes, 6), true)
                } else {
                    (cmap_bytes, false)
                };
                let mut cmap_stream = pdf.stream(cmap_ref, &cmap_payload);
                if cmap_compressed {
                    cmap_stream.filter(Filter::FlateDecode);
                }
                cmap_stream.finish();
            }
        }
    }

    // Write Pages
    let mut page_refs = Vec::with_capacity(layout.pages.len());
    let total_pages = layout.pages.len().max(1);
    for (page_idx, page) in layout.pages.iter().enumerate() {
        let page_id = alloc();
        let content_id = alloc();
        page_refs.push(page_id);
        let page_h = page.size.height;

        let mut content = Content::new();
        for item in &page.items {
            let span = match item {
                PageItem::Text(span) => span,
                PageItem::Line(l) => {
                    content.save_state();
                    content.set_stroke_rgb(l.color.r, l.color.g, l.color.b);
                    content.set_line_width(l.width);
                    content.move_to(l.x1, page_h - l.y1);
                    content.line_to(l.x2, page_h - l.y2);
                    content.stroke();
                    content.restore_state();
                    continue;
                }
                PageItem::Rect(r) => {
                    content.save_state();
                    if let Some((name, _)) = gs_map.get(&opacity_key(r.opacity)) {
                        content.set_parameters(Name(name.as_bytes()));
                    }
                    content.set_fill_rgb(r.color.r, r.color.g, r.color.b);
                    content.rect(r.x, page_h - r.y - r.height, r.width, r.height);
                    content.fill_nonzero();
                    content.restore_state();
                    continue;
                }
            };
            let pdf_y = page_h - span.y_baseline;

            if let Some(bg) = span.background {
                let rect_y = pdf_y - (span.height - span.ascender);
                content.save_state();
                content.set_fill_rgb(bg.r, bg.g, bg.b);
                content.rect(span.x, rect_y, span.width, span.height);
                content.fill_nonzero();
                content.restore_state();
            }

            let key = FontKey {
                family: span.font_name.clone(),
                style: span.font_style,
            };
            let res = &font_map[&key];

            content.begin_text();
            content.set_fill_rgb(span.color.r, span.color.g, span.color.b);
            match res {
                FontResource::Standard14 { pdf_name, .. } => {
                    content.set_font(Name(pdf_name.as_bytes()), span.font_size);
                    content.next_line(span.x, pdf_y);
                    content.show(Str(span.text.as_bytes()));
                }
                FontResource::EmbeddedTtf { pdf_name, .. } => {
                    content.set_font(Name(pdf_name.as_bytes()), span.font_size);
                    content.next_line(span.x, pdf_y);
                    let mut gid_bytes = Vec::with_capacity(span.shaped.len() * 2);
                    for g in &span.shaped {
                        gid_bytes.extend_from_slice(&g.gid.to_be_bytes());
                    }
                    content.show(Str(&gid_bytes));
                }
            }
            content.end_text();

            if let Some(ref dec) = span.decoration {
                let line_y = match dec.as_str() {
                    "underline" => Some(pdf_y - span.font_size * 0.12),
                    "lineThrough" => Some(pdf_y + span.font_size * 0.3),
                    "overline" => Some(pdf_y + span.ascender * 0.95),
                    _ => None,
                };
                if let Some(ly) = line_y {
                    content.save_state();
                    content.set_stroke_rgb(span.color.r, span.color.g, span.color.b);
                    content.set_line_width((span.font_size * 0.06).max(0.5));
                    content.move_to(span.x, ly);
                    content.line_to(span.x + span.width, ly);
                    content.stroke();
                    content.restore_state();
                }
            }
        }

        let raw_content = content.finish();
        let (stream_bytes, compressed) = if compress {
            (compress_to_vec_zlib(&raw_content, 6), true)
        } else {
            (raw_content, false)
        };
        let mut content_stream = pdf.stream(content_id, &stream_bytes);
        if compressed {
            content_stream.filter(Filter::FlateDecode);
        }
        content_stream.finish();

        let mut page_writer = pdf.page(page_id);
        page_writer.parent(pages_id);
        page_writer.media_box(Rect::new(0.0, 0.0, page.size.width, page.size.height));
        page_writer.contents(content_id);
        let mut resources = page_writer.resources();
        let mut font_dict = resources.fonts();
        for res in font_map.values() {
            match res {
                FontResource::Standard14 {
                    pdf_name, font_ref, ..
                }
                | FontResource::EmbeddedTtf {
                    pdf_name, font_ref, ..
                } => {
                    font_dict.pair(Name(pdf_name.as_bytes()), *font_ref);
                }
            }
        }
        font_dict.finish();
        if !gs_map.is_empty() {
            let mut gs_dict = resources.ext_g_states();
            for (name, gs_ref) in gs_map.values() {
                gs_dict.pair(Name(name.as_bytes()), *gs_ref);
            }
            gs_dict.finish();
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
