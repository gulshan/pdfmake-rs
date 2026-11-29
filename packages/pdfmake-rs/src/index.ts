// Browser entry: `import engine from "pdfmake-rs"`.
import type { PdfDocument, PdfEngine, WasmSource } from "./types/index.js";
import { configApi, generate } from "./core/api.js";
import { downloadPdf, openPdf } from "./core/browser.js";
import { PDFMAKE_BROWSER_FONTS, createEngine, validateArguments } from "./core/engine.js";
import type { Rendered } from "./core/engine.js";
import { toBase64, toBlob, toDataUrl, toReadableStream } from "./core/output.js";
import { loadWasm } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfError } from "./core/errors.js";
export { downloadPdf, openPdf } from "./core/browser.js";
export { defineContent, defineDocument, defineStyles, defineTableLayout } from "./core/define.js";

/**
 * Loads the WebAssembly module now instead of on the first `createPdf`, from `source` instead
 * of the file next to this module. Shared by every engine; `source` is ignored once loading
 * has started.
 */
export const initWasm = (source?: WasmSource): Promise<void> => loadWasm(source);

function pdfDocument({ bytes, pageCount }: Rendered): PdfDocument {
  return {
    pageCount,
    getBuffer: () => bytes,
    getBase64: () => toBase64(bytes),
    getDataUrl: () => toDataUrl(toBase64(bytes)),
    getBlob: () => toBlob(bytes),
    getStream: () => toReadableStream(bytes),
    download: (fileName) => downloadPdf(bytes, fileName),
    open: (win) => openPdf(bytes, win),
  };
}

/** Creates an independent engine with its own fonts, files and settings. */
export function createPdfEngine(): PdfEngine {
  const engine = createEngine(PDFMAKE_BROWSER_FONTS);
  const createPdf: PdfEngine["createPdf"] = async (docDefinition, options) => {
    validateArguments(docDefinition, options);
    const print = options?.openActionAsPrint ?? false;
    return pdfDocument(await generate(engine, docDefinition, options, print, () => loadWasm()));
  };
  const render: PdfEngine["render"] = async (docDefinition, options) =>
    (await createPdf(docDefinition, options)).getBuffer();
  return Object.assign(configApi(engine), { createPdf, render });
}

const defaultEngine: PdfEngine = createPdfEngine();
export default defaultEngine;

/** `createPdf` of the default engine. */
export const createPdf: PdfEngine["createPdf"] = (docDefinition, options) =>
  defaultEngine.createPdf(docDefinition, options);

/** `render` of the default engine. */
export const render: PdfEngine["render"] = (docDefinition, options) => defaultEngine.render(docDefinition, options);
