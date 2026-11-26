export default function init(input?: unknown): Promise<unknown>;
export class WasmOutputDocument {
  bytes(): Uint8Array;
  readonly pageCount: number;
  toBase64(): string;
}
export class WasmPdfMake {
  constructor();
  addVfsFile(name: string, bytes: Uint8Array): void;
  hasVfsFile(name: string): boolean;
  clearVfs(): void;
  addFonts(fonts: unknown): void;
  setFonts(fonts: unknown): void;
  clearFonts(): void;
  createPdf(
    docDef: unknown,
    options?: unknown,
    trampoline?: ((cbId: number, payload: unknown) => unknown) | null,
    progressCb?: ((progress: number) => void) | null
  ): WasmOutputDocument;
}
