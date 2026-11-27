//! The document outline (bookmarks) from the `outline` text nodes, like pdfkit's
//! `PDFOutline`: entries in the order they are laid out, nested in the entry whose `id` is
//! their `outlineParentId` when it came before them.

use std::collections::HashMap;

use pdf_writer::{Finish, Pdf, Ref, TextStr};

use crate::layout::LayoutResult;

struct Node<'a> {
    title: &'a str,
    expanded: bool,
    page: usize,
    x: f32,
    y: f32,
    children: Vec<usize>,
    item: Ref,
}

/// Writes the outline; returns the root's reference, or `None` without entries.
pub(super) fn write(
    pdf: &mut Pdf,
    alloc: &mut impl FnMut() -> Ref,
    layout: &LayoutResult,
    page_ids: &[Ref],
) -> Option<Ref> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (page, laid_out) in layout.pages.iter().enumerate() {
        for entry in laid_out.outlines() {
            let index = nodes.len();
            let parent = entry
                .parent_id
                .as_deref()
                .and_then(|id| by_id.get(id).copied());
            match parent {
                Some(p) => nodes[p].children.push(index),
                None => roots.push(index),
            }
            if let Some(ref id) = entry.id {
                by_id.insert(id, index);
            }
            nodes.push(Node {
                title: &entry.title,
                expanded: entry.expanded,
                page,
                x: entry.x,
                y: entry.y,
                children: Vec::new(),
                item: alloc(),
            });
        }
    }
    if roots.is_empty() {
        return None;
    }

    let root = alloc();
    let mut outline = pdf.outline(root);
    outline.first(nodes[roots[0]].item);
    outline.last(nodes[*roots.last().unwrap()].item);
    outline.count(visible(&nodes, &roots));
    outline.finish();
    write_level(pdf, layout, page_ids, &nodes, &roots, root);
    Some(root)
}

/// Entries shown below these siblings: themselves and the children of the expanded ones.
fn visible(nodes: &[Node], siblings: &[usize]) -> i32 {
    siblings
        .iter()
        .map(|&i| {
            1 + if nodes[i].expanded {
                visible(nodes, &nodes[i].children)
            } else {
                0
            }
        })
        .sum()
}

fn write_level(
    pdf: &mut Pdf,
    layout: &LayoutResult,
    page_ids: &[Ref],
    nodes: &[Node],
    siblings: &[usize],
    parent: Ref,
) {
    for (k, &i) in siblings.iter().enumerate() {
        let node = &nodes[i];
        let mut item = pdf.outline_item(node.item);
        item.title(TextStr(node.title)).parent(parent);
        if k > 0 {
            item.prev(nodes[siblings[k - 1]].item);
        }
        if let Some(&next) = siblings.get(k + 1) {
            item.next(nodes[next].item);
        }
        if let (Some(&first), Some(&last)) = (node.children.first(), node.children.last()) {
            item.first(nodes[first].item).last(nodes[last].item);
            // Positive when open, negative when closed (the entries shown when opened).
            let count = visible(nodes, &node.children);
            item.count(if node.expanded { count } else { -count });
        }
        let page_h = layout.pages[node.page].size.height;
        item.dest()
            .page(page_ids[node.page])
            .xyz(node.x, page_h - node.y, None);
        item.finish();
        write_level(pdf, layout, page_ids, nodes, &node.children, node.item);
    }
}
