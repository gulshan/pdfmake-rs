import type {
  CustomTableLayout,
  OutputDocumentBrowser as IOutputDocumentBrowser,
  PdfCreateOptions,
} from "./types/index.js";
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
  private cachedPrintOutput: Promise<WasmOutputHandle> | null = null;

  constructor(
    private readonly getWasm: () => Promise<WasmPdfMakeHandle>,
    private readonly docDefinition: unknown,
    private readonly options: PdfCreateOptions | undefined,
    private readonly defaultProgressCb: ((progress: number) => void) | null,
    private readonly registeredTableLayouts: Record<string, CustomTableLayout> = {},
    /** Fetches remote resources referenced by the (sanitized) document into the VFS. */
    private readonly prepareResources?: (docDefinition: unknown) => Promise<void>
  ) {}

  private generate(openActionAsPrint: boolean): Promise<WasmOutputHandle> {
    return (async () => {
      const wasm = await this.getWasm();
      const tableLayouts = {
        ...this.registeredTableLayouts,
        ...(this.options?.tableLayouts ?? {}),
      } as Record<string, unknown>;
      const { sanitized, sanitizedTableLayouts, invokeCallback } = extractCallbacks(
        this.docDefinition,
        tableLayouts
      );
      await this.prepareResources?.(sanitized);
      const progressCb = this.options?.progressCallback ?? this.defaultProgressCb ?? null;
      const coreOptions = {
        openActionAsPrint,
        tableLayouts: sanitizedTableLayouts,
      };
      return wasm.createPdf(sanitized, coreOptions, invokeCallback, progressCb);
    })();
  }

  private ensureGenerated(): Promise<WasmOutputHandle> {
    if (!this.cachedOutput) {
      this.cachedOutput = this.generate(this.options?.openActionAsPrint ?? false);
    }
    return this.cachedOutput;
  }

  private ensurePrintGenerated(): Promise<WasmOutputHandle> {
    if (this.options?.openActionAsPrint) {
      return this.ensureGenerated();
    }
    if (!this.cachedPrintOutput) {
      this.cachedPrintOutput = this.generate(true);
    }
    return this.cachedPrintOutput;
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

  /** Opens the PDF with an embedded `/OpenAction` Print, so the viewer shows the print dialog. */
  async print(win?: Window | null): Promise<void> {
    // Open the window synchronously (before awaiting) so popup blockers allow it.
    const target = win ?? window.open("", "_blank");
    if (!target) {
      throw new Error("Unable to open PDF window for printing");
    }
    const out = await this.ensurePrintGenerated();
    const bytes = out.bytes();
    const blob = new Blob([bytes as Uint8Array<ArrayBuffer>], { type: "application/pdf" });
    target.location.href = URL.createObjectURL(blob);
  }
}
