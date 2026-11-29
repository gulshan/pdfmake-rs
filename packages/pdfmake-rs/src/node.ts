// Node.js entry: `import engine from "pdfmake-rs"` (the "node" export condition).
import { readFile, writeFile } from "node:fs/promises";
import { Readable } from "node:stream";
import type { WasmSource } from "./types/index.js";
import type { PdfDocumentNode, PdfEngineNode } from "./types/node.js";
import { configApi, generate } from "./core/api.js";
import { createEngine, validateArguments } from "./core/engine.js";
import type { Rendered } from "./core/engine.js";
import { loadLocalFiles, setLocalAccessPolicy, warnOnce } from "./core/local.js";
import { toBlob, toDataUrl } from "./core/output.js";
import { isWasmLoaded, loadWasm } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfError } from "./core/errors.js";
export type * from "./types/node.js";
export { defineContent, defineDocument, defineStyles, defineTableLayout } from "./core/define.js";

/** The `.wasm` file shipped next to this module. */
export const wasmUrl = new URL("./wasm/pdfmake_wasm_bg.wasm", import.meta.url);

/**
 * Loads the WebAssembly module now instead of on the first `createPdf`, from `source` instead
 * of the shipped file. Shared by every engine; `source` is ignored once loading has started.
 */
export const initWasm = (source?: WasmSource): Promise<void> => loadWasm(source ?? readFile(wasmUrl));

/** Loads the shipped module unless it is loaded (without reading the file again). */
const loadShippedWasm = () => (isWasmLoaded() ? Promise.resolve() : initWasm());

function pdfDocument({ bytes, pageCount }: Rendered): PdfDocumentNode {
  const buffer = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const base64 = () => buffer.toString("base64");
  return {
    pageCount,
    getBuffer: () => buffer,
    getBase64: base64,
    getDataUrl: () => toDataUrl(base64()),
    getBlob: () => toBlob(buffer),
    getStream: () => Readable.from([buffer]),
    write: (filename) => writeFile(filename, buffer),
  };
}

/** Creates an independent engine with its own fonts, files and settings. */
export function createPdfEngine(): PdfEngineNode {
  const engine = createEngine();
  engine.warn = warnOnce();
  const createPdf: PdfEngineNode["createPdf"] = async (docDefinition, options) => {
    validateArguments(docDefinition, options);
    const print = options?.openActionAsPrint ?? false;
    return pdfDocument(await generate(engine, docDefinition, options, print, loadShippedWasm, loadLocalFiles));
  };
  const render: PdfEngineNode["render"] = async (docDefinition, options) =>
    (await createPdf(docDefinition, options)).getBuffer();
  return Object.assign(configApi(engine), {
    createPdf,
    render,
    setLocalAccessPolicy: (policy: Parameters<PdfEngineNode["setLocalAccessPolicy"]>[0]) =>
      setLocalAccessPolicy(engine, policy),
  });
}

const defaultEngine: PdfEngineNode = createPdfEngine();
export default defaultEngine;

/** `createPdf` of the default engine. */
export const createPdf: PdfEngineNode["createPdf"] = (docDefinition, options) =>
  defaultEngine.createPdf(docDefinition, options);

/** `render` of the default engine. */
export const render: PdfEngineNode["render"] = (docDefinition, options) => defaultEngine.render(docDefinition, options);
