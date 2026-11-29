// Types of the pdfmake-compatible API in Node.js (`import pdfMake from "pdfmake-rs/compat"`).
import type { Readable } from "node:stream";
import type { TDocumentDefinitions } from "./document.js";
import type { CreatePdfOptions } from "./api.js";
import type { CompatConfig } from "./compat.js";
import type { LocalAccessPolicy } from "./node.js";

/** pdfmake's document in Node.js: generated on first use, every method returns a promise. */
export interface CompatDocumentNode {
  getBuffer(): Promise<Buffer>;
  getBase64(): Promise<string>;
  getDataUrl(): Promise<string>;
  getBlob(): Promise<Blob>;
  getStream(): Promise<Readable>;
  /** Writes the PDF to a file. */
  write(filename: string): Promise<void>;
}

/** pdfmake's API for Node.js. */
export interface CompatApiNode extends CompatConfig {
  /** Allows or denies reading font and image paths from disk. */
  setLocalAccessPolicy(policy: LocalAccessPolicy | null | undefined): void;
  createPdf(docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): CompatDocumentNode;
}
