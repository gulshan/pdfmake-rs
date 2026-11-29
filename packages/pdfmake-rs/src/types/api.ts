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
  /** Makes the PDF open the print dialog when it is opened. */
  openActionAsPrint?: boolean;
  /**
   * Cancels the document: `createPdf` rejects with the signal's reason, and downloads that no
   * other document waits for are aborted. Rendering itself runs in one synchronous step and is
   * not interrupted.
   */
  signal?: AbortSignal;
  /**
   * pdfmake-rs extension: report properties the engine ignores, before rendering. `true`
   * rejects with a `PdfError` (code `UNKNOWN_PROPERTIES`, details in `properties`);
   * `"warn"` logs them and renders. Each is `unsupported` (a pdfmake feature not rendered yet)
   * or `unknown` (not a pdfmake property, often a typo).
   */
  strict?: boolean | "warn";
}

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

/** An engine's fonts, files and settings (pdfmake's global settings). */
export interface PdfEngineConfig {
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
   * Frees this engine's WebAssembly memory (fonts and VFS files) and cancels its downloads.
   * Creating PDFs afterwards fails. Also `using engine = createPdfEngine()`.
   */
  dispose(): void;
  [Symbol.dispose](): void;
}

/**
 * A generated PDF (browsers), from `await createPdf(...)`: everything it needed was loaded and
 * the PDF is rendered, so its methods are synchronous.
 */
export interface PdfDocument {
  readonly pageCount: number;
  getBuffer(): Uint8Array;
  getBase64(): string;
  getDataUrl(): string;
  getBlob(): Blob;
  getStream(): ReadableStream<Uint8Array>;
  /** Saves the PDF with the browser's download mechanism. */
  download(fileName?: string): void;
  /**
   * Shows the PDF in `win` or a new window. To print, create the PDF with
   * `{ openActionAsPrint: true }`.
   */
  open(win?: Window | null): void;
}

/** A PDF engine for browsers (`import engine from "pdfmake-rs"`, or `createPdfEngine()`). */
export interface PdfEngine extends PdfEngineConfig {
  /**
   * Loads the WebAssembly module, downloads URLs and renders the document, then resolves with
   * the PDF; every error rejects here.
   */
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Promise<PdfDocument>;
  /** `(await createPdf(docDefinition, options)).getBuffer()`. */
  render(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Promise<Uint8Array>;
}
