/** Raw file contents. */
export type BinaryData = Uint8Array | ArrayBuffer;

/** A VFS file name, a URL, a local path (Node.js), or the font file itself. */
export type FontSource = string | BinaryData;

/** Font files of one family; `normal` is used for any style that is missing. */
export interface TFontFamilyTypes {
  normal?: FontSource;
  bold?: FontSource;
  italics?: FontSource;
  bolditalics?: FontSource;
}

/** Font families by name, as used in `font` style properties. */
export type TFontDictionary = Record<string, TFontFamilyTypes>;

export type VfsEncoding = "base64" | "utf8" | "utf-8" | "latin1" | "binary" | "hex";

/** A VFS file: base64 text, bytes, or data with an explicit encoding (default `base64`). */
export type TVirtualFile = string | Uint8Array | { data: string | Uint8Array; encoding?: VfsEncoding | (string & {}) };

/** Files by name; fonts and images refer to these names. */
export type TVirtualFileSystem = Record<string, TVirtualFile>;

/** Fonts with the files they need, as built by pdfmake's `vfs_fonts.js`. */
export interface TFontContainer {
  vfs?: TVirtualFileSystem;
  fonts?: TFontDictionary;
  /** pdfkit AFM data in pdfmake; pdfmake-rs accepts and ignores it. */
  standardFonts?: unknown[];
}
