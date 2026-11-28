import type { Readable } from "node:stream";
import type { TDocumentDefinitions } from "./document.js";
import type { CreatePdfOptions, OutputDocumentSync, PdfMakeConfig } from "./api.js";

/** Decides whether a local file may be read; without a policy every file is allowed. */
export type LocalAccessPolicy = (path: string) => boolean;

/** Generated document (Node.js, async API). */
export interface OutputDocumentNode {
  getBuffer(): Promise<Buffer>;
  getBase64(): Promise<string>;
  getDataUrl(): Promise<string>;
  getBlob(): Promise<Blob>;
  getStream(): Promise<Readable>;
  /** Writes the PDF to a file. */
  write(filename: string): Promise<void>;
  /** pdfmake-rs extension. */
  getPageCount(): Promise<number>;
}

/** pdfmake-compatible API for Node.js (`import pdfMake from "pdfmake-rs"`). */
export interface PdfMakeNode extends PdfMakeConfig {
  /** Allows or denies reading font and image paths from disk. */
  setLocalAccessPolicy(policy: LocalAccessPolicy | null | undefined): void;
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): OutputDocumentNode;
  /** pdfmake-rs extension: `createPdf(docDefinition, options).getBuffer()`. */
  render(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Promise<Buffer>;
  /**
   * pdfmake-rs extension: `createPdf` without promises. The WebAssembly module loads on
   * first use. URLs are not downloaded: referenced files must be in the VFS (also under their
   * URL), on disk, or be `data:` URLs. `signal` is only checked before rendering.
   */
  createPdfSync(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): OutputDocumentNodeSync;
  /** pdfmake-rs extension: `createPdfSync(docDefinition, options).getBuffer()`. */
  renderSync(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Buffer;
}

/** Generated document (Node.js, `createPdfSync`). */
export interface OutputDocumentNodeSync extends OutputDocumentSync {
  getBuffer(): Buffer;
}
