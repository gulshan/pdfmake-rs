// Identity helpers for type inference (like `defineConfig`): they return their argument
// unchanged, so editors check and complete documents written in plain JavaScript.
import type { Content, CustomTableLayout, StyleDictionary, TDocumentDefinitions } from "../types/index.js";

/** A document definition, typed (callbacks such as `header(page, count)` included). */
export function defineDocument<T extends TDocumentDefinitions>(docDefinition: T): T {
  return docDefinition;
}

/** Content to reuse in documents, typed. */
export function defineContent<T extends Content>(content: T): T {
  return content;
}

/** A table layout for `addTableLayouts` or a table's `layout`, with typed callbacks. */
export function defineTableLayout<T extends CustomTableLayout>(layout: T): T {
  return layout;
}

/** A style dictionary for a document's `styles`, typed. */
export function defineStyles<T extends StyleDictionary>(styles: T): T {
  return styles;
}
