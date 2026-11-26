// Node.js entry, sync API: `import pdfMake from "pdfmake-rs/sync"` (the "node" export condition).
import { readFileSync, writeFileSync } from "node:fs";
import type { WasmSource, WasmSyncSource } from "./types/index.js";
import type { OutputDocumentNodeSync, PdfMakeNodeSync } from "./types/node.js";
import { configApi, generateSync } from "./core/api.js";
import { createEngine, validateArguments } from "./core/engine.js";
import { loadLocalFiles, setLocalAccessPolicy, warnOnce } from "./core/local.js";
import { once, toBlob, toDataUrl } from "./core/output.js";
import { loadWasm, loadWasmSync } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfMakeError } from "./core/errors.js";
export type * from "./types/node.js";

/** The `.wasm` file shipped next to this module. */
export const wasmUrl = new URL("./wasm/pdfmake_wasm_bg.wasm", import.meta.url);

const asBuffer = (bytes: Uint8Array) => Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);

/** Loads the module from `source`, or from the shipped `.wasm` file (about 0.1 s). */
function initWasmSync(source?: WasmSyncSource): void {
  loadWasmSync(source ?? readFileSync(wasmUrl));
}

const initWasm = (source?: WasmSource) => loadWasm(source ?? readFileSync(wasmUrl));

/** Creates an independent pdfmake instance with its own fonts, files and settings. */
export function createPdfMake(): PdfMakeNodeSync {
  const engine = createEngine();
  engine.warn = warnOnce();
  const createPdf: PdfMakeNodeSync["createPdf"] = (docDefinition, options): OutputDocumentNodeSync => {
    validateArguments(docDefinition, options);
    const pdf = once(
      (print) => generateSync(engine, docDefinition, options, print, () => initWasmSync(), loadLocalFiles),
      options?.openActionAsPrint ?? false,
    );
    const buffer = () => asBuffer(pdf.main().bytes);
    return {
      get pageCount() {
        return pdf.main().pageCount;
      },
      getBuffer: buffer,
      getBase64: () => buffer().toString("base64"),
      getDataUrl: () => toDataUrl(buffer().toString("base64")),
      getBlob: () => toBlob(buffer()),
      write: (filename) => writeFileSync(filename, buffer()),
    };
  };
  const renderSync: PdfMakeNodeSync["renderSync"] = (docDefinition, options) =>
    createPdf(docDefinition, options).getBuffer();
  return Object.assign(configApi(engine, initWasm), {
    initWasmSync,
    renderSync,
    setLocalAccessPolicy: (policy: Parameters<PdfMakeNodeSync["setLocalAccessPolicy"]>[0]) =>
      setLocalAccessPolicy(engine, policy),
    createPdf,
  });
}

const pdfMake: PdfMakeNodeSync = createPdfMake();
export default pdfMake;

/** `renderSync` of the default instance. */
export const renderSync: PdfMakeNodeSync["renderSync"] = (docDefinition, options) =>
  pdfMake.renderSync(docDefinition, options);
