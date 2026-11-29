import type { Readable } from "node:stream";
import type { TDocumentDefinitions } from "./document.js";
import type { CreatePdfOptions, PdfEngineConfig } from "./api.js";

/** Decides whether a local file may be read; without a policy every file is allowed. */
export type LocalAccessPolicy = (path: string) => boolean;

/** A generated PDF (Node.js), from `await createPdf(...)`. */
export interface PdfDocumentNode {
  readonly pageCount: number;
  getBuffer(): Buffer;
  getBase64(): string;
  getDataUrl(): string;
  getBlob(): Blob;
  getStream(): Readable;
  /** Writes the PDF to a file. */
  write(filename: string): Promise<void>;
}

/** A PDF engine for Node.js (`import engine from "pdfmake-rs"`, or `createPdfEngine()`). */
export interface PdfEngineNode extends PdfEngineConfig {
  /** Allows or denies reading font and image paths from disk. */
  setLocalAccessPolicy(policy: LocalAccessPolicy | null | undefined): void;
  /**
   * Loads the WebAssembly module, reads local files, downloads URLs and renders the document,
   * then resolves with the PDF; every error rejects here.
   */
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Promise<PdfDocumentNode>;
  /** `(await createPdf(docDefinition, options)).getBuffer()`. */
  render(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Promise<Buffer>;
}
