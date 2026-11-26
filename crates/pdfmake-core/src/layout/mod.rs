use std::collections::HashMap;

use crate::fonts::{measure_text_width, FontMetrics, FontRegistry, FontStyle};
use crate::model::{
    Alignment, Color, ContentNode, ContentObject, DocumentDefinition, PageBreak, PageMargins,
    PageOrientation, PageSize, Style, StyleRef,
};
use crate::vfs::VirtualFileSystem;
use crate::PdfMakeError;

/// Resolved style properties for a text run or block.
#[derive(Debug, Clone)]
pub struct ResolvedStyle {
    pub font: String,
    pub font_size: f32,
    pub bold: bool,
    pub italics: bool,
    pub color: Color,
    pub alignment: Alignment,
    pub line_height: f32,
    pub margin: PageMargins,
}

impl ResolvedStyle {
    pub fn font_style(&self) -> FontStyle {
        FontStyle::from_flags(self.bold, self.italics)
    }

    fn apply_style(&mut self, style: &Style) {
        if let Some(ref font) = style.font {
            self.font = font.clone();
        }
        if let Some(size) = style.font_size {
            self.font_size = size;
        }
        if let Some(bold) = style.bold {
            self.bold = bold;
        }
        if let Some(italics) = style.italics {
            self.italics = italics;
        }
        if let Some(ref color_str) = style.color {
            if let Some(c) = Color::parse(color_str) {
                self.color = c;
            }
        }
        if let Some(alignment) = style.alignment {
            self.alignment = alignment;
        }
        if let Some(lh) = style.line_height {
            self.line_height = lh;
        }
        if let Some(ref m) = style.margin {
            self.margin = m.resolve();
        }
    }

    fn apply_object(&mut self, obj: &ContentObject, named_styles: Option<&HashMap<String, Style>>) {
        if let (Some(style_ref), Some(styles)) = (&obj.style, named_styles) {
            match style_ref {
                StyleRef::Single(name) => {
                    if let Some(s) = styles.get(name) {
                        self.apply_style(s);
                    }
                }
                StyleRef::Multiple(names) => {
                    for name in names {
                        if let Some(s) = styles.get(name) {
                            self.apply_style(s);
                        }
                    }
                }
            }
        }
        if let Some(ref font) = obj.font {
            self.font = font.clone();
        }
        if let Some(size) = obj.font_size {
            self.font_size = size;
        }
        if let Some(bold) = obj.bold {
            self.bold = bold;
        }
        if let Some(italics) = obj.italics {
            self.italics = italics;
        }
        if let Some(ref color_str) = obj.color {
            if let Some(c) = Color::parse(color_str) {
                self.color = c;
            }
        }
        if let Some(alignment) = obj.alignment {
            self.alignment = alignment;
        }
        if let Some(lh) = obj.line_height {
            self.line_height = lh;
        }
        if let Some(ref m) = obj.margin {
            self.margin = m.resolve();
        }
    }
}

/// A single positioned text line on a page (top-down coordinates in PDF points).
#[derive(Debug, Clone)]
pub struct PositionedLine {
    pub x: f32,
    pub y_baseline: f32,
    pub text: String,
    pub font_name: String,
    pub font_style: FontStyle,
    pub font_size: f32,
    pub color: Color,
}

/// A laid-out page ready for PDF rendering.
#[derive(Debug, Clone)]
pub struct LaidOutPage {
    pub size: PageSize,
    pub lines: Vec<PositionedLine>,
}

/// Complete laid-out document.
#[derive(Debug, Clone)]
pub struct LayoutResult {
    pub pages: Vec<LaidOutPage>,
}

/// Performs Milestone-1 layout of a `DocumentDefinition` into positioned pages.
pub fn layout_document(
    doc: &DocumentDefinition,
    fonts: &FontRegistry,
    vfs: &VirtualFileSystem,
) -> Result<LayoutResult, PdfMakeError> {
    let orientation = doc.page_orientation.unwrap_or(PageOrientation::Portrait);
    let page_size = doc
        .page_size
        .as_ref()
        .map(|s| s.resolve(orientation))
        .unwrap_or_else(|| PageSize::a4().oriented(orientation));
    let margins = doc
        .page_margins
        .as_ref()
        .map(|m| m.resolve())
        .unwrap_or_default();

    let default_font = fonts.default_family_name().unwrap_or("Roboto").to_string();
    let mut base_style = ResolvedStyle {
        font: default_font,
        font_size: 12.0,
        bold: false,
        italics: false,
        color: Color::BLACK,
        alignment: Alignment::Left,
        line_height: 1.0,
        margin: PageMargins {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        },
    };
    if let Some(ref ds) = doc.default_style {
        base_style.apply_style(ds);
    }

    let mut engine = LayoutEngine {
        page_size,
        margins,
        pages: vec![LaidOutPage {
            size: page_size,
            lines: Vec::new(),
        }],
        cursor_y: margins.top,
        fonts,
        vfs,
        named_styles: doc.styles.as_ref(),
    };

    for node in doc.content.as_slice() {
        engine.layout_node(node, &base_style)?;
    }

    Ok(LayoutResult {
        pages: engine.pages,
    })
}

struct LayoutEngine<'a> {
    page_size: PageSize,
    margins: PageMargins,
    pages: Vec<LaidOutPage>,
    cursor_y: f32,
    fonts: &'a FontRegistry,
    vfs: &'a VirtualFileSystem,
    named_styles: Option<&'a HashMap<String, Style>>,
}

impl<'a> LayoutEngine<'a> {
    fn new_page(&mut self) {
        self.pages.push(LaidOutPage {
            size: self.page_size,
            lines: Vec::new(),
        });
        self.cursor_y = self.margins.top;
    }

    fn content_width(&self) -> f32 {
        (self.page_size.width - self.margins.left - self.margins.right).max(1.0)
    }

    fn max_y(&self) -> f32 {
        self.page_size.height - self.margins.bottom
    }

    fn layout_node(
        &mut self,
        node: &ContentNode,
        parent_style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        match node {
            ContentNode::Text(s) => {
                self.layout_text(s, parent_style)?;
            }
            ContentNode::Number(n) => {
                self.layout_text(&n.to_string(), parent_style)?;
            }
            ContentNode::Array(items) => {
                for item in items {
                    self.layout_node(item, parent_style)?;
                }
            }
            ContentNode::Object(obj) => {
                if obj.page_break == Some(PageBreak::Before) {
                    self.new_page();
                }

                let mut style = parent_style.clone();
                style.margin = PageMargins {
                    left: 0.0,
                    top: 0.0,
                    right: 0.0,
                    bottom: 0.0,
                };
                style.apply_object(obj, self.named_styles);

                self.cursor_y += style.margin.top;

                if let Some(ref text_node) = obj.text {
                    self.layout_text_node(text_node, &style)?;
                } else if let Some(ref stack) = obj.stack {
                    for child in stack {
                        self.layout_node(child, &style)?;
                    }
                } else if let Some(ref items) = obj.ul {
                    for item in items {
                        self.layout_node(item, &style)?;
                    }
                } else if let Some(ref items) = obj.ol {
                    for item in items {
                        self.layout_node(item, &style)?;
                    }
                }

                self.cursor_y += style.margin.bottom;

                if obj.page_break == Some(PageBreak::After) {
                    self.new_page();
                }
            }
        }
        Ok(())
    }

    fn layout_text_node(
        &mut self,
        node: &ContentNode,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        match node {
            ContentNode::Text(s) => self.layout_text(s, style),
            ContentNode::Number(n) => self.layout_text(&n.to_string(), style),
            ContentNode::Array(items) => {
                let mut combined = String::new();
                for item in items {
                    match item {
                        ContentNode::Text(s) => combined.push_str(s),
                        ContentNode::Number(n) => combined.push_str(&n.to_string()),
                        _ => {
                            if !combined.is_empty() {
                                self.layout_text(&combined, style)?;
                                combined.clear();
                            }
                            self.layout_node(item, style)?;
                        }
                    }
                }
                if !combined.is_empty() {
                    self.layout_text(&combined, style)?;
                }
                Ok(())
            }
            ContentNode::Object(_) => self.layout_node(node, style),
        }
    }

    fn measure(&self, text: &str, style: &ResolvedStyle) -> Result<(f32, f32, f32), PdfMakeError> {
        let font_style = style.font_style();
        if let Ok((_, bytes)) = self.fonts.resolve_font(&style.font, font_style, self.vfs) {
            let metrics = FontMetrics::parse(bytes)?;
            let width = measure_text_width(bytes, text, style.font_size)?;
            let line_h = metrics.line_height_pt(style.font_size, style.line_height);
            let ascender = metrics.ascender_pt(style.font_size);
            Ok((width, line_h, ascender))
        } else if self.fonts.get(&style.font).is_none() && self.fonts.default_family_name().is_none()
        {
            // Fallback approximation for Standard 14 Helvetica when no fonts are registered
            let width = text.chars().count() as f32 * style.font_size * 0.52;
            let line_h = style.font_size * 1.15 * style.line_height;
            let ascender = style.font_size * 0.8;
            Ok((width, line_h, ascender))
        } else {
            // Propagate missing font/VFS error when fonts ARE configured
            self.fonts.resolve_font(&style.font, font_style, self.vfs)?;
            unreachable!()
        }
    }

    fn layout_text(&mut self, text: &str, style: &ResolvedStyle) -> Result<(), PdfMakeError> {
        let avail_width = (self.content_width() - style.margin.left - style.margin.right).max(1.0);
        let (_, line_h, ascender) = self.measure("M", style)?;

        for paragraph in text.split('\n') {
            if paragraph.is_empty() {
                if self.cursor_y + line_h > self.max_y() {
                    self.new_page();
                }
                self.cursor_y += line_h;
                continue;
            }

            let mut current_line = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if current_line.is_empty() {
                    word.to_string()
                } else {
                    format!("{current_line} {word}")
                };
                let (cand_w, _, _) = self.measure(&candidate, style)?;
                if !current_line.is_empty() && cand_w > avail_width {
                    self.push_line(&current_line, avail_width, line_h, ascender, style)?;
                    current_line = word.to_string();
                } else {
                    current_line = candidate;
                }
            }
            if !current_line.is_empty() {
                self.push_line(&current_line, avail_width, line_h, ascender, style)?;
            }
        }
        Ok(())
    }

    fn push_line(
        &mut self,
        text: &str,
        avail_width: f32,
        line_h: f32,
        ascender: f32,
        style: &ResolvedStyle,
    ) -> Result<(), PdfMakeError> {
        if self.cursor_y + line_h > self.max_y() {
            self.new_page();
        }
        let (line_w, _, _) = self.measure(text, style)?;
        let base_x = self.margins.left + style.margin.left;
        let x = match style.alignment {
            Alignment::Left | Alignment::Justify => base_x,
            Alignment::Center => base_x + ((avail_width - line_w) * 0.5).max(0.0),
            Alignment::Right => base_x + (avail_width - line_w).max(0.0),
        };
        let y_baseline = self.cursor_y + ascender;

        if let Some(page) = self.pages.last_mut() {
            page.lines.push(PositionedLine {
                x,
                y_baseline,
                text: text.to_string(),
                font_name: style.font.clone(),
                font_style: style.font_style(),
                font_size: style.font_size,
                color: style.color,
            });
        }
        self.cursor_y += line_h;
        Ok(())
    }
}
