import type { CustomTableLayout } from "./document.js";
import type { TFontContainer, TFontDictionary, TVirtualFileSystem } from "./fonts.js";

export type * from "./document.js";
export type * from "./fonts.js";

/** @deprecated Use `TFontContainer`. */
export type FontContainer = TFontContainer;

export interface PdfCreateOptions {
  tableLayouts?: Record<string, CustomTableLayout>;
  progressCallback?: (progress: number) => void;
  openActionAsPrint?: boolean;
}

export type UrlAccessPolicy = (url: string) => boolean | Promise<boolean>;

export interface OutputDocumentBrowser {
  getBuffer(): Promise<Uint8Array>;
  getBlob(): Promise<Blob>;
  getBase64(): Promise<string>;
  getDataUrl(): Promise<string>;
  download(defaultFileName?: string): Promise<void>;
  open(win?: Window | null): Promise<void>;
  print(win?: Window | null): Promise<void>;
}

/** Source of the `.wasm` binary accepted by `initWasm` (pdfmake-rs extension). */
export type WasmSource = BufferSource | WebAssembly.Module | URL | string | Response | Promise<Response>;

export interface PdfMakeBrowser {
  /** pdfmake-rs extension: initialize the WebAssembly module, optionally from explicit bytes. */
  initWasm(source?: WasmSource): Promise<void>;
  createPdf(docDefinition: import("./document.js").TDocumentDefinitions, options?: PdfCreateOptions): OutputDocumentBrowser;
  addFontContainer(fontContainer: TFontContainer): void;
  addVirtualFileSystem(vfs: TVirtualFileSystem): void;
  addFonts(fonts: TFontDictionary): void;
  setFonts(fonts: TFontDictionary): void;
  clearFonts(): void;
  addTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void;
  setTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void;
  clearTableLayouts(): void;
  setUrlAccessPolicy(policy: UrlAccessPolicy | null): void;
  registerUrlProtocol(protocol: string, handler?: (url: string) => Promise<Uint8Array>): void;
  unregisterUrlProtocol(protocol: string): void;
  setUrlResourceCaching(enabled: boolean): void;
  setUrlResourceConcurrency(limit: number): void;
  clearUrlResourceCache(): void;
  setProgressCallback(callback: ((progress: number) => void) | null): void;
}
