// pdfmake-rs engine state and the operations on it, shared by all entry points.
import { PdfMakeError, fromWasmError } from "./errors.js";
import type {
  CreatePdfOptions,
  CustomTableLayout,
  FontSource,
  ProgressCallback,
  TDocumentDefinitions,
  TFontDictionary,
  TVirtualFileSystem,
} from "../types/index.js";
import { extractCallbacks } from "./callbackMap.js";
import { collectResources, inlineFileBytes, type ResourceRefs } from "./resources.js";
import { createUrlResolver, resolveUrl, type UrlResolver } from "./urlResolver.js";
import { decodeVirtualFile } from "./vfs.js";
import { reportUnknownProperties } from "./strict.js";
import { WasmPdfMake } from "./wasm.js";

/** A file the engine loaded for documents (a download or a local file), with its users. */
interface LoadedFile {
  refs: number;
  /** Settles when the bytes are in the VFS. */
  ready: Promise<void>;
  done: boolean;
  url: boolean;
  /** Cancels the download once no document waits for it. */
  controller?: AbortController;
}

export interface Engine {
  /** Created on first render, once the WebAssembly module is loaded. */
  instance: WasmPdfMake | null;
  /** VFS writes made before `instance` exists. */
  pending: Map<string, Uint8Array>;
  /** Fonts as given by the user (returned by `pdfMake.fonts`). */
  fonts: TFontDictionary;
  /** Fonts with byte sources replaced by VFS names, as sent to Rust. */
  fontFiles: Record<string, Record<string, string>>;
  fontsChanged: boolean;
  /**
   * Families from the entry point's default dictionary (pdfmake's browser default: Roboto)
   * that the user has not replaced. They are only used when their files are in the VFS.
   */
  defaultFamilies: Set<string>;
  /** Family names last sent to the WebAssembly instance. */
  sentFamilies: string;
  /** The object last assigned to `pdfMake.vfs`. */
  vfs: TVirtualFileSystem;
  tableLayouts: Record<string, CustomTableLayout>;
  progressCallback: ProgressCallback | null;
  resolver: UrlResolver;
  urlCaching: boolean;
  localAccessPolicy: ((path: string) => boolean) | null;
  loaded: Map<string, LoadedFile>;
  /** Prints a one-time warning; set by the Node.js entry points. */
  warn: ((key: string, message: string) => void) | null;
  disposed: boolean;
}

/** pdfmake's default font dictionary in browsers, for files from its `vfs_fonts.js`. */
export const PDFMAKE_BROWSER_FONTS: TFontDictionary = {
  Roboto: {
    normal: "Roboto-Regular.ttf",
    bold: "Roboto-Medium.ttf",
    italics: "Roboto-Italic.ttf",
    bolditalics: "Roboto-MediumItalic.ttf",
  },
};

/** `defaultFonts`: registered like pdfmake's, but only used once their files are added. */
export function createEngine(defaultFonts: TFontDictionary = {}): Engine {
  const engine: Engine = {
    instance: null,
    pending: new Map(),
    fonts: {},
    fontFiles: {},
    fontsChanged: false,
    defaultFamilies: new Set(),
    sentFamilies: "",
    vfs: {},
    tableLayouts: {},
    progressCallback: null,
    resolver: createUrlResolver(),
    urlCaching: false,
    localAccessPolicy: null,
    loaded: new Map(),
    warn: null,
    disposed: false,
  };
  addFonts(engine, defaultFonts);
  engine.defaultFamilies = new Set(Object.keys(defaultFonts));
  return engine;
}

// ---------------------------------------------------------------- virtual file system

export function writeFile(engine: Engine, name: string, bytes: Uint8Array): void {
  if (engine.instance) {
    engine.instance.addVfsFile(name, bytes);
  } else {
    engine.pending.set(name, bytes);
  }
}

export function hasFile(engine: Engine, name: string): boolean {
  return engine.pending.has(name) || (engine.instance?.hasVfsFile(name) ?? false);
}

export function removeFile(engine: Engine, name: string): void {
  engine.pending.delete(name);
  engine.instance?.removeVfsFile(name);
}

export function addVirtualFileSystem(engine: Engine, vfs: TVirtualFileSystem): void {
  for (const [name, file] of Object.entries(vfs)) {
    writeFile(engine, name, decodeVirtualFile(file));
  }
}

// ---------------------------------------------------------------- fonts

/** Stores byte font sources in the VFS and returns the family with file names only. */
function fontFileNames(engine: Engine, family: string, sources: Record<string, FontSource | undefined>) {
  const names: Record<string, string> = {};
  for (const [style, source] of Object.entries(sources)) {
    if (typeof source === "string") {
      names[style] = source;
    } else if (source) {
      const name = `@pdfmake-rs/fonts/${family}/${style}`;
      writeFile(engine, name, source instanceof Uint8Array ? source : new Uint8Array(source));
      names[style] = name;
    }
  }
  return names;
}

export function addFonts(engine: Engine, fonts: TFontDictionary): void {
  engine.fonts = { ...engine.fonts, ...fonts };
  for (const [family, sources] of Object.entries(fonts)) {
    engine.fontFiles[family] = fontFileNames(engine, family, { ...sources });
    engine.defaultFamilies.delete(family);
  }
  engine.fontsChanged = true;
}

export function setFonts(engine: Engine, fonts: TFontDictionary): void {
  engine.fonts = {};
  engine.fontFiles = {};
  engine.defaultFamilies.clear();
  addFonts(engine, fonts);
}

// ---------------------------------------------------------------- loaded files

/** Marks `name` as used by one more document if the engine loaded it (it may still be downloading). */
function reuseLoaded(engine: Engine, name: string, held: string[]): LoadedFile | undefined {
  const file = engine.loaded.get(name);
  if (file) {
    file.refs++;
    held.push(name);
  }
  return file;
}

/**
 * Records a file loaded for a document. Without `load` the bytes are already in the VFS;
 * otherwise `load` fetches them, with a signal that aborts once no document needs them.
 */
export function trackLoaded(
  engine: Engine,
  name: string,
  url: boolean,
  held: string[],
  load?: (signal: AbortSignal) => Promise<Uint8Array>,
): void {
  const file: LoadedFile = { refs: 1, ready: Promise.resolve(), done: load === undefined, url };
  if (load) {
    file.controller = new AbortController();
    file.ready = load(file.controller.signal).then(
      (bytes) => {
        // Not written when every document that wanted it gave up meanwhile.
        if (engine.loaded.get(name) === file) {
          writeFile(engine, name, bytes);
          file.done = true;
        }
      },
      (error: unknown) => {
        if (engine.loaded.get(name) === file) {
          engine.loaded.delete(name);
        }
        throw error;
      },
    );
  }
  engine.loaded.set(name, file);
  held.push(name);
}

/** Releases files used by a finished document; unused ones leave the VFS unless cached. */
export function releaseLoaded(engine: Engine, held: string[]): void {
  for (const name of held) {
    const file = engine.loaded.get(name);
    if (!file || --file.refs > 0 || (file.url && file.done && engine.urlCaching)) {
      continue;
    }
    engine.loaded.delete(name);
    if (file.done) {
      removeFile(engine, name);
    } else {
      file.controller?.abort();
    }
  }
}

/** Forgets downloaded URLs that no document is using. */
export function clearUrlCache(engine: Engine): void {
  for (const [name, file] of engine.loaded) {
    if (file.url && file.refs === 0) {
      engine.loaded.delete(name);
      removeFile(engine, name);
    }
  }
}

/** Rejects with `signal`'s reason when it aborts before `promise` settles. */
function abortable<T>(promise: Promise<T>, signal: AbortSignal | undefined): Promise<T> {
  if (!signal) {
    return promise;
  }
  return new Promise((resolve, reject) => {
    const onAbort = () => reject(signal.reason);
    signal.addEventListener("abort", onAbort, { once: true });
    promise.then(resolve, reject).finally(() => signal.removeEventListener("abort", onAbort));
  });
}

/**
 * Downloads the URLs a document needs that are not in the VFS yet. When `signal` aborts, this
 * rejects at once; downloads no other document waits for are cancelled when the caller
 * releases `held`.
 */
export async function downloadUrls(
  engine: Engine,
  refs: ResourceRefs,
  held: string[],
  signal?: AbortSignal,
): Promise<void> {
  signal?.throwIfAborted();
  const waits: Promise<void>[] = [];
  for (const { url, headers } of refs.urls) {
    const loaded = reuseLoaded(engine, url, held);
    if (loaded) {
      waits.push(loaded.ready);
    } else if (!hasFile(engine, url)) {
      if (!engine.resolver.policy) {
        engine.warn?.(
          "url",
          "No URL access policy defined. Consider using setUrlAccessPolicy() to restrict external resource downloads.",
        );
      }
      trackLoaded(engine, url, true, held, (download) => resolveUrl(engine.resolver, url, headers, download));
      waits.push(engine.loaded.get(url)!.ready);
    }
  }
  await abortable(Promise.all(waits), signal);
}

/** `createPdfSync`: URLs must already be in the VFS (added by the user or cached). */
export function requireUrls(engine: Engine, refs: ResourceRefs, held: string[]): void {
  const missing: string[] = [];
  for (const { url } of refs.urls) {
    const loaded = engine.loaded.get(url);
    if (loaded?.done) {
      reuseLoaded(engine, url, held);
    } else if (!hasFile(engine, url)) {
      missing.push(url);
    }
  }
  if (missing.length > 0) {
    throw new PdfMakeError(
      "SYNC_DOWNLOAD",
      `createPdfSync cannot download URLs; add these files with addVirtualFileSystem() or use createPdf: ${missing.join(", ")}`,
    );
  }
}

/** Uses a previously loaded local file, or reports that it must be read. */
export function needsLocalFile(engine: Engine, path: string, held: string[]): boolean {
  if (reuseLoaded(engine, path, held)) {
    return false;
  }
  return !hasFile(engine, path);
}

// ---------------------------------------------------------------- rendering

/** A document ready to render: callbacks replaced by ids, resources listed. */
export interface Job {
  doc: unknown;
  tableLayouts: Record<string, unknown>;
  invokeCallback: (id: number, payload: unknown) => unknown;
  callbackError: () => unknown;
  progressCallback: ProgressCallback | null;
  strict: boolean | "warn";
  resources: ResourceRefs;
}

export interface Rendered {
  bytes: Uint8Array;
  pageCount: number;
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);

/**
 * Frees the instance's WebAssembly memory (fonts and VFS files) and cancels its downloads.
 * Creating PDFs afterwards throws.
 */
export function dispose(engine: Engine): void {
  engine.disposed = true;
  for (const file of engine.loaded.values()) {
    file.controller?.abort();
  }
  engine.loaded.clear();
  engine.pending.clear();
  engine.instance?.free();
  engine.instance = null;
}

/** Validates arguments like pdfmake does (synchronously, in `createPdf`). */
export function validateArguments(docDefinition: unknown, options: unknown): void {
  if (!isObject(docDefinition)) {
    throw new PdfMakeError("INVALID_ARGUMENT", "Parameter 'docDefinition' has an invalid type. Object expected.");
  }
  if (options !== undefined && !isObject(options)) {
    throw new PdfMakeError("INVALID_ARGUMENT", "Parameter 'options' has an invalid type. Object expected.");
  }
}

export function prepare(engine: Engine, docDefinition: TDocumentDefinitions, options?: CreatePdfOptions): Job {
  const { sanitized, sanitizedTableLayouts, invokeCallback, callbackError } = extractCallbacks(docDefinition, {
    ...engine.tableLayouts,
    ...options?.tableLayouts,
  });
  inlineFileBytes(sanitized);
  return {
    doc: sanitized,
    tableLayouts: sanitizedTableLayouts,
    invokeCallback,
    callbackError,
    progressCallback: options?.progressCallback ?? engine.progressCallback,
    strict: options?.strict ?? false,
    resources: collectResources(sanitized, engine.fontFiles),
  };
}

function instance(engine: Engine): WasmPdfMake {
  if (engine.disposed) {
    throw new PdfMakeError("DISPOSED", "This pdfmake instance has been disposed");
  }
  engine.instance ??= new WasmPdfMake();
  for (const [name, bytes] of engine.pending) {
    engine.instance.addVfsFile(name, bytes);
  }
  engine.pending.clear();
  // Default families without their files stay out, so documents fall back to the other
  // registered fonts (or Helvetica) instead of failing on a missing file.
  const fonts = { ...engine.fontFiles };
  for (const family of engine.defaultFamilies) {
    const normal = fonts[family]?.normal;
    if (normal !== undefined && !hasFile(engine, normal)) {
      delete fonts[family];
    }
  }
  const families = Object.keys(fonts).join("\u0000");
  if (engine.fontsChanged || families !== engine.sentFamilies) {
    engine.instance.setFonts(fonts);
    engine.fontsChanged = false;
    engine.sentFamilies = families;
  }
  return engine.instance;
}

/** `strict` option: reports properties the engine ignores (before any download). */
export function checkProperties(engine: Engine, job: Job): void {
  if (job.strict) {
    let paths: string[];
    try {
      paths = instance(engine).findUnknownProperties(job.doc);
    } catch (error) {
      throw fromWasmError(error);
    }
    reportUnknownProperties(paths, job.strict);
  }
}

/** Renders a prepared document; the WebAssembly module must be loaded. */
export function render(engine: Engine, job: Job, openActionAsPrint: boolean): Rendered {
  const wasm = instance(engine);
  let output;
  try {
    output = wasm.createPdf(
      job.doc,
      { openActionAsPrint, tableLayouts: job.tableLayouts },
      job.invokeCallback,
      job.progressCallback,
    );
  } catch (error) {
    const thrown = job.callbackError();
    if (thrown !== undefined) {
      const message = thrown instanceof Error ? thrown.message : String(thrown);
      throw new PdfMakeError("CALLBACK_ERROR", `A document callback threw: ${message}`, { cause: thrown });
    }
    throw fromWasmError(error);
  }
  try {
    return { bytes: output.bytes(), pageCount: output.pageCount };
  } finally {
    output.free();
  }
}
