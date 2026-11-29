// Type-level checks of the define* helpers: arguments are checked against the document types,
// callbacks get typed parameters, and the result keeps the argument's type.
// Checked by `pnpm test:types`; nothing in this file runs.
import { defineContent, defineDocument, defineStyles, defineTableLayout } from "../../src/core/define.js";
import type { CustomTableLayout, DocumentDefinition, TDocumentDefinitions } from "../../src/types/index.js";

const header = defineContent({ text: "Invoice", style: "title" });

export const styles = defineStyles({ title: { fontSize: 18, bold: true } });

export const zebra = defineTableLayout({
  // `row` is a number, `node` the table node.
  fillColor: (row, node) => (row % 2 && node.table.body.length > 2 ? "#eee" : null),
  hLineWidth: (i) => (i === 0 ? 2 : 1),
});
export const layout: CustomTableLayout = zebra;

export const doc = defineDocument({
  header: (page, count) => `${page.toFixed(0)} / ${count.toFixed(0)}`,
  content: [header, { table: { body: [["a"]] }, layout: zebra }],
  styles,
});
// The result keeps the argument's type and is a document definition.
export const titleSize: number = doc.styles.title.fontSize;
export const asPdfmake: TDocumentDefinitions = doc;
export const alias: DocumentDefinition = asPdfmake;

// @ts-expect-error `content` is required
defineDocument({ pageSize: "A4" });
// @ts-expect-error unknown property (a typo of `fontSize`)
defineStyles({ title: { fontSizee: 18 } });
// @ts-expect-error callbacks return numbers
defineTableLayout({ hLineWidth: () => "1" });
