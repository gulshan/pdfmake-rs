import type { OutputDocumentBrowser as IOutputDocumentBrowser, PdfCreateOptions } from "./types.js";
import { extractCallbacks } from "./callbackMap.js";

export interface WasmOutputHandle {
  bytes(): Uint8Array;
  readonly pageCount: number;
  toBase64(): string;
}

export interface WasmPdfMakeHandle {
  createPdf(
    docDef: unknown,
    options?: unknown,
    trampoline?: ((cbId: number, payload: unknown) => unknown) | null,
    progressCb?: ((progress: number) => void) | null
  ): WasmOutputHandle;
}

export class OutputDocumentBrowser implements IOutputDocumentBrowser {
  private cachedOutput: Promise<WasmOutputHandle> | null = null;

  constructor(
    private readonly getWasm: () => Promise<WasmPdfMakeHandle>,
    private readonly docDefinition: unknown,
    private readonly options: PdfCreateOptions | undefined,
    private readonly defaultProgressCb: ((progress: number) => void) | null
  ) {}

  private ensureGenerated(): Promise<WasmOutputHandle> {
    if (!this.cachedOutput) {
      this.cachedOutput = (async () => {
        const wasm = await this.getWasm();
        const { sanitized, invokeCallback } = extractCallbacks(
          this.docDefinition,
          this.options?.tableLayouts as Record<string, unknown> | undefined
        );
        const progressCb = this.options?.progressCallback ?? this.defaultProgressCb ?? null;
        const coreOptions = {
          openActionAsPrint: this.options?.openActionAsPrint ?? false,
        };
        return wasm.createPdf(sanitized, coreOptions, invokeCallback, progressCb);
      })();
    }
    return this.cachedOutput;
  }

  async getBuffer(): Promise<Uint8Array> {
    const out = await this.ensureGenerated();
    return out.bytes();
  }

  async getBlob(): Promise<Blob> {
    const bytes = await this.getBuffer();
    return new Blob([bytes as Uint8Array<ArrayBuffer>], { type: "application/pdf" });
  }

  async getBase64(): Promise<string> {
    const out = await this.ensureGenerated();
    return out.toBase64();
  }

  async getDataUrl(): Promise<string> {
    const base64 = await this.getBase64();
    return `data:application/pdf;base64,${base64}`;
  }

  async download(defaultFileName = "file.pdf"): Promise<void> {
    const blob = await this.getBlob();
    const url = URL.createObjectURL(blob);
    try {
      const a = document.createElement("a");
      a.href = url;
      a.download = defaultFileName;
      a.style.display = "none";
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
    } finally {
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    }
  }

  async open(win?: Window | null): Promise<void> {
    const blob = await this.getBlob();
    const url = URL.createObjectURL(blob);
    const target = win ?? window.open("", "_blank");
    if (target) {
      target.location.href = url;
    } else {
      throw new Error("Unable to open PDF window (popup blocked?)");
    }
  }

  async print(win?: Window | null): Promise<void> {
    const target = win ?? window.open("", "_blank");
    const blob = await this.getBlob();
    const url = URL.createObjectURL(blob);
    if (target) {
      target.location.href = url;
      target.addEventListener("load", () => {
        target.print();
      });
    } else {
      throw new Error("Unable to open PDF window for printing");
    }
  }
}
