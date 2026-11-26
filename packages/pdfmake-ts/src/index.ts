import type {
  CustomTableLayout,
  FontContainer,
  PdfCreateOptions,
  PdfMakeBrowser,
  TDocumentDefinitions,
  TFontDictionary,
  UrlAccessPolicy,
} from "./types.js";
import { OutputDocumentBrowser, type WasmPdfMakeHandle } from "./OutputDocumentBrowser.js";
import { UrlResolver } from "./urlResolver.js";

export * from "./types.js";
export { OutputDocumentBrowser } from "./OutputDocumentBrowser.js";

interface WasmModule {
  default: (input?: unknown) => Promise<unknown>;
  WasmPdfMake: new () => WasmPdfMakeHandle & {
    addVfsFile(name: string, bytes: Uint8Array): void;
    hasVfsFile(name: string): boolean;
    clearVfs(): void;
    addFonts(fonts: unknown): void;
    setFonts(fonts: unknown): void;
    clearFonts(): void;
  };
}

function decodeBase64ToUint8Array(base64: string): Uint8Array {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

class PdfMakeFacade implements PdfMakeBrowser {
  private wasmInstancePromise: Promise<
    WasmPdfMakeHandle & {
      addVfsFile(name: string, bytes: Uint8Array): void;
      addFonts(fonts: unknown): void;
      setFonts(fonts: unknown): void;
      clearFonts(): void;
    }
  > | null = null;

  private pendingVfs: Array<[string, Uint8Array]> = [];
  private pendingFonts: Array<{ mode: "add" | "set" | "clear"; fonts?: TFontDictionary }> = [];
  private tableLayouts: Record<string, CustomTableLayout> = {};
  private urlResolver = new UrlResolver();
  private progressCallback: ((progress: number) => void) | null = null;

  private async getWasm() {
    if (!this.wasmInstancePromise) {
      this.wasmInstancePromise = (async () => {
        const mod = (await import("./wasm/pdfmake_wasm.js")) as unknown as WasmModule;
        await mod.default();
        const instance = new mod.WasmPdfMake();
        for (const [name, bytes] of this.pendingVfs) {
          instance.addVfsFile(name, bytes);
        }
        this.pendingVfs = [];
        for (const op of this.pendingFonts) {
          if (op.mode === "clear") {
            instance.clearFonts();
          } else if (op.mode === "set" && op.fonts) {
            instance.setFonts(op.fonts);
          } else if (op.mode === "add" && op.fonts) {
            instance.addFonts(op.fonts);
          }
        }
        this.pendingFonts = [];
        return instance;
      })();
    }
    return this.wasmInstancePromise;
  }

  createPdf(
    docDefinition: TDocumentDefinitions,
    options?: PdfCreateOptions
  ): OutputDocumentBrowser {
    return new OutputDocumentBrowser(
      () => this.getWasm(),
      docDefinition,
      options,
      this.progressCallback,
      { ...this.tableLayouts }
    );
  }

  addFontContainer(fontContainer: FontContainer): void {
    if (fontContainer.vfs) {
      this.addVirtualFileSystem(fontContainer.vfs);
    }
    if (fontContainer.fonts) {
      this.addFonts(fontContainer.fonts);
    }
  }

  addVirtualFileSystem(vfs: Record<string, string | Uint8Array>): void {
    for (const [name, value] of Object.entries(vfs)) {
      const bytes = typeof value === "string" ? decodeBase64ToUint8Array(value) : value;
      if (this.wasmInstancePromise) {
        void this.getWasm().then((w) => w.addVfsFile(name, bytes));
      } else {
        this.pendingVfs.push([name, bytes]);
      }
    }
  }

  addFonts(fonts: TFontDictionary): void {
    if (this.wasmInstancePromise) {
      void this.getWasm().then((w) => w.addFonts(fonts));
    } else {
      this.pendingFonts.push({ mode: "add", fonts });
    }
  }

  setFonts(fonts: TFontDictionary): void {
    if (this.wasmInstancePromise) {
      void this.getWasm().then((w) => w.setFonts(fonts));
    } else {
      this.pendingFonts = [{ mode: "set", fonts }];
    }
  }

  clearFonts(): void {
    if (this.wasmInstancePromise) {
      void this.getWasm().then((w) => w.clearFonts());
    } else {
      this.pendingFonts = [{ mode: "clear" }];
    }
  }

  addTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void {
    Object.assign(this.tableLayouts, tableLayouts);
  }

  setTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void {
    this.tableLayouts = { ...tableLayouts };
  }

  clearTableLayouts(): void {
    this.tableLayouts = {};
  }

  setUrlAccessPolicy(policy: UrlAccessPolicy | null): void {
    this.urlResolver.setAccessPolicy(policy);
  }

  registerUrlProtocol(protocol: string, handler?: (url: string) => Promise<Uint8Array>): void {
    this.urlResolver.registerProtocol(protocol, handler);
  }

  unregisterUrlProtocol(protocol: string): void {
    this.urlResolver.unregisterProtocol(protocol);
  }

  setUrlResourceCaching(enabled: boolean): void {
    this.urlResolver.setCaching(enabled);
  }

  setUrlResourceConcurrency(limit: number): void {
    this.urlResolver.setConcurrency(limit);
  }

  clearUrlResourceCache(): void {
    this.urlResolver.clearCache();
  }

  setProgressCallback(callback: ((progress: number) => void) | null): void {
    this.progressCallback = callback;
  }
}

const pdfMake: PdfMakeBrowser = new PdfMakeFacade();
export default pdfMake;
