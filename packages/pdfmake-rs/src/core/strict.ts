// The `strict` option: reports document properties the engine ignores.
import { PdfMakeError, type UnknownProperty } from "./errors.js";

/**
 * pdfmake 0.3 properties the engine accepts but does not render yet (see the header of
 * `types/document.ts`); any other ignored property is reported as unknown (often a typo).
 */
const PDFMAKE_PROPERTIES = new Set([
  // links, positioning, references, outlines and table of contents
  "link",
  "linkToPage",
  "linkToDestination",
  "linkToFile",
  "absolutePosition",
  "relativePosition",
  "pageReference",
  "textReference",
  "toc",
  "tocItem",
  "tocStyle",
  "tocNumberStyle",
  "tocMargin",
  "outline",
  "outlineText",
  "outlineExpanded",
  "outlineParentId",
  // other elements
  "canvas",
  "qr",
  "attachment",
  "icon",
  // text and styles
  "sup",
  "sub",
  "noWrap",
  "wordBreak",
  "fontFeatures",
  "decorationStyle",
  "decorationColor",
  "decorationThickness",
  "marginTop",
  "marginRight",
  "marginBottom",
  "marginLeft",
  "preserveTrailingSpaces",
  "markerColor",
  "extends",
  // tables and columns
  "verticalAlignment",
  "overlayPattern",
  "overlayOpacity",
  "tableAlignment",
  "snakingColumns",
  "hLineStyle",
  "vLineStyle",
  // document settings
  "watermark",
  "patterns",
  "attachments",
  "files",
  "version",
  "subset",
  "tagged",
  "displayTitle",
  "language",
  "creationDate",
  "modDate",
  "trapped",
]);

/** Most properties listed in an error message; `PdfMakeError.properties` has all of them. */
const MESSAGE_LIMIT = 10;

export function classify(paths: readonly string[]): UnknownProperty[] {
  return paths.map((path) => {
    const property = path.slice(path.lastIndexOf(".") + 1).replace(/\[\d+\]$/, "");
    return { path, property, kind: PDFMAKE_PROPERTIES.has(property) ? "unsupported" : "unknown" };
  });
}

/** Throws (`strict: true`) or warns (`strict: "warn"`) about ignored document properties. */
export function reportUnknownProperties(paths: readonly string[], strict: true | "warn"): void {
  if (paths.length === 0) {
    return;
  }
  const properties = classify(paths);
  const listed = properties
    .slice(0, MESSAGE_LIMIT)
    .map((p) => `${p.path} (${p.kind})`)
    .join(", ");
  const more = properties.length > MESSAGE_LIMIT ? ` and ${properties.length - MESSAGE_LIMIT} more` : "";
  const message = `The document has properties pdfmake-rs ignores: ${listed}${more}`;
  if (strict === "warn") {
    console.warn(message);
  } else {
    throw new PdfMakeError("UNKNOWN_PROPERTIES", message, { properties });
  }
}
