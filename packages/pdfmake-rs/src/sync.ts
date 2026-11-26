// Browser entry, sync API: `import pdfMake from "pdfmake-rs/sync"`.
import type { OutputDocumentBrowserSync, PdfMakeBrowserSync } from "./types/index.js";
import { configApi, generateSync } from "./core/api.js";
import { PdfMakeError } from "./core/errors.js";
import { downloadPdf, openWindow, showPdf } from "./core/browser.js";
import { PDFMAKE_BROWSER_FONTS, createEngine, validateArguments } from "./core/engine.js";
import { once, toBase64, toBlob, toDataUrl } from "./core/output.js";
import { isWasmLoaded, loadWasm, loadWasmSync } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfMakeError } from "./core/errors.js";
export { downloadPdf, openPdf } from "./core/browser.js";

function requireWasm(): void {
  if (!isWasmLoaded()) {
    throw new PdfMakeError(
      "WASM_NOT_LOADED",
      "pdfmake-rs/sync: the WebAssembly module is not loaded; call `await pdfMake.initWasm()` or `pdfMake.initWasmSync(bytes)` first",
    );
  }
}

/** Creates an independent pdfmake instance with its own fonts, files and settings. */
export function createPdfMake(): PdfMakeBrowserSync {
  const engine = createEngine(PDFMAKE_BROWSER_FONTS);
  const createPdf: PdfMakeBrowserSync["createPdf"] = (docDefinition, options): OutputDocumentBrowserSync => {
    validateArguments(docDefinition, options);
    const pdf = once(
      (print) => generateSync(engine, docDefinition, options, print, requireWasm),
      options?.openActionAsPrint ?? false,
    );
    const bytes = () => pdf.main().bytes;
    return {
      get pageCount() {
        return pdf.main().pageCount;
      },
      getBuffer: bytes,
      getBase64: () => toBase64(bytes()),
      getDataUrl: () => toDataUrl(toBase64(bytes())),
      getBlob: () => toBlob(bytes()),
      download: (fileName) => downloadPdf(bytes(), fileName),
      open: (win) => showPdf(openWindow(win), bytes()),
      print(win) {
        const target = openWindow(win);
        showPdf(target, pdf.printable().bytes);
      },
    };
  };
  const renderSync: PdfMakeBrowserSync["renderSync"] = (docDefinition, options) =>
    createPdf(docDefinition, options).getBuffer();
  return Object.assign(configApi(engine, loadWasm), { initWasmSync: loadWasmSync, createPdf, renderSync });
}

const pdfMake: PdfMakeBrowserSync = createPdfMake();
export default pdfMake;

/** `renderSync` of the default instance. */
export const renderSync: PdfMakeBrowserSync["renderSync"] = (docDefinition, options) =>
  pdfMake.renderSync(docDefinition, options);
