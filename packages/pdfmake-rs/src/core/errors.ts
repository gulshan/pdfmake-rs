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
  | "DISPOSED";

/**
 * Error thrown or rejected by pdfmake-rs. Messages match the previous plain errors; `code`
 * says what failed, `cause` holds the underlying error (e.g. what a document callback threw).
 */
export class PdfError extends Error {
  readonly code: PdfErrorCode;
  /**
   * For `INVALID_DOCUMENT`: JavaScript-style path of the offending property, e.g.
   * `content[2].stack[0].fontSze` (absent when the document itself is invalid).
   */
  readonly path?: string;

  constructor(code: PdfErrorCode, message: string, options?: { cause?: unknown; path?: string }) {
    super(message, options?.cause === undefined ? undefined : { cause: options.cause });
    this.name = "PdfError";
    this.code = code;
    if (options?.path !== undefined) {
      this.path = options.path;
    }
  }
}

/** Wraps an error from the WebAssembly module (a JS `Error` with a `code`) or anything else. */
export function fromWasmError(error: unknown): PdfError {
  if (error instanceof PdfError) {
    return error;
  }
  const { code, path } = (error ?? {}) as { code?: unknown; path?: unknown };
  const message = error instanceof Error ? error.message : String(error);
  return new PdfError(typeof code === "string" ? (code as PdfErrorCode) : "RENDER_ERROR", message, {
    cause: error,
    ...(typeof path === "string" ? { path } : {}),
  });
}
