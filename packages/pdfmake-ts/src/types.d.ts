import type {
  TDocumentDefinitions,
  TFontDictionary,
  CustomTableLayout,
} from "pdfmake/interfaces";

export type { TDocumentDefinitions, TFontDictionary, CustomTableLayout };

export interface PdfCreateOptions {
  tableLayouts?: Record<string, CustomTableLayout>;
  fonts?: TFontDictionary;
  vfs?: Record<string, string | Uint8Array>;
  progressCallback?: (progress: number) => void;
  openActionAsPrint?: boolean;
}

export interface FontContainer {
  vfs?: Record<string, string | Uint8Array>;
  fonts?: TFontDictionary;
}

export type UrlAccessPolicy = (url: string) => boolean | Promise<boolean>;

export interface OutputDocumentBrowser {
  getBuffer(): Promise<Uint8Array>;
  getBlob(): Promise<Blob>;
  getBase64(): Promise<string>;
  getDataUrl(): Promise<string>;
  download(defaultFileName?: string): Promise<void>;
  open(win?: Window | null): Promise<void>;
  print(win?: Window | null): Promise<void>;
}

export interface PdfMakeBrowser {
  createPdf(
    docDefinition: TDocumentDefinitions,
    options?: PdfCreateOptions
  ): OutputDocumentBrowser;
  addFontContainer(fontContainer: FontContainer): void;
  addVirtualFileSystem(vfs: Record<string, string | Uint8Array>): void;
  addFonts(fonts: TFontDictionary): void;
  setFonts(fonts: TFontDictionary): void;
  clearFonts(): void;
  addTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void;
  setTableLayouts(tableLayouts: Record<string, CustomTableLayout>): void;
  clearTableLayouts(): void;
  setUrlAccessPolicy(policy: UrlAccessPolicy | null): void;
  registerUrlProtocol(protocol: string, handler?: (url: string) => Promise<Uint8Array>): void;
  unregisterUrlProtocol(protocol: string): void;
  setUrlResourceCaching(enabled: boolean): void;
  setUrlResourceConcurrency(limit: number): void;
  clearUrlResourceCache(): void;
  setProgressCallback(callback: ((progress: number) => void) | null): void;
}
