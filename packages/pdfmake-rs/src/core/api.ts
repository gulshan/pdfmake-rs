// The pdfmake-compatible API object, built from engine functions. Each entry point adds
// `createPdf` (and its own extras) to what `configApi` returns.
import { PdfError } from "./errors.js";
import type {
  CreatePdfOptions,
  PdfEngineConfig,
  TDocumentDefinitions,
  TFontDictionary,
  TVirtualFileSystem,
} from "../types/index.js";
import * as engines from "./engine.js";
import type { EngineState, Rendered } from "./engine.js";
import { registerProtocol, setConcurrency, unregisterProtocol } from "./urlResolver.js";
import type { ResourceRefs } from "./resources.js";

/** Reads files a document refers to from disk (Node.js only). */
export type LocalFileLoader = (engine: EngineState, resources: ResourceRefs, held: string[]) => void;

export function configApi(engine: EngineState): PdfEngineConfig {
  const dispose = () => engines.dispose(engine);
  const api = {
    get fonts(): TFontDictionary {
      return engine.fonts;
    },
    set fonts(fonts: TFontDictionary) {
      engines.setFonts(engine, fonts ?? {});
    },
    get vfs(): TVirtualFileSystem {
      return engine.vfs;
    },
    set vfs(vfs: TVirtualFileSystem) {
      engine.vfs = vfs ?? {};
      engines.addVirtualFileSystem(engine, engine.vfs);
    },
    addFontContainer(container) {
      if (container.vfs) {
        engines.addVirtualFileSystem(engine, container.vfs);
      }
      if (container.fonts) {
        engines.addFonts(engine, container.fonts);
      }
    },
    addVirtualFileSystem: (vfs) => engines.addVirtualFileSystem(engine, vfs),
    addFonts: (fonts) => engines.addFonts(engine, fonts),
    setFonts: (fonts) => engines.setFonts(engine, fonts),
    clearFonts: () => engines.setFonts(engine, {}),
    addTableLayouts(layouts) {
      engine.tableLayouts = { ...engine.tableLayouts, ...layouts };
    },
    setTableLayouts(layouts) {
      engine.tableLayouts = { ...layouts };
    },
    clearTableLayouts() {
      engine.tableLayouts = {};
    },
    setProgressCallback(callback) {
      engine.progressCallback = callback ?? null;
    },
    setUrlAccessPolicy(policy) {
      if (policy != null && typeof policy !== "function") {
        throw new PdfError(
          "INVALID_ARGUMENT",
          "Parameter 'callback' has an invalid type. Function or undefined expected.",
        );
      }
      engine.resolver.policy = policy ?? null;
    },
    setUrlResourceCaching(enabled) {
      if (typeof enabled !== "boolean") {
        throw new PdfError("INVALID_ARGUMENT", "Parameter 'enabled' has an invalid type. Boolean expected.");
      }
      engine.urlCaching = enabled;
      if (!enabled) {
        engines.clearUrlCache(engine);
      }
    },
    clearUrlResourceCache: () => engines.clearUrlCache(engine),
    registerUrlProtocol: (protocol, handler) => registerProtocol(engine.resolver, protocol, handler),
    unregisterUrlProtocol: (protocol) => unregisterProtocol(engine.resolver, protocol),
    setUrlResourceConcurrency: (limit) => setConcurrency(engine.resolver, limit),
    dispose,
  } satisfies Omit<PdfEngineConfig, typeof Symbol.dispose>;
  // Runtimes without explicit resource management have no `Symbol.dispose`; `dispose()` works.
  if (typeof Symbol.dispose === "symbol") {
    Object.defineProperty(api, Symbol.dispose, { value: dispose });
  }
  return api as PdfEngineConfig;
}

/** Async generation: load the module, download URLs, read local files, render. */
export async function generate(
  engine: EngineState,
  docDefinition: TDocumentDefinitions,
  options: CreatePdfOptions | undefined,
  openActionAsPrint: boolean,
  loadWasm: () => Promise<void>,
  loadLocalFiles?: LocalFileLoader,
): Promise<Rendered> {
  const signal = options?.signal;
  signal?.throwIfAborted();
  await loadWasm();
  const job = engines.prepare(engine, docDefinition, options);
  const held: string[] = [];
  const doc = engines.parse(job);
  try {
    loadLocalFiles?.(engine, job.resources, held);
    await engines.downloadUrls(engine, job.resources, held, signal);
    signal?.throwIfAborted();
    return engines.render(engine, job, doc, openActionAsPrint);
  } finally {
    doc.free();
    engines.releaseLoaded(engine, held);
  }
}
