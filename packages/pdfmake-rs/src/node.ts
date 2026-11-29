// Node.js entry: `import pdfMake from "pdfmake-rs"` (the "node" export condition).
import { readFileSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { Readable } from "node:stream";
import type { WasmSource } from "./types/index.js";
import type { OutputDocumentNode, PdfMakeNode } from "./types/node.js";
import { configApi, generate, generateSync } from "./core/api.js";
import { createEngine, validateArguments } from "./core/engine.js";
import { loadLocalFiles, setLocalAccessPolicy, warnOnce } from "./core/local.js";
import { once, syncDocument, toBlob, toDataUrl } from "./core/output.js";
import { loadWasm, loadWasmSync } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfMakeError } from "./core/errors.js";
export type * from "./types/node.js";
export { defineContent, defineDocument, defineStyles, defineTableLayout } from "./core/define.js";

/** The `.wasm` file shipped next to this module. */
export const wasmUrl = new URL("./wasm/pdfmake_wasm_bg.wasm", import.meta.url);

const asBuffer = (bytes: Uint8Array) => Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
const base64 = (buffer: Buffer) => buffer.toString("base64");

/** The sync API loads the shipped `.wasm` file on first use (about 0.1 s), unless loaded. */
const loadShippedWasmSync = () => loadWasmSync(readFileSync(wasmUrl));

/** Creates an independent pdfmake instance with its own fonts, files and settings. */
export function createPdfMake(): PdfMakeNode {
  const engine = createEngine();
  engine.warn = warnOnce();
  let source: WasmSource | undefined;
  const load = () => loadWasm(source ?? readFile(wasmUrl));
  const initWasm = (wasmSource?: WasmSource) => {
    source ??= wasmSource;
    return load();
  };
  const createPdf: PdfMakeNode["createPdf"] = (docDefinition, options): OutputDocumentNode => {
    validateArguments(docDefinition, options);
    const pdf = once(
      (print) => generate(engine, docDefinition, options, print, load, loadLocalFiles),
      options?.openActionAsPrint ?? false,
    );
    const buffer = async () => asBuffer((await pdf.main()).bytes);
    return {
      getBuffer: buffer,
      getBase64: async () => base64(await buffer()),
      getDataUrl: async () => toDataUrl(base64(await buffer())),
      getBlob: async () => toBlob(await buffer()),
      getStream: async () => Readable.from([await buffer()]),
      write: async (filename) => writeFile(filename, await buffer()),
      getPageCount: async () => (await pdf.main()).pageCount,
    };
  };
  const createPdfSync: PdfMakeNode["createPdfSync"] = (docDefinition, options) => {
    validateArguments(docDefinition, options);
    return syncDocument(
      () =>
        generateSync(
          engine,
          docDefinition,
          options,
          options?.openActionAsPrint ?? false,
          loadShippedWasmSync,
          loadLocalFiles,
        ),
      asBuffer,
      base64,
    );
  };
  const render: PdfMakeNode["render"] = (docDefinition, options) => createPdf(docDefinition, options).getBuffer();
  const renderSync: PdfMakeNode["renderSync"] = (docDefinition, options) =>
    createPdfSync(docDefinition, options).getBuffer();
  return Object.assign(configApi(engine, initWasm), {
    createPdf,
    createPdfSync,
    render,
    renderSync,
    setLocalAccessPolicy: (policy: Parameters<PdfMakeNode["setLocalAccessPolicy"]>[0]) =>
      setLocalAccessPolicy(engine, policy),
  });
}

const pdfMake: PdfMakeNode = createPdfMake();
export default pdfMake;

/** `createPdf` of the default instance. */
export const createPdf: PdfMakeNode["createPdf"] = (docDefinition, options) =>
  pdfMake.createPdf(docDefinition, options);

/** `createPdfSync` of the default instance. */
export const createPdfSync: PdfMakeNode["createPdfSync"] = (docDefinition, options) =>
  pdfMake.createPdfSync(docDefinition, options);

/** `render` of the default instance. */
export const render: PdfMakeNode["render"] = (docDefinition, options) => pdfMake.render(docDefinition, options);

/** `renderSync` of the default instance. */
export const renderSync: PdfMakeNode["renderSync"] = (docDefinition, options) =>
  pdfMake.renderSync(docDefinition, options);
