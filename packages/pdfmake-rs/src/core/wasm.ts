// The wasm-bindgen module is one per JS realm: every entry point and every `createPdfEngine()`
// instance shares it, so loading happens at most once.
import init, { WasmPdfMake, WasmDocument, parseDocument } from "../wasm/pdfmake_wasm.js";
import type { WasmSource } from "../types/index.js";

export { WasmPdfMake, WasmDocument, parseDocument };

let loaded = false;
let loading: Promise<void> | null = null;

export function isWasmLoaded(): boolean {
  return loaded;
}

/**
 * Loads the module once. `source` defaults to `pdfmake_wasm_bg.wasm` next to the glue
 * code (fetched relative to `import.meta.url`); it is ignored once loading has started.
 */
export function loadWasm(source?: WasmSource | Promise<BufferSource>): Promise<void> {
  if (loaded) {
    return Promise.resolve();
  }
  loading ??= init(
    source === undefined ? undefined : { module_or_path: source as Parameters<typeof init>[0] & {} },
  ).then(
    () => {
      loaded = true;
    },
    (error: unknown) => {
      loading = null;
      throw error;
    },
  );
  return loading;
}
