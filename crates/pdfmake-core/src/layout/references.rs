//! Tables of contents and page / text references, the way pdfmake's `DocPreprocessor` and
//! `DocMeasure.measureToc` prepare them: before layout, `tocItem` text nodes get ids, each
//! `toc` becomes its title and a borderless table of entries, a `pageReference` becomes the
//! placeholder text `00000` and a `textReference` the referenced node's text. Page numbers
//! replace the placeholders after layout (see `LayoutEngine::resolve_page_refs`).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::model::{
    Alignment, ContentNode, ContentObject, Dimension, DocumentDefinition, DynamicContent, NodeKind,
    NodeProps, PageMarginsSpec, Style, TableDefinition, TableLayoutSpec, TableNode, TableWidths,
    Toc, DEFAULT_TOC_ID,
};
use crate::PdfMakeError;

/// Text measured for a page number before it is known (pdfmake's placeholder).
pub(crate) const PAGE_NUMBER_PLACEHOLDER: &str = "00000";

/// The document with tables of contents and references prepared for layout (borrowed when
/// it has none).
pub(crate) fn prepare(
    doc: &DocumentDefinition,
) -> Result<Cow<'_, DocumentDefinition>, PdfMakeError> {
    if !doc_nodes(doc).any(uses_references) {
        return Ok(Cow::Borrowed(doc));
    }
    let mut doc = doc.clone();

    // 1. Ids for `tocItem` nodes and the entries of each table of contents, in document order.
    let mut refs = Refs::default();
    for node in doc_nodes(&doc) {
        refs.find_outline_tocs(node);
    }
    for node in doc_nodes_mut(&mut doc) {
        refs.assign_ids(node);
    }
    // 2. Where each id points: the destination of its outermost text node (pdfmake's
    //    `_nodeRef`, whose first line is the page) and its own text (`_textNodeRef.text`).
    for node in doc_nodes(&doc) {
        refs.locate(node, None);
    }
    // 3. Rewrite.
    for node in doc_nodes_mut(&mut doc) {
        refs.rewrite(node)?;
    }
    Ok(Cow::Owned(doc))
}

#[derive(Default)]
struct Refs {
    /// Entries (item node ids) per table of contents id.
    tocs: HashMap<String, Vec<String>>,
    /// Tables of contents with `outlines`: their entries are also outline entries.
    outline_tocs: HashSet<String>,
    /// Item node id -> its entry properties, filled when located.
    entries: HashMap<String, Entry>,
    /// Id of a text node -> the destination of its outermost text node.
    targets: HashMap<String, String>,
    /// Ids whose text is needed (entries and `textReference` targets) -> that text.
    wanted: HashSet<String>,
    texts: HashMap<String, ContentNode>,
}

#[derive(Default, Clone)]
struct Entry {
    style: Option<crate::model::StyleRef>,
    margin: Option<PageMarginsSpec>,
    number_style: Option<crate::model::StyleRef>,
}

impl Refs {
    fn find_outline_tocs(&mut self, node: &ContentNode) {
        match node {
            ContentNode::Object(obj) => {
                if let NodeKind::Toc(ref toc) = obj.kind {
                    if toc.outlines == Some(true) {
                        let id = toc.id.as_deref().unwrap_or(DEFAULT_TOC_ID);
                        self.outline_tocs.insert(id.to_string());
                    }
                }
                children(obj).for_each(|n| self.find_outline_tocs(n));
            }
            ContentNode::Array(items) => items.iter().for_each(|n| self.find_outline_tocs(n)),
            _ => {}
        }
    }

    fn assign_ids(&mut self, node: &mut ContentNode) {
        let ContentNode::Object(obj) = node else {
            if let ContentNode::Array(items) = node {
                items.iter_mut().for_each(|n| self.assign_ids(n));
            }
            return;
        };
        if obj.kind.is_text() {
            if let Some(item) = obj.props.toc_item.take() {
                if item
                    .ids()
                    .iter()
                    .any(|toc| self.outline_tocs.contains(*toc))
                {
                    obj.props.outline.get_or_insert(true);
                }
                for toc in item.ids() {
                    let entries = self.tocs.entry(toc.to_string()).or_default();
                    let id = obj
                        .props
                        .id
                        .get_or_insert_with(|| format!("toc-{toc}-{}", entries.len()))
                        .clone();
                    entries.push(id.clone());
                    self.wanted.insert(id.clone());
                    self.entries.insert(
                        id,
                        Entry {
                            style: obj.props.toc_style.clone(),
                            margin: obj.props.toc_margin.clone(),
                            number_style: obj.props.toc_number_style.clone(),
                        },
                    );
                }
                obj.props.toc_item = Some(item);
            }
            if let NodeKind::TextReference(ref id) = obj.kind {
                self.wanted.insert(id.clone());
            }
        }
        for child in children_mut(obj) {
            self.assign_ids(child);
        }
    }

    /// `outer`: destination of the enclosing text node (`None` outside text).
    fn locate(&mut self, node: &ContentNode, outer: Option<&str>) {
        let ContentNode::Object(obj) = node else {
            if let ContentNode::Array(items) = node {
                items.iter().for_each(|n| self.locate(n, outer));
            }
            return;
        };
        let mut inner = outer;
        let own;
        if obj.kind.is_text() {
            if inner.is_none() {
                own = super::node::node_id(obj).map(str::to_string);
                inner = own.as_deref();
            }
            if let (Some(id), Some(target)) = (obj.props.id.as_deref(), inner) {
                self.targets
                    .entry(id.to_string())
                    .or_insert_with(|| target.to_string());
                if self.wanted.contains(id) && !self.texts.contains_key(id) {
                    // pdfmake: a reference's text is its placeholder.
                    let text = match obj.kind {
                        NodeKind::Text(ref t) => (**t).clone(),
                        NodeKind::PageReference(_) => PAGE_NUMBER_PLACEHOLDER.into(),
                        _ => ContentNode::empty(),
                    };
                    self.texts.insert(id.to_string(), text);
                }
            }
        } else {
            inner = None;
        }
        for child in children(obj) {
            // Only text arrays keep the enclosing text node (pdfmake's `parentNode`).
            let in_text = obj.kind.text().is_some_and(|t| std::ptr::eq(t, child));
            self.locate(child, if in_text { inner } else { None });
        }
    }

    fn rewrite(&self, node: &mut ContentNode) -> Result<(), PdfMakeError> {
        let ContentNode::Object(obj) = node else {
            if let ContentNode::Array(items) = node {
                for n in items {
                    self.rewrite(n)?;
                }
            }
            return Ok(());
        };
        for child in children_mut(obj) {
            self.rewrite(child)?;
        }
        match obj.kind {
            NodeKind::PageReference(ref mut id) => {
                let target = self.targets.get(id).ok_or_else(|| not_found("Page", id))?;
                let id = std::mem::replace(id, target.clone());
                obj.props.inline.link_to_destination = Some(id);
            }
            NodeKind::TextReference(ref id) => {
                let text = self.texts.get(id).ok_or_else(|| not_found("Text", id))?;
                obj.props.inline.link_to_destination = Some(id.clone());
                obj.kind = NodeKind::Text(Box::new(text.clone()));
            }
            NodeKind::Toc(ref toc) => obj.kind = NodeKind::Stack(self.expand_toc(toc)?),
            _ => {}
        }
        Ok(())
    }

    /// pdfmake `measureToc` / `processToc`: the title, then a table with one row per entry:
    /// its text (left) and page number (right), both linking to the entry.
    fn expand_toc(&self, toc: &Toc) -> Result<Vec<ContentNode>, PdfMakeError> {
        let id = toc.id.as_deref().unwrap_or(DEFAULT_TOC_ID);
        let mut items: Vec<&String> = self
            .tocs
            .get(id)
            .map(|v| v.iter().collect())
            .unwrap_or_default();
        if items.is_empty() && toc.hide_empty == Some(true) {
            return Ok(Vec::new());
        }
        let mut out: Vec<ContentNode> = toc.title.iter().map(|t| (**t).clone()).collect();
        if items.is_empty() {
            return Ok(out);
        }
        if toc.sort_by.as_deref() == Some("title") {
            let key = |id: &String| {
                let text = self
                    .texts
                    .get(id)
                    .and_then(super::text::flatten_text)
                    .unwrap_or_default();
                (text.to_lowercase(), text)
            };
            items.sort_by_cached_key(|id| key(id));
        }
        let text_margin = toc
            .text_margin
            .clone()
            .unwrap_or(PageMarginsSpec::Quad([0.0; 4]));
        let mut body = Vec::with_capacity(items.len());
        for item in items {
            let entry = self.entries.get(item).cloned().unwrap_or_default();
            let target = self
                .targets
                .get(item)
                .ok_or_else(|| not_found("Page", item))?;
            let margin = entry.margin.unwrap_or_else(|| text_margin.clone());
            let m = margin.resolve();
            let text = ContentObject {
                kind: NodeKind::Text(Box::new(
                    self.texts
                        .get(item)
                        .cloned()
                        .unwrap_or_else(ContentNode::empty),
                )),
                props: NodeProps {
                    style: entry.style.clone().or_else(|| toc.text_style.clone()),
                    inline: Style {
                        link_to_destination: Some(target.clone()),
                        alignment: Some(Alignment::Left),
                        margin: Some(margin),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            };
            // A prepared page reference: the page number of `target`.
            let number = ContentObject {
                kind: NodeKind::PageReference(target.clone()),
                props: NodeProps {
                    style: entry
                        .number_style
                        .or_else(|| toc.number_style.clone())
                        .or_else(|| toc.text_style.clone()),
                    inline: Style {
                        link_to_destination: Some(target.clone()),
                        alignment: Some(Alignment::Right),
                        margin: Some(PageMarginsSpec::Quad([0.0, m.top, 0.0, m.bottom])),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            };
            body.push(vec![text.into(), number.into()]);
        }
        out.push(
            ContentObject::new(NodeKind::Table(Box::new(TableNode {
                table: TableDefinition {
                    body,
                    widths: Some(TableWidths::PerColumn(vec![
                        Dimension::Fill,
                        Dimension::Auto,
                    ])),
                    dont_break_rows: Some(true),
                    ..Default::default()
                },
                layout: Some(TableLayoutSpec::Name("noBorders".into())),
                alignment: None,
            })))
            .into(),
        );
        Ok(out)
    }
}

fn not_found(kind: &str, id: &str) -> PdfMakeError {
    PdfMakeError::InvalidDocument(format!("{kind} reference id not found: {id}"))
}

fn uses_references(node: &ContentNode) -> bool {
    match node {
        ContentNode::Object(o) => {
            matches!(
                o.kind,
                NodeKind::Toc(_) | NodeKind::PageReference(_) | NodeKind::TextReference(_)
            ) || o.props.toc_item.is_some()
                || children(o).any(uses_references)
        }
        ContentNode::Array(items) => items.iter().any(uses_references),
        _ => false,
    }
}

/// Child nodes, in document order.
fn children(obj: &ContentObject) -> impl Iterator<Item = &ContentNode> {
    let (single, list, table): (Option<&ContentNode>, &[ContentNode], _) = match obj.kind {
        NodeKind::Section(ref s) => (Some(&s.content), &[], None),
        NodeKind::Text(ref t) => (Some(&**t), &[], None),
        NodeKind::Toc(ref t) => (t.title.as_deref(), &[], None),
        NodeKind::Stack(ref items) => (None, items, None),
        NodeKind::Columns(ref c) => (None, &c.columns, None),
        NodeKind::List(ref l) => (None, &l.items, None),
        NodeKind::Table(ref t) => (None, &[], Some(&t.table)),
        _ => (None, &[], None),
    };
    single
        .into_iter()
        .chain(list)
        .chain(table.into_iter().flat_map(|t| t.body.iter().flatten()))
}

fn children_mut(obj: &mut ContentObject) -> impl Iterator<Item = &mut ContentNode> {
    let (single, list, table): (Option<&mut ContentNode>, &mut [ContentNode], _) = match obj.kind {
        NodeKind::Section(ref mut s) => (Some(&mut s.content), &mut [], None),
        NodeKind::Text(ref mut t) => (Some(&mut **t), &mut [], None),
        NodeKind::Toc(ref mut t) => (t.title.as_deref_mut(), &mut [], None),
        NodeKind::Stack(ref mut items) => (None, items, None),
        NodeKind::Columns(ref mut c) => (None, &mut c.columns, None),
        NodeKind::List(ref mut l) => (None, &mut l.items, None),
        NodeKind::Table(ref mut t) => (None, &mut [], Some(&mut t.table)),
        _ => (None, &mut [], None),
    };
    single
        .into_iter()
        .chain(list)
        .chain(table.into_iter().flat_map(|t| t.body.iter_mut().flatten()))
}

/// The content and the static header, footer and background.
fn doc_nodes(doc: &DocumentDefinition) -> impl Iterator<Item = &ContentNode> {
    let statics = [&doc.header, &doc.footer, &doc.background]
        .into_iter()
        .flatten()
        .filter_map(|d| match d {
            DynamicContent::Static(input) => Some(input.as_slice()),
            _ => None,
        })
        .flatten();
    doc.content.as_slice().into_iter().chain(statics)
}

fn doc_nodes_mut(doc: &mut DocumentDefinition) -> impl Iterator<Item = &mut ContentNode> {
    let statics = [&mut doc.header, &mut doc.footer, &mut doc.background]
        .into_iter()
        .flatten()
        .filter_map(|d| match d {
            DynamicContent::Static(input) => Some(input.as_mut_slice()),
            _ => None,
        })
        .flatten();
    doc.content.as_mut_slice().into_iter().chain(statics)
}
