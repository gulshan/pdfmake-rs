import { PdfMakeError } from "./errors.js";
import type { TVirtualFile } from "../types/index.js";

function decodeBase64(text: string): Uint8Array {
  const binary = atob(text.replace(/\s+/g, ""));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

function decodeLatin1(text: string): Uint8Array {
  const bytes = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) {
    bytes[i] = text.charCodeAt(i) & 0xff;
  }
  return bytes;
}

function decodeHex(text: string): Uint8Array {
  const bytes = new Uint8Array(text.length >> 1);
  for (let i = 0; i < bytes.length; i++) {
    bytes[i] = parseInt(text.substr(i * 2, 2), 16);
  }
  return bytes;
}

/** Decodes text in one of the encodings pdfmake's VFS accepts. */
export function decodeText(text: string, encoding = "base64"): Uint8Array {
  switch (encoding.toLowerCase()) {
    case "base64":
      return decodeBase64(text);
    case "utf8":
    case "utf-8":
      return new TextEncoder().encode(text);
    case "latin1":
    case "binary":
      return decodeLatin1(text);
    case "hex":
      return decodeHex(text);
    default:
      throw new PdfMakeError("INVALID_ARGUMENT", `Unsupported VFS encoding '${encoding}'`);
  }
}

/** Bytes of a VFS entry: base64 text, bytes, or `{ data, encoding }` (pdfmake's object form). */
export function decodeVirtualFile(file: TVirtualFile): Uint8Array {
  if (typeof file === "string") {
    return decodeBase64(file);
  }
  if (file instanceof Uint8Array) {
    return file;
  }
  return typeof file.data === "string" ? decodeText(file.data, file.encoding) : file.data;
}
