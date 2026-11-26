import type { CustomTableLayout, TDocumentDefinitions } from "./document.js";
import type { TFontContainer, TFontDictionary, TVirtualFileSystem } from "./fonts.js";

declare global {
  // `Symbol.dispose` (explicit resource management) for targets whose lib lacks it, declared
  // the way @types/node does.
  interface SymbolConstructor {
    readonly dispose: unique symbol;
  }
}

export type ProgressCallback = (progress: number) => void;

/** Options of `createPdf`. */
export interface CreatePdfOptions {
  /** Table layouts for this document only; they take precedence over registered ones. */
  tableLayouts?: Record<string, CustomTableLayout>;
  /** Progress callback for this document only (0..1). */
  progressCallback?: ProgressCallback;
  /** Makes the PDF open the print dialog when opened (used by `print()`). */
  openActionAsPrint?: boolean;
  /**
   * pdfmake-rs extension: cancels the document. Downloads that no other document waits for
   * are aborted and the results reject with the signal's reason. Rendering itself runs in one
   * synchronous step and is not interrupted.
   */
  signal?: AbortSignal;
  /**
   * pdfmake-rs extension: report properties the engine ignores, before rendering. `true`
   * rejects with a `PdfMakeError` (code `UNKNOWN_PROPERTIES`, details in `properties`);
   * `"warn"` logs them and renders. Each is `unsupported` (a pdfmake feature not rendered yet)
   * or `unknown` (not a pdfmake property, often a typo).
   */
  strict?: boolean | "warn";
}

/** @deprecated Use `CreatePdfOptions`. */
export type PdfCreateOptions = CreatePdfOptions;

/** Decides whether a URL may be downloaded. pdfmake-rs also accepts async policies. */
export type UrlAccessPolicy = (url: string) => boolean | Promise<boolean>;

/**
 * Throws (or rejects, for an async policy) when the URL access policy denies `url`. Protocol
 * handlers call it before following each redirect.
 */
export type ValidateUrlAccessPolicy = (url: string) => void | Promise<void>;

/** What a protocol handler downloaded: the bytes and the final URL after any redirects. */
export interface UrlProtocolResult {
  buffer: ArrayBuffer | Uint8Array;
  url: string;
}

/**
 * Downloads one URL; registered per protocol with `registerUrlProtocol`. Same signature as
 * pdfmake's (after 0.3.15), plus `signal`. The access policy is checked on `url` before the
 * call and on the returned `url` after it; a handler that follows redirects itself must call
 * `validateUrlAccessPolicy` on each one. Returning bare bytes means no redirect.
 */
export type UrlProtocolHandler = (
  url: string,
  headers: Record<string, string>,
  validateUrlAccessPolicy: ValidateUrlAccessPolicy,
  signal?: AbortSignal,
) => Promise<UrlProtocolResult | ArrayBuffer | Uint8Array>;

/** Source of the `.wasm` binary: bytes, a compiled module, a URL or a `fetch` response. */
export type WasmSource = BufferSource | WebAssembly.Module | URL | string | Response | Promise<Response>;

/** Source accepted by synchronous initialization: bytes or a compiled module. */
export type WasmSyncSource = BufferSource | WebAssembly.Module;

/** Configuration shared by every pdfmake-rs entry point (pdfmake's global settings). */
export interface PdfMakeConfig {
  /** Registered font families. Assigning replaces them, like `setFonts`. */
  fonts: TFontDictionary;
  /**
   * pdfmake 0.2 style: assigning adds the files, like `addVirtualFileSystem`; reading
   * returns the last assigned object.
   * @deprecated Use `addVirtualFileSystem`.
   */
  vfs: TVirtualFileSystem;

  addFontContainer(fontContainer: TFontContainer): void;
  addVirtualFileSystem(vfs: TVirtualFileSystem): void;
  addFonts(fonts: TFontDictionary): void;
  setFonts(fonts: TFontDictionary): void;
  clearFonts(): void;

  addTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void;
  setTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void;
  clearTableLayouts(): void;

  setProgressCallback(callback: ProgressCallback | null | undefined): void;

  /** Allows or denies URL downloads; without a policy every URL is allowed. */
  setUrlAccessPolicy(policy: UrlAccessPolicy | null | undefined): void;
  /** Keeps downloaded URLs for later documents (default `false`, like pdfmake). */
  setUrlResourceCaching(enabled: boolean): void;
  /** Forgets downloaded URLs kept by `setUrlResourceCaching(true)`. */
  clearUrlResourceCache(): void;
  /** Downloads URLs of `protocol` with `handler` (default: `fetch`); pdfmake after 0.3.15. */
  registerUrlProtocol(protocol: string, handler?: UrlProtocolHandler): void;
  /** pdfmake after 0.3.15. */
  unregisterUrlProtocol(protocol: string): void;
  /** Maximum parallel downloads per document (default 5); pdfmake after 0.3.15. */
  setUrlResourceConcurrency(limit: number): void;

  /**
   * pdfmake-rs extension: loads the WebAssembly module now instead of on first use.
   * `source` replaces the default lookup (next to this module); it is ignored once
   * loading has started.
   */
  initWasm(source?: WasmSource): Promise<void>;

  /**
   * pdfmake-rs extension: frees this instance's WebAssembly memory (fonts and VFS files) and
   * cancels its downloads. Creating PDFs afterwards throws. Also `using pdfMake = createPdfMake()`.
   */
  dispose(): void;
  [Symbol.dispose](): void;
}

/** Generated document (async API). The PDF is generated once, on first use. */
export interface OutputDocument {
  getBuffer(): Promise<Uint8Array>;
  getBase64(): Promise<string>;
  getDataUrl(): Promise<string>;
  getBlob(): Promise<Blob>;
  /** A web `ReadableStream` (pdfmake returns a pdfkit stream). */
  getStream(): Promise<ReadableStream<Uint8Array>>;
  /** pdfmake-rs extension. */
  getPageCount(): Promise<number>;
}

export interface OutputDocumentBrowser extends OutputDocument {
  download(defaultFileName?: string): Promise<void>;
  /** Opens the PDF in `win` or a new window, which is opened before the PDF is generated. */
  open(win?: Window | null): Promise<void>;
  /** Like `open`, with a PDF that shows the print dialog. */
  print(win?: Window | null): Promise<void>;
}

/** pdfmake-compatible API for browsers (`import pdfMake from "pdfmake-rs"`). */
export interface PdfMakeBrowser extends PdfMakeConfig {
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): OutputDocumentBrowser;
  /** pdfmake-rs extension: `createPdf(docDefinition, options).getBuffer()`. */
  render(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Promise<Uint8Array>;
}

/** Generated document (sync API). The PDF is generated once, on first use. */
export interface OutputDocumentSync {
  readonly pageCount: number;
  getBuffer(): Uint8Array;
  getBase64(): string;
  getDataUrl(): string;
  getBlob(): Blob;
}

export interface OutputDocumentBrowserSync extends OutputDocumentSync {
  download(defaultFileName?: string): void;
  open(win?: Window | null): void;
  print(win?: Window | null): void;
}

/**
 * Synchronous API for browsers (`import pdfMake from "pdfmake-rs/sync"`). Load the module
 * first with `await initWasm()` or `initWasmSync(bytes)`. URLs are not downloaded:
 * referenced files must be in the VFS or be `data:` URLs.
 */
export interface PdfMakeBrowserSync extends PdfMakeConfig {
  /** Loads the WebAssembly module from bytes or a compiled module, synchronously. */
  initWasmSync(source: WasmSyncSource): void;
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): OutputDocumentBrowserSync;
  /** pdfmake-rs extension: `createPdf(docDefinition, options).getBuffer()`. */
  renderSync(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Uint8Array;
}
