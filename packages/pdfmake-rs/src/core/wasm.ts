// The wasm-bindgen module is one per JS realm: every entry point and every `createPdfMake()`
// instance shares it, so loading happens at most once.
import init, { initSync, WasmPdfMake } from "../wasm/pdfmake_wasm.js";
import type { WasmSource } from "../types/index.js";
import { PdfMakeError } from "./errors.js";

export { WasmPdfMake };

/** Bytes or a compiled module: what synchronous loading accepts. */
type WasmSyncSource = BufferSource | WebAssembly.Module;

let loaded = false;
let loading: Promise<void> | null = null;

export function isWasmLoaded(): boolean {
  return loaded;
}

/**
 * Loads the module once. `source` defaults to `pdfmake_wasm_bg.wasm` next to the glue
 * code (fetched relative to `import.meta.url`); it is ignored once loading has started.
 */
export function loadWasm(source?: WasmSource | Promise<WasmSyncSource>): Promise<void> {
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

/** Loads the module synchronously from bytes or a compiled module. */
export function loadWasmSync(source: WasmSyncSource): void {
  if (loaded) {
    return;
  }
  if (loading) {
    throw new PdfMakeError(
      "WASM_NOT_LOADED",
      "The WebAssembly module is still loading asynchronously; await initWasm() first",
    );
  }
  initSync({ module: source });
  loaded = true;
}
