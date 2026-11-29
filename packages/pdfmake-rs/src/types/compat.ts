// Types of the pdfmake-compatible API (`import pdfMake from "pdfmake-rs/compat"`).
import type { TDocumentDefinitions } from "./document.js";
import type { CreatePdfOptions, PdfEngineConfig } from "./api.js";

/** pdfmake's settings: an engine's configuration without `dispose`. */
export type CompatConfig = Omit<PdfEngineConfig, "dispose" | typeof Symbol.dispose>;

/** pdfmake's document: generated on first use, every method returns a promise. */
export interface CompatDocument {
  getBuffer(): Promise<Uint8Array>;
  getBase64(): Promise<string>;
  getDataUrl(): Promise<string>;
  getBlob(): Promise<Blob>;
  /** A web `ReadableStream` (pdfmake returns a pdfkit stream). */
  getStream(): Promise<ReadableStream<Uint8Array>>;
  download(defaultFileName?: string): Promise<void>;
  /** Opens the PDF in `win` or a new window, which is opened before the PDF is generated. */
  open(win?: Window | null): Promise<void>;
  /** Like `open`, with a PDF that shows the print dialog. */
  print(win?: Window | null): Promise<void>;
}

/** pdfmake's API for browsers. */
export interface CompatApi extends CompatConfig {
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): CompatDocument;
}
