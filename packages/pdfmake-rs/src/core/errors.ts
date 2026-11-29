/** Machine-readable reason of a `PdfError`. */
export type PdfErrorCode =
  // Reported by the engine
  | "FONT_NOT_FOUND"
  | "FILE_NOT_FOUND"
  | "INVALID_FONT"
  | "INVALID_IMAGE"
  | "INVALID_DOCUMENT"
  | "UNBREAKABLE_OVERFLOW"
  | "RENDER_ERROR"
  | "ENCRYPTION_ERROR"
  // Reported by the JavaScript layer
  | "INVALID_ARGUMENT"
  | "CALLBACK_ERROR"
  | "URL_ACCESS_DENIED"
  | "LOCAL_ACCESS_DENIED"
  | "DOWNLOAD_FAILED"
  | "DISPOSED"
  | "UNKNOWN_PROPERTIES";

/** A property reported by the `strict` option. */
export interface UnknownProperty {
  /** JavaScript-style path, e.g. `content[2].stack[0].qr`. */
  path: string;
  /** The property name (last part of `path`). */
  property: string;
  /**
   * `unsupported`: a pdfmake property the engine does not render yet (none at the moment);
   * `unknown`: not a pdfmake property.
   */
  kind: "unsupported" | "unknown";
}

/**
 * Error thrown or rejected by pdfmake-rs. Messages match the previous plain errors; `code`
 * says what failed, `cause` holds the underlying error (e.g. what a document callback threw).
 */
export class PdfError extends Error {
  readonly code: PdfErrorCode;
  /** For `UNKNOWN_PROPERTIES`: every reported property. */
  readonly properties?: readonly UnknownProperty[];

  constructor(
    code: PdfErrorCode,
    message: string,
    options?: { cause?: unknown; properties?: readonly UnknownProperty[] },
  ) {
    super(message, options?.cause === undefined ? undefined : { cause: options.cause });
    this.name = "PdfError";
    this.code = code;
    if (options?.properties) {
      this.properties = options.properties;
    }
  }
}

/** Wraps an error from the WebAssembly module (a JS `Error` with a `code`) or anything else. */
export function fromWasmError(error: unknown): PdfError {
  if (error instanceof PdfError) {
    return error;
  }
  const code = (error as { code?: unknown } | null)?.code;
  const message = error instanceof Error ? error.message : String(error);
  return new PdfError(typeof code === "string" ? (code as PdfErrorCode) : "RENDER_ERROR", message, {
    cause: error,
  });
}
