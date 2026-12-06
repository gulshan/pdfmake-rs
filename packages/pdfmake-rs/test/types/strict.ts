// Type-level checks: what the engine rejects as an invalid document is a type error too.
// Checked by `pnpm test:types`; nothing in this file runs.
import type { Content, TDocumentDefinitions } from "../../src/types/index.js";

export const valid: Content[] = [
  { columns: [{ text: "a", width: "*" }, { text: "b", width: "auto" }, { text: "c", width: "30%" }, "d"] },
  { image: "logo", fit: [100, 100] },
  { qr: "x", fit: 80 },
  { table: { widths: ["*", "25%"], body: [["a", {}]] }, layout: "noBorders" },
];

export const invalid: Content[] = [
  // @ts-expect-error one content property per node
  { text: "a", stack: [] },
  // @ts-expect-error one content property per node
  { columns: [], ul: [] },
  // @ts-expect-error `fit` is not a text property
  { text: "a", fit: [1, 2] },
  // @ts-expect-error `layout` is not a stack property
  { stack: [], layout: "noBorders" },
  // @ts-expect-error unknown property
  { text: "a", fontSze: 3 },
  // @ts-expect-error unknown keyword
  { text: "a", decoration: "wavy" },
  // @ts-expect-error a width is a number, "auto", "*" or a percentage
  { columns: [{ text: "a", width: "star" }] },
  // @ts-expect-error margins have 1, 2 or 4 values
  { text: "a", margin: [1, 2, 3] },
];

// @ts-expect-error unknown document property
export const typo: TDocumentDefinitions = { content: [], pageSze: "A4" };
