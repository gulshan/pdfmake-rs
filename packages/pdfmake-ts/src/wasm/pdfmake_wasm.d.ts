/* tslint:disable */
/* eslint-disable */

/**
 * Generated PDF output exposed to JavaScript.
 */
export class WasmOutputDocument {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Returns the generated PDF as a `Uint8Array`.
     */
    bytes(): Uint8Array;
    /**
     * Returns the generated PDF encoded as a base64 string.
     */
    toBase64(): string;
    /**
     * Returns the total number of pages in the generated PDF.
     */
    readonly pageCount: number;
}

/**
 * WebAssembly facade over `pdfmake_core::PdfMake`.
 */
export class WasmPdfMake {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Adds or merges font family definitions.
     */
    addFonts(fonts_js: any): void;
    /**
     * Inserts a binary file (font or image) into the virtual file system.
     */
    addVfsFile(name: string, bytes: Uint8Array | number[]): void;
    /**
     * Clears all registered font families.
     */
    clearFonts(): void;
    /**
     * Clears all entries in the virtual file system.
     */
    clearVfs(): void;
    /**
     * Generates a PDF document from a JS `DocumentDefinition`.
     */
    createPdf(doc_def_js: any, options_js: any, trampoline?: Function | null, progress_cb?: Function | null): WasmOutputDocument;
    /**
     * Returns `true` if a file exists in the virtual file system.
     */
    hasVfsFile(name: string): boolean;
    /**
     * Creates a new `WasmPdfMake` instance.
     */
    constructor();
    /**
     * Replaces all font family definitions.
     */
    setFonts(fonts_js: any): void;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmoutputdocument_free: (a: number, b: number) => void;
    readonly __wbg_wasmpdfmake_free: (a: number, b: number) => void;
    readonly wasmoutputdocument_bytes: (a: number) => any;
    readonly wasmoutputdocument_pageCount: (a: number) => number;
    readonly wasmoutputdocument_toBase64: (a: number, b: number) => void;
    readonly wasmpdfmake_addFonts: (a: number, b: number, c: any) => void;
    readonly wasmpdfmake_addVfsFile: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly wasmpdfmake_clearFonts: (a: number) => void;
    readonly wasmpdfmake_clearVfs: (a: number) => void;
    readonly wasmpdfmake_createPdf: (a: number, b: number, c: any, d: any, e: number, f: number) => void;
    readonly wasmpdfmake_hasVfsFile: (a: number, b: number, c: number) => number;
    readonly wasmpdfmake_new: () => number;
    readonly wasmpdfmake_setFonts: (a: number, b: number, c: any) => void;
    readonly __wbindgen_export: (a: number, b: number) => number;
    readonly __wbindgen_export2: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_export3: (a: number, b: number, c: number) => void;
    readonly __wbindgen_export4: (a: number) => void;
    readonly __wbindgen_export5: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
    readonly __wbindgen_export6: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
