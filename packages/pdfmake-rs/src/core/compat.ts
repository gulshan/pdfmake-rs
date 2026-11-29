// The pdfmake-compatible API (`pdfmake-rs/compat`), built on an engine: its settings are the
// engine's, and its documents await the engine's `createPdf` on first use.
import type { CompatConfig } from "../types/compat.js";
import type { CreatePdfOptions, PdfEngineConfig, TDocumentDefinitions } from "../types/index.js";
import { validateArguments } from "./engine.js";
import { once } from "./output.js";

/** pdfmake's settings, forwarded to `engine`. */
export function compatConfig(engine: PdfEngineConfig): CompatConfig {
  return {
    get fonts() {
      return engine.fonts;
    },
    set fonts(fonts) {
      engine.fonts = fonts;
    },
    get vfs() {
      return engine.vfs;
    },
    set vfs(vfs) {
      engine.vfs = vfs;
    },
    addFontContainer: (container) => engine.addFontContainer(container),
    addVirtualFileSystem: (vfs) => engine.addVirtualFileSystem(vfs),
    addFonts: (fonts) => engine.addFonts(fonts),
    setFonts: (fonts) => engine.setFonts(fonts),
    clearFonts: () => engine.clearFonts(),
    addTableLayouts: (layouts) => engine.addTableLayouts(layouts),
    setTableLayouts: (layouts) => engine.setTableLayouts(layouts),
    clearTableLayouts: () => engine.clearTableLayouts(),
    setProgressCallback: (callback) => engine.setProgressCallback(callback),
    setUrlAccessPolicy: (policy) => engine.setUrlAccessPolicy(policy),
    setUrlResourceCaching: (enabled) => engine.setUrlResourceCaching(enabled),
    clearUrlResourceCache: () => engine.clearUrlResourceCache(),
    registerUrlProtocol: (protocol, handler) => engine.registerUrlProtocol(protocol, handler),
    unregisterUrlProtocol: (protocol) => engine.unregisterUrlProtocol(protocol),
    setUrlResourceConcurrency: (limit) => engine.setUrlResourceConcurrency(limit),
  };
}

/**
 * pdfmake's lazy document: `main()` creates the PDF on first use, `printable()` the variant
 * that opens the print dialog (the same one when the options already ask for it).
 */
export function lazyPdf<D>(
  createPdf: (docDefinition: TDocumentDefinitions, options?: CreatePdfOptions) => Promise<D>,
  docDefinition: TDocumentDefinitions,
  options: CreatePdfOptions | undefined,
) {
  validateArguments(docDefinition, options);
  return once(
    (openActionAsPrint) => createPdf(docDefinition, { ...options, openActionAsPrint }),
    options?.openActionAsPrint ?? false,
  );
}
