//! The JSON form of [`ContentObject`]: every property pdfmake reads from a node object,
//! flat. Reading picks the node kind (see [`NodeKind`]); writing flattens it back.

use serde::{Deserialize, Serialize};

use super::node::{background_fill, background_value};
use super::{
    double_option, Alignment, AttachmentNode, AttachmentRef, CanvasVector, CellProps, ColorSpec,
    ColumnsNode, ContentInput, ContentNode, ContentObject, Decoration, DecorationStyle, Dimension,
    DynamicContent, Fit, FontFeatures, ImageContent, ImageCover, ImageNode, Inheritable, ListNode,
    ListSeparator, ListType, NodeKind, NodeProps, PageBreak, PageMarginsSpec, PageOrientation,
    PageSizeSpec, Position, QrNode, SectionNode, Style, StyleRef, TableDefinition, TableLayoutSpec,
    TableNode, Toc, TocItem, VerticalAlignment, WatermarkSpec, WordBreak,
};

/// Every node property, as written in a document.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RawObject {
    #[serde(default)]
    pub(crate) text: Option<Box<ContentNode>>,
    #[serde(default)]
    pub(crate) stack: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub(crate) columns: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub(crate) ul: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub(crate) ol: Option<Vec<ContentNode>>,
    #[serde(default)]
    pub(crate) table: Option<TableDefinition>,
    #[serde(default)]
    pub(crate) layout: Option<TableLayoutSpec>,
    #[serde(default)]
    pub(crate) image: Option<String>,
    #[serde(default)]
    pub(crate) svg: Option<String>,
    /// Vector drawing: rectangles, ellipses, lines, polylines and SVG paths.
    #[serde(default)]
    pub(crate) canvas: Option<Vec<CanvasVector>>,
    /// Link annotations: a URL, a page number (1-based) or a named destination. Text inherits
    /// them from enclosing nodes and styles; images and SVGs use their own.
    #[serde(default)]
    pub(crate) link: Option<String>,
    #[serde(default)]
    pub(crate) link_to_page: Option<f64>,
    #[serde(default)]
    pub(crate) link_to_destination: Option<String>,
    #[serde(default)]
    pub(crate) width: Option<Dimension>,
    #[serde(default)]
    pub(crate) height: Option<Dimension>,
    /// Image/SVG: scale to fit inside `[width, height]` keeping aspect ratio. QR code: the
    /// size to fit in (a number).
    #[serde(default)]
    pub(crate) fit: Option<Fit>,
    /// Image/SVG: scale to cover the box and clip.
    #[serde(default)]
    pub(crate) cover: Option<ImageCover>,
    /// Image/SVG size constraints (aspect ratio is kept).
    #[serde(default)]
    pub(crate) max_width: Option<f32>,
    #[serde(default)]
    pub(crate) max_height: Option<f32>,
    #[serde(default)]
    pub(crate) min_width: Option<f32>,
    #[serde(default)]
    pub(crate) min_height: Option<f32>,
    #[serde(default)]
    pub(crate) column_gap: Option<f32>,
    /// Columns: the first column's content flows into the next columns, then onto the next
    /// page (newspaper style); the other columns only give their widths.
    #[serde(default)]
    pub(crate) snaking_columns: Option<bool>,
    #[serde(default, rename = "type")]
    pub(crate) list_type: Option<ListType>,
    #[serde(default)]
    pub(crate) marker_color: Option<ColorSpec>,
    #[serde(default)]
    pub(crate) start: Option<i32>,
    #[serde(default)]
    pub(crate) reversed: Option<bool>,
    /// Ordered list separator: `"."` (default), or `[prefix, suffix]` e.g. `["(", ")"]`.
    #[serde(default)]
    pub(crate) separator: Option<ListSeparator>,
    /// List item: overrides the list's marker type (`listType`).
    #[serde(default, rename = "listType")]
    pub(crate) item_list_type: Option<ListType>,
    /// Ordered list item: explicit counter value.
    #[serde(default)]
    pub(crate) counter: Option<i32>,
    #[serde(default)]
    pub(crate) page_break: Option<PageBreak>,
    /// With `pageBreak`: orientation of the following pages. On `section`: page orientation.
    #[serde(default)]
    pub(crate) page_orientation: Option<Inheritable<PageOrientation>>,

    // Positioning
    /// Places the node at these page coordinates (a missing `x` or `y` is 0), outside the
    /// flow: it takes no space, and its margins are ignored.
    #[serde(default)]
    pub(crate) absolute_position: Option<Position>,
    /// Moves the node by this offset from where it would be, outside the flow: it takes no
    /// space, and its margins are ignored.
    #[serde(default)]
    pub(crate) relative_position: Option<Position>,

    // Root-level `section` node (pdfmake 0.3)
    #[serde(default)]
    pub(crate) section: Option<Box<ContentNode>>,
    /// Section page size (`"inherit"` keeps the current page size).
    #[serde(default)]
    pub(crate) page_size: Option<PageSizeSpec>,
    #[serde(default)]
    pub(crate) page_margins: Option<Inheritable<PageMarginsSpec>>,
    /// Section header: absent = document header, `null` = none, `"inherit"` = previous section's.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) header: Option<Option<DynamicContent>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) footer: Option<Option<DynamicContent>>,
    /// Section watermark: absent = document watermark, `null` = none, `"inherit"` =
    /// previous section's.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) watermark: Option<Option<WatermarkSpec>>,

    // Attachments
    /// A file attachment icon (`width` 7 and `height` 18 by default).
    #[serde(default)]
    pub(crate) attachment: Option<AttachmentRef>,
    /// Attachment icon: `GraphPushPin`, `PaperclipTag`, `Paperclip`, `Graph`, `PushPin` or `Tag`.
    #[serde(default)]
    pub(crate) icon: Option<String>,
    /// Image: opens this attachment when clicked.
    #[serde(default)]
    pub(crate) link_to_file: Option<AttachmentRef>,

    // QR codes
    /// QR code of this text (`background` and `foreground` color it, `fit` sizes it).
    #[serde(default)]
    pub(crate) qr: Option<String>,
    #[serde(default)]
    pub(crate) foreground: Option<ColorSpec>,
    /// QR code: quiet zone around the code, in modules (default 0).
    #[serde(default)]
    pub(crate) padding: Option<f32>,
    /// QR code version 1..=40 (default: the smallest that fits).
    #[serde(default)]
    pub(crate) version: Option<i32>,
    /// QR code error correction: `L` (default), `M`, `Q` or `H`.
    #[serde(default)]
    pub(crate) ecc_level: Option<String>,
    /// QR code mode: `numeric`, `alphanumeric` or `octet` (default: the smallest).
    #[serde(default)]
    pub(crate) mode: Option<String>,
    /// QR code mask 0..=7 (default: the best).
    #[serde(default)]
    pub(crate) mask: Option<i32>,

    // Tables of contents and references
    /// A table of contents of the text nodes marked with `tocItem`.
    #[serde(default)]
    pub(crate) toc: Option<Box<Toc>>,
    /// Lists this text node in the table of contents (`true`), the one with this id, or several.
    #[serde(default)]
    pub(crate) toc_item: Option<TocItem>,
    /// Style, margin and number style of this node's table of contents entry.
    #[serde(default)]
    pub(crate) toc_style: Option<StyleRef>,
    #[serde(default)]
    pub(crate) toc_margin: Option<PageMarginsSpec>,
    #[serde(default)]
    pub(crate) toc_number_style: Option<StyleRef>,

    // Outlines (bookmarks)
    /// Text: adds the node's first line to the PDF outline.
    #[serde(default)]
    pub(crate) outline: Option<bool>,
    /// Title of the outline entry (default: the node's text).
    #[serde(default)]
    pub(crate) outline_text: Option<String>,
    /// Shows the entry's children when the document opens.
    #[serde(default)]
    pub(crate) outline_expanded: Option<bool>,
    /// `id` of the outline entry this one is nested in (an entry laid out before it).
    #[serde(default)]
    pub(crate) outline_parent_id: Option<String>,
    /// Text: the page number of the text node with this id (a link to it).
    #[serde(default)]
    pub(crate) page_reference: Option<String>,
    /// Text: the text of the text node with this id (a link to it).
    #[serde(default)]
    pub(crate) text_reference: Option<String>,

    #[serde(default)]
    pub(crate) style: Option<StyleRef>,
    #[serde(default)]
    pub(crate) margin: Option<PageMarginsSpec>,
    /// Single sides; `margin` takes precedence (see [`MarginSides`]).
    #[serde(default)]
    pub(crate) margin_left: Option<f32>,
    #[serde(default)]
    pub(crate) margin_top: Option<f32>,
    #[serde(default)]
    pub(crate) margin_right: Option<f32>,
    #[serde(default)]
    pub(crate) margin_bottom: Option<f32>,
    #[serde(default)]
    pub(crate) unbreakable: Option<bool>,
    /// Node id (`pageBreakBefore` node info; on text, the first line becomes the named
    /// destination for `linkToDestination`).
    #[serde(default)]
    pub(crate) id: Option<String>,
    #[serde(default)]
    pub(crate) headline_level: Option<u32>,

    // Inline style overrides
    #[serde(default)]
    pub(crate) font: Option<String>,
    #[serde(default)]
    pub(crate) font_size: Option<f32>,
    #[serde(default)]
    pub(crate) bold: Option<bool>,
    #[serde(default)]
    pub(crate) italics: Option<bool>,
    #[serde(default)]
    pub(crate) color: Option<ColorSpec>,
    /// Text background color, or (on a `section`) the section background content.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) background: Option<Option<DynamicContent>>,
    #[serde(default)]
    pub(crate) alignment: Option<Alignment>,
    #[serde(default)]
    pub(crate) line_height: Option<f32>,
    #[serde(default)]
    pub(crate) character_spacing: Option<f32>,
    #[serde(default)]
    pub(crate) opacity: Option<f32>,
    #[serde(default)]
    pub(crate) decoration: Option<Decoration>,
    #[serde(default)]
    pub(crate) leading_indent: Option<f32>,
    #[serde(default)]
    pub(crate) preserve_leading_spaces: Option<bool>,
    /// Superscript / subscript: 58% of the font size, raised or lowered.
    #[serde(default)]
    pub(crate) sup: Option<bool>,
    #[serde(default)]
    pub(crate) sub: Option<bool>,
    /// Keep the text on one line (no wrapping, no breaking of long words).
    #[serde(default)]
    pub(crate) no_wrap: Option<bool>,
    /// `"break-all"`: lines may break between any two characters.
    #[serde(default)]
    pub(crate) word_break: Option<WordBreak>,
    #[serde(default)]
    pub(crate) preserve_trailing_spaces: Option<bool>,
    #[serde(default)]
    pub(crate) decoration_style: Option<DecorationStyle>,
    #[serde(default)]
    pub(crate) decoration_color: Option<ColorSpec>,
    #[serde(default)]
    pub(crate) decoration_thickness: Option<f32>,
    /// OpenType features: `["smcp", "onum"]`, or `{ "liga": false }` to turn one off.
    #[serde(default)]
    pub(crate) font_features: Option<FontFeatures>,

    // Table cell properties
    /// Table cell: `top` (default), `middle` or `bottom` within its row.
    #[serde(default)]
    pub(crate) vertical_alignment: Option<VerticalAlignment>,
    /// Table: position of a table narrower than the available width.
    #[serde(default)]
    pub(crate) table_alignment: Option<Alignment>,
    #[serde(default)]
    pub(crate) col_span: Option<usize>,
    #[serde(default)]
    pub(crate) row_span: Option<usize>,
    #[serde(default)]
    pub(crate) fill_color: Option<ColorSpec>,
    #[serde(default)]
    pub(crate) fill_opacity: Option<f32>,
    /// Table cell: a pattern fill `[name, color]` painted over the cell and its content.
    #[serde(default)]
    pub(crate) overlay_pattern: Option<ColorSpec>,
    #[serde(default)]
    pub(crate) overlay_opacity: Option<f32>,
    #[serde(default)]
    pub(crate) border: Option<[bool; 4]>,
    #[serde(default)]
    pub(crate) border_color: Option<[Option<ColorSpec>; 4]>,
}

/// Reading a node fails when it has several content keys (`{ text, stack }`) or a property of
/// another kind of node (`fit` on a `text`).
impl TryFrom<RawObject> for ContentObject {
    type Error = String;

    fn try_from(raw: RawObject) -> Result<Self, String> {
        let kind = raw.kind_key()?;
        raw.check_properties(kind)?;
        if kind != "section" {
            raw.check_background()?;
        }
        Ok(raw.into_object())
    }
}

impl RawObject {
    /// The content key of the node (`"text"`, `"stack"`...), `"empty"` without one. Text may
    /// come with a `pageReference` or `textReference` (its placeholder).
    fn kind_key(&self) -> Result<&'static str, String> {
        let keys = [
            ("section", self.section.is_some()),
            ("columns", self.columns.is_some()),
            ("stack", self.stack.is_some()),
            ("ul", self.ul.is_some()),
            ("ol", self.ol.is_some()),
            ("table", self.table.is_some()),
            ("text", self.text.is_some()),
            ("toc", self.toc.is_some()),
            ("image", self.image.is_some()),
            ("svg", self.svg.is_some()),
            ("canvas", self.canvas.is_some()),
            ("qr", self.qr.is_some()),
            ("attachment", self.attachment.is_some()),
            ("textReference", self.text_reference.is_some()),
            ("pageReference", self.page_reference.is_some()),
        ];
        let found: Vec<&'static str> = keys.iter().filter(|(_, on)| *on).map(|(k, _)| *k).collect();
        match found[..] {
            [] => Ok("empty"),
            [key] => Ok(key),
            ["text", "textReference"] => Ok("textReference"),
            ["text", "pageReference"] => Ok("pageReference"),
            _ => Err(format!(
                "a node has one content property, found {}",
                found
                    .iter()
                    .map(|k| format!("`{k}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// Rejects properties that only apply to other kinds of node.
    /// A text `background` (read as content, like a section's) must be a color.
    fn check_background(&self) -> Result<(), String> {
        let Some(Some(DynamicContent::Static(input))) = &self.background else {
            return Ok(());
        };
        let color = match input {
            ContentInput::Single(node) => match node.as_ref() {
                ContentNode::Text(s) => s,
                _ => return Ok(()),
            },
            ContentInput::List(items) => match items.as_slice() {
                [ContentNode::Text(_), ContentNode::Text(color)] => color,
                _ => return Ok(()),
            },
        };
        ColorSpec::parse_strict(color.as_str())
            .map(drop)
            .map_err(|e| format!("background: {e}"))
    }

    fn check_properties(&self, kind: &str) -> Result<(), String> {
        const IMAGE: &[&str] = &["image", "svg"];
        let specific: [(&str, bool, &[&str]); 25] = [
            ("pageSize", self.page_size.is_some(), &["section"]),
            ("pageMargins", self.page_margins.is_some(), &["section"]),
            ("header", self.header.is_some(), &["section"]),
            ("footer", self.footer.is_some(), &["section"]),
            ("watermark", self.watermark.is_some(), &["section"]),
            (
                "snakingColumns",
                self.snaking_columns.is_some(),
                &["columns"],
            ),
            ("type", self.list_type.is_some(), &["ul", "ol"]),
            ("start", self.start.is_some(), &["ol"]),
            ("reversed", self.reversed.is_some(), &["ol"]),
            ("separator", self.separator.is_some(), &["ol"]),
            ("layout", self.layout.is_some(), &["table"]),
            ("tableAlignment", self.table_alignment.is_some(), &["table"]),
            ("fit", self.fit.is_some(), &["image", "svg", "qr"]),
            ("cover", self.cover.is_some(), IMAGE),
            ("maxWidth", self.max_width.is_some(), IMAGE),
            ("maxHeight", self.max_height.is_some(), IMAGE),
            ("minWidth", self.min_width.is_some(), IMAGE),
            ("minHeight", self.min_height.is_some(), IMAGE),
            ("linkToFile", self.link_to_file.is_some(), IMAGE),
            ("foreground", self.foreground.is_some(), &["qr"]),
            ("padding", self.padding.is_some(), &["qr"]),
            ("version", self.version.is_some(), &["qr"]),
            ("eccLevel", self.ecc_level.is_some(), &["qr"]),
            ("mode", self.mode.is_some(), &["qr"]),
            ("mask", self.mask.is_some(), &["qr"]),
        ];
        let icon = [("icon", self.icon.is_some(), &["attachment"][..])];
        match specific
            .iter()
            .chain(&icon)
            .find(|(_, on, kinds)| *on && !kinds.contains(&kind))
        {
            Some((key, _, kinds)) => Err(format!(
                "`{key}` applies to {} nodes, not to a {} node",
                kinds
                    .iter()
                    .map(|k| format!("`{k}`"))
                    .collect::<Vec<_>>()
                    .join(" / "),
                if kind == "empty" {
                    "content-less".to_string()
                } else {
                    format!("`{kind}`")
                },
            )),
            None => Ok(()),
        }
    }

    fn into_object(self) -> ContentObject {
        let raw = self;
        let RawObject {
            text,
            stack,
            columns,
            ul,
            ol,
            table,
            layout,
            image,
            svg,
            canvas,
            link,
            link_to_page,
            link_to_destination,
            width,
            height,
            fit,
            cover,
            max_width,
            max_height,
            min_width,
            min_height,
            column_gap,
            snaking_columns,
            list_type,
            marker_color,
            start,
            reversed,
            separator,
            item_list_type,
            counter,
            page_break,
            page_orientation,
            absolute_position,
            relative_position,
            section,
            page_size,
            page_margins,
            header,
            footer,
            watermark,
            attachment,
            icon,
            link_to_file,
            qr,
            foreground,
            padding,
            version,
            ecc_level,
            mode,
            mask,
            toc,
            toc_item,
            toc_style,
            toc_margin,
            toc_number_style,
            outline,
            outline_text,
            outline_expanded,
            outline_parent_id,
            page_reference,
            text_reference,
            style,
            margin,
            margin_left,
            margin_top,
            margin_right,
            margin_bottom,
            unbreakable,
            id,
            headline_level,
            font,
            font_size,
            bold,
            italics,
            color,
            mut background,
            alignment,
            line_height,
            character_spacing,
            opacity,
            decoration,
            leading_indent,
            preserve_leading_spaces,
            sup,
            sub,
            no_wrap,
            word_break,
            preserve_trailing_spaces,
            decoration_style,
            decoration_color,
            decoration_thickness,
            font_features,
            vertical_alignment,
            table_alignment,
            col_span,
            row_span,
            fill_color,
            fill_opacity,
            overlay_pattern,
            overlay_opacity,
            border,
            border_color,
        } = raw;

        let image_node = |content| {
            NodeKind::Image(Box::new(ImageNode {
                content,
                fit,
                cover,
                max_width,
                max_height,
                min_width,
                min_height,
                link_to_file,
            }))
        };
        let list_node = |ordered, items| {
            NodeKind::List(Box::new(ListNode {
                ordered,
                items,
                list_type,
                start,
                reversed,
                separator,
            }))
        };
        // pdfmake `DocPreprocessor.preprocessNode` order. A `pageReference` or
        // `textReference` replaces the text of a text node.
        let kind = if let Some(content) = section {
            NodeKind::Section(Box::new(SectionNode {
                content: *content,
                page_size,
                page_margins,
                header,
                footer,
                watermark,
                background: background.take(),
            }))
        } else if let Some(columns) = columns {
            NodeKind::Columns(ColumnsNode {
                columns,
                snaking: snaking_columns,
            })
        } else if let Some(stack) = stack {
            NodeKind::Stack(stack)
        } else if let Some(items) = ul {
            list_node(false, items)
        } else if let Some(items) = ol {
            list_node(true, items)
        } else if let Some(table) = table {
            NodeKind::Table(Box::new(TableNode {
                table,
                layout,
                alignment: table_alignment,
            }))
        } else if let Some(text) = text {
            match (text_reference, page_reference) {
                (Some(id), _) => NodeKind::TextReference(id),
                (None, Some(id)) => NodeKind::PageReference(id),
                (None, None) => NodeKind::Text(text),
            }
        } else if let Some(toc) = toc {
            NodeKind::Toc(toc)
        } else if let Some(src) = image {
            image_node(ImageContent::Raster(src))
        } else if let Some(markup) = svg {
            image_node(ImageContent::Svg(markup))
        } else if let Some(vectors) = canvas {
            NodeKind::Canvas(vectors)
        } else if let Some(data) = qr {
            NodeKind::Qr(Box::new(QrNode {
                data,
                foreground,
                fit,
                padding,
                version,
                ecc_level,
                mode,
                mask,
            }))
        } else if let Some(file) = attachment {
            NodeKind::Attachment(Box::new(AttachmentNode { file, icon }))
        } else if let Some(id) = text_reference {
            NodeKind::TextReference(id)
        } else if let Some(id) = page_reference {
            NodeKind::PageReference(id)
        } else {
            NodeKind::Empty
        };

        let inline = Style {
            extends: None,
            font,
            font_size,
            bold,
            italics,
            color,
            background: background.flatten().as_ref().and_then(background_fill),
            alignment,
            line_height,
            character_spacing,
            margin,
            margin_left,
            margin_top,
            margin_right,
            margin_bottom,
            column_gap,
            decoration,
            link,
            link_to_page,
            link_to_destination,
            opacity,
            leading_indent,
            preserve_leading_spaces,
            sup,
            sub,
            no_wrap,
            word_break,
            preserve_trailing_spaces,
            decoration_style,
            decoration_color,
            decoration_thickness,
            font_features,
            fill_color,
            fill_opacity,
            marker_color,
        };
        ContentObject {
            kind,
            props: NodeProps {
                style,
                inline,
                width,
                height,
                page_break,
                page_orientation,
                absolute_position,
                relative_position,
                unbreakable,
                id,
                headline_level,
                toc_item,
                toc_style,
                toc_margin,
                toc_number_style,
                outline,
                outline_text,
                outline_expanded,
                outline_parent_id,
                item_list_type,
                counter,
                cell: CellProps {
                    vertical_alignment,
                    col_span,
                    row_span,
                    overlay_pattern,
                    overlay_opacity,
                    border,
                    border_color,
                },
            },
        }
    }
}

impl From<ContentObject> for RawObject {
    fn from(obj: ContentObject) -> Self {
        let ContentObject { kind, props } = obj;
        let NodeProps {
            style,
            inline,
            width,
            height,
            page_break,
            page_orientation,
            absolute_position,
            relative_position,
            unbreakable,
            id,
            headline_level,
            toc_item,
            toc_style,
            toc_margin,
            toc_number_style,
            outline,
            outline_text,
            outline_expanded,
            outline_parent_id,
            item_list_type,
            counter,
            cell,
        } = props;
        let Style {
            extends: _,
            font,
            font_size,
            bold,
            italics,
            color,
            background,
            alignment,
            line_height,
            character_spacing,
            margin,
            margin_left,
            margin_top,
            margin_right,
            margin_bottom,
            column_gap,
            decoration,
            link,
            link_to_page,
            link_to_destination,
            opacity,
            leading_indent,
            preserve_leading_spaces,
            sup,
            sub,
            no_wrap,
            word_break,
            preserve_trailing_spaces,
            decoration_style,
            decoration_color,
            decoration_thickness,
            font_features,
            fill_color,
            fill_opacity,
            marker_color,
        } = inline;
        let CellProps {
            vertical_alignment,
            col_span,
            row_span,
            overlay_pattern,
            overlay_opacity,
            border,
            border_color,
        } = cell;
        let mut raw = RawObject {
            link,
            link_to_page,
            link_to_destination,
            width,
            height,
            column_gap,
            item_list_type,
            counter,
            marker_color,
            page_break,
            page_orientation,
            absolute_position,
            relative_position,
            toc_item,
            toc_style,
            toc_margin,
            toc_number_style,
            outline,
            outline_text,
            outline_expanded,
            outline_parent_id,
            style,
            margin,
            margin_left,
            margin_top,
            margin_right,
            margin_bottom,
            unbreakable,
            id,
            headline_level,
            font,
            font_size,
            bold,
            italics,
            color,
            background: background.as_ref().map(|c| Some(background_value(c))),
            alignment,
            line_height,
            character_spacing,
            opacity,
            decoration,
            leading_indent,
            preserve_leading_spaces,
            sup,
            sub,
            no_wrap,
            word_break,
            preserve_trailing_spaces,
            decoration_style,
            decoration_color,
            decoration_thickness,
            font_features,
            vertical_alignment,
            col_span,
            row_span,
            fill_color,
            fill_opacity,
            overlay_pattern,
            overlay_opacity,
            border,
            border_color,
            ..Default::default()
        };
        match kind {
            NodeKind::Section(s) => {
                let SectionNode {
                    content,
                    page_size,
                    page_margins,
                    header,
                    footer,
                    watermark,
                    background,
                } = *s;
                raw.section = Some(Box::new(content));
                raw.page_size = page_size;
                raw.page_margins = page_margins;
                raw.header = header;
                raw.footer = footer;
                raw.watermark = watermark;
                raw.background = background;
            }
            NodeKind::Columns(c) => {
                raw.columns = Some(c.columns);
                raw.snaking_columns = c.snaking;
            }
            NodeKind::Stack(items) => raw.stack = Some(items),
            NodeKind::List(l) => {
                let ListNode {
                    ordered,
                    items,
                    list_type,
                    start,
                    reversed,
                    separator,
                } = *l;
                if ordered {
                    raw.ol = Some(items);
                } else {
                    raw.ul = Some(items);
                }
                raw.list_type = list_type;
                raw.start = start;
                raw.reversed = reversed;
                raw.separator = separator;
            }
            NodeKind::Table(t) => {
                let TableNode {
                    table,
                    layout,
                    alignment,
                } = *t;
                raw.table = Some(table);
                raw.layout = layout;
                raw.table_alignment = alignment;
            }
            NodeKind::Text(text) => raw.text = Some(text),
            NodeKind::Toc(toc) => raw.toc = Some(toc),
            NodeKind::Image(i) => {
                let ImageNode {
                    content,
                    fit,
                    cover,
                    max_width,
                    max_height,
                    min_width,
                    min_height,
                    link_to_file,
                } = *i;
                match content {
                    ImageContent::Raster(src) => raw.image = Some(src),
                    ImageContent::Svg(markup) => raw.svg = Some(markup),
                }
                raw.fit = fit;
                raw.cover = cover;
                raw.max_width = max_width;
                raw.max_height = max_height;
                raw.min_width = min_width;
                raw.min_height = min_height;
                raw.link_to_file = link_to_file;
            }
            NodeKind::Canvas(vectors) => raw.canvas = Some(vectors),
            NodeKind::Qr(q) => {
                let QrNode {
                    data,
                    foreground,
                    fit,
                    padding,
                    version,
                    ecc_level,
                    mode,
                    mask,
                } = *q;
                raw.qr = Some(data);
                raw.foreground = foreground;
                raw.fit = fit;
                raw.padding = padding;
                raw.version = version;
                raw.ecc_level = ecc_level;
                raw.mode = mode;
                raw.mask = mask;
            }
            NodeKind::Attachment(a) => {
                raw.attachment = Some(a.file);
                raw.icon = a.icon;
            }
            NodeKind::PageReference(id) => raw.page_reference = Some(id),
            NodeKind::TextReference(id) => raw.text_reference = Some(id),
            NodeKind::Empty => {}
        }
        raw
    }
}
