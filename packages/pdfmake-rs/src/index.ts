// Browser entry: `import pdfMake from "pdfmake-rs"`.
import type { OutputDocumentBrowser, PdfMakeBrowser, WasmSource } from "./types/index.js";
import { configApi, generate, generateSync } from "./core/api.js";
import { downloadPdf, openWindow, showPdf } from "./core/browser.js";
import { PDFMAKE_BROWSER_FONTS, createEngine, validateArguments } from "./core/engine.js";
import { PdfMakeError } from "./core/errors.js";
import { once, syncDocument, toBase64, toBlob, toDataUrl, toReadableStream } from "./core/output.js";
import { isWasmLoaded, loadWasm } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfMakeError } from "./core/errors.js";
export { downloadPdf, openPdf } from "./core/browser.js";
export { defineContent, defineDocument, defineStyles, defineTableLayout } from "./core/define.js";

/** The sync API cannot fetch the `.wasm` file: `initWasm()` must have finished. */
function requireWasm(): void {
  if (!isWasmLoaded()) {
    throw new PdfMakeError(
      "WASM_NOT_LOADED",
      "createPdfSync: the WebAssembly module is not loaded; call `await pdfMake.initWasm()` first",
    );
  }
}

const identity = (bytes: Uint8Array) => bytes;

/** Creates an independent pdfmake instance with its own fonts, files and settings. */
export function createPdfMake(): PdfMakeBrowser {
  const engine = createEngine(PDFMAKE_BROWSER_FONTS);
  let source: WasmSource | undefined;
  const load = () => loadWasm(source);
  const initWasm = (wasmSource?: WasmSource) => {
    source ??= wasmSource;
    return load();
  };
  const createPdf: PdfMakeBrowser["createPdf"] = (docDefinition, options): OutputDocumentBrowser => {
    validateArguments(docDefinition, options);
    const pdf = once(
      (print) => generate(engine, docDefinition, options, print, load),
      options?.openActionAsPrint ?? false,
    );
    const bytes = async () => (await pdf.main()).bytes;
    return {
      getBuffer: bytes,
      getBase64: async () => toBase64(await bytes()),
      getDataUrl: async () => toDataUrl(toBase64(await bytes())),
      getBlob: async () => toBlob(await bytes()),
      getStream: async () => toReadableStream(await bytes()),
      getPageCount: async () => (await pdf.main()).pageCount,
      download: async (fileName) => downloadPdf(await bytes(), fileName),
      async open(win) {
        const target = openWindow(win);
        showPdf(target, await bytes());
      },
      async print(win) {
        const target = openWindow(win);
        showPdf(target, (await pdf.printable()).bytes);
      },
    };
  };
  const createPdfSync: PdfMakeBrowser["createPdfSync"] = (docDefinition, options) => {
    validateArguments(docDefinition, options);
    return syncDocument(
      () => generateSync(engine, docDefinition, options, options?.openActionAsPrint ?? false, requireWasm),
      identity,
      toBase64,
    );
  };
  const render: PdfMakeBrowser["render"] = (docDefinition, options) => createPdf(docDefinition, options).getBuffer();
  const renderSync: PdfMakeBrowser["renderSync"] = (docDefinition, options) =>
    createPdfSync(docDefinition, options).getBuffer();
  return Object.assign(configApi(engine, initWasm), { createPdf, createPdfSync, render, renderSync });
}

const pdfMake: PdfMakeBrowser = createPdfMake();
export default pdfMake;

/** `createPdf` of the default instance. */
export const createPdf: PdfMakeBrowser["createPdf"] = (docDefinition, options) =>
  pdfMake.createPdf(docDefinition, options);

/** `createPdfSync` of the default instance. */
export const createPdfSync: PdfMakeBrowser["createPdfSync"] = (docDefinition, options) =>
  pdfMake.createPdfSync(docDefinition, options);

/** `render` of the default instance. */
export const render: PdfMakeBrowser["render"] = (docDefinition, options) => pdfMake.render(docDefinition, options);

/** `renderSync` of the default instance. */
export const renderSync: PdfMakeBrowser["renderSync"] = (docDefinition, options) =>
  pdfMake.renderSync(docDefinition, options);
