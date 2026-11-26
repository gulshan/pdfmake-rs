// Conversions of generated PDF bytes, and lazy one-time generation shared by output documents.
import type { Rendered } from "./engine.js";

const PDF_MIME = "application/pdf";

export function toBase64(bytes: Uint8Array): string {
  const native = (bytes as Uint8Array & { toBase64?: () => string }).toBase64;
  if (native) {
    return native.call(bytes);
  }
  let binary = "";
  for (let i = 0; i < bytes.length; i += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  }
  return btoa(binary);
}

export function toDataUrl(base64: string): string {
  return `data:${PDF_MIME};base64,${base64}`;
}

export function toBlob(bytes: Uint8Array): Blob {
  return new Blob([bytes as Uint8Array<ArrayBuffer>], { type: PDF_MIME });
}

export function toReadableStream(bytes: Uint8Array): ReadableStream<Uint8Array> {
  return new ReadableStream({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
}

/**
 * Generates the PDF on first use and caches it. `print()` needs a variant with an
 * `/OpenAction`, generated separately unless the document already has one.
 */
export function once<T extends Rendered | Promise<Rendered>>(
  generate: (openActionAsPrint: boolean) => T,
  openActionAsPrint: boolean,
) {
  let main: T | undefined;
  let printable: T | undefined;
  return {
    main: (): T => (main ??= generate(openActionAsPrint)),
    printable: (): T => (openActionAsPrint ? (main ??= generate(true)) : (printable ??= generate(true))),
  };
}
