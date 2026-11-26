// Type-level compatibility with @types/pdfmake (a devDependency used only here).
// Checked by `pnpm test:types`; nothing in this file runs.
import type * as Theirs from "pdfmake/interfaces";
import type * as Ours from "../../src/types/index.js";

declare const doc: Theirs.TDocumentDefinitions;
declare const content: Theirs.Content;
declare const layout: Theirs.CustomTableLayout;
declare const fonts: Theirs.TFontDictionary;
declare const vfs: Theirs.TVirtualFileSystem;
declare const container: Theirs.TFontContainer;
declare const style: Theirs.Style;

// Anything typed for pdfmake is accepted by pdfmake-rs.
export const checks: [
  Ours.TDocumentDefinitions,
  Ours.Content,
  Ours.CustomTableLayout,
  Ours.TFontDictionary,
  Ours.TVirtualFileSystem,
  Ours.TFontContainer,
  Ours.Style,
] = [doc, content, layout, fonts, vfs, container, style];

// Typical documents type-check without annotations on nested nodes.
export const sample: Ours.TDocumentDefinitions = {
  pageSize: "A4",
  pageMargins: [40, 60],
  header: (page, count) => ({ text: `${page} / ${count}`, alignment: "right", margin: [0, 20, 40, 0] }),
  background: (_page, size) => (size.orientation === "landscape" ? null : ""),
  content: [
    "plain",
    { text: ["mixed ", { text: "bold", bold: true }], style: ["body", { fontSize: 9 }] },
    {
      columns: [
        { width: "*", text: "a" },
        { width: 100, stack: ["b", "c"] },
      ],
      columnGap: 10,
    },
    { ul: ["x", { text: "y", listType: "square" }] },
    { ol: ["x", "y"], type: "lower-roman", separator: ["(", ")"] },
    {
      layout: {
        hLineWidth: (i, node) => (i === 0 || i === node.table.body.length ? 2 : 1),
        fillColor: (row) => (row % 2 ? "#eee" : null),
      },
      table: {
        headerRows: 1,
        widths: ["*", "auto"],
        body: [
          ["h1", "h2"],
          [{ text: "a", colSpan: 2 }, {}],
        ],
      },
    },
    { image: "logo", fit: [100, 100] },
    { svg: "<svg/>", width: 20 },
    { section: ["landscape"], pageOrientation: "landscape", header: "inherit" },
  ],
  images: { logo: { url: "https://example.com/logo.png", headers: { Authorization: "x" } } },
  pageBreakBefore: (node, queries) => node.headlineLevel === 1 && queries.getFollowingNodesOnPage().length === 0,
  styles: { body: { fontSize: 10, extends: "base" } },
  unbreakableOverflow: "error",
};
