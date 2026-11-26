// Node.js entry, async API: `import pdfMake from "pdfmake-rs"` (the "node" export condition).
import { readFile, writeFile } from "node:fs/promises";
import { Readable } from "node:stream";
import type { WasmSource } from "./types/index.js";
import type { OutputDocumentNode, PdfMakeNode } from "./types/node.js";
import { configApi, generate } from "./core/api.js";
import { createEngine, validateArguments } from "./core/engine.js";
import { loadLocalFiles, setLocalAccessPolicy, warnOnce } from "./core/local.js";
import { once, toBlob, toDataUrl } from "./core/output.js";
import { loadWasm } from "./core/wasm.js";

export type * from "./types/index.js";
export { PdfMakeError } from "./core/errors.js";
export type * from "./types/node.js";

/** The `.wasm` file shipped next to this module. */
export const wasmUrl = new URL("./wasm/pdfmake_wasm_bg.wasm", import.meta.url);

const asBuffer = (bytes: Uint8Array) => Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);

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
      getBase64: async () => (await buffer()).toString("base64"),
      getDataUrl: async () => toDataUrl((await buffer()).toString("base64")),
      getBlob: async () => toBlob(await buffer()),
      getStream: async () => Readable.from([await buffer()]),
      write: async (filename) => writeFile(filename, await buffer()),
      getPageCount: async () => (await pdf.main()).pageCount,
    };
  };
  const render: PdfMakeNode["render"] = (docDefinition, options) => createPdf(docDefinition, options).getBuffer();
  return Object.assign(configApi(engine, initWasm), {
    render,
    setLocalAccessPolicy: (policy: Parameters<PdfMakeNode["setLocalAccessPolicy"]>[0]) =>
      setLocalAccessPolicy(engine, policy),
    createPdf,
  });
}

const pdfMake: PdfMakeNode = createPdfMake();
export default pdfMake;

/** `render` of the default instance. */
export const render: PdfMakeNode["render"] = (docDefinition, options) => pdfMake.render(docDefinition, options);
