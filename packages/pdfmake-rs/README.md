# pdfmake-rs

pdfmake 0.3–compatible PDF generation, with the layout engine and PDF writer in Rust compiled to
WebAssembly. Same document definitions, same API, for browsers and Node.js.

```sh
npm install pdfmake-rs
# or, as a drop-in for code that imports "pdfmake":
npm install pdfmake@npm:pdfmake-rs
```

## Entry points

| Import                                          | Browser                                          | Node.js                                                           |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------- |
| `pdfmake-rs`                                    | async API, `download`/`open`/`print`             | async API, `write(file)`, `getStream()` → `Readable`, local files |
| `pdfmake-rs/sync`                               | sync API (load the module first)                 | sync API (module loads on first use)                              |
| `pdfmake-rs/browser`, `pdfmake-rs/browser/sync` | force the browser build                          |                                                                   |
| `pdfmake-rs/node`, `pdfmake-rs/node/sync`       |                                                  | force the Node.js build                                           |
| `pdfmake-rs/wasm`                               | the `.wasm` file, for bundlers that need its URL |                                                                   |

The `node` export condition selects the Node.js build; everything else gets the browser build.

### Async (pdfmake API)

```js
import pdfMake from "pdfmake-rs";

pdfMake.addVirtualFileSystem(vfs); // e.g. from pdfmake's vfs_fonts.js
pdfMake.addFonts({ Roboto: { normal: "Roboto-Regular.ttf", bold: "Roboto-Medium.ttf" } });

const pdf = pdfMake.createPdf({ content: ["Hello"] });
await pdf.download("hello.pdf"); // browser
await pdf.write("hello.pdf"); // Node.js
```

### Sync

```js
import pdfMake from "pdfmake-rs/sync";

await pdfMake.initWasm(); // browsers only; or pdfMake.initWasmSync(bytesOrModule)
const pdf = pdfMake.createPdf({ content: ["Hello"] });
pdf.pageCount; // 1
const bytes = pdf.getBuffer(); // Uint8Array (Buffer in Node.js)
```

The sync API does not download URLs. Images and fonts must be in the VFS (also under a URL name),
be `data:` URLs, or (Node.js) be files on disk.

### Fonts

The 14 standard PDF fonts work without font files, measured like pdfkit (WinAnsi characters
only):

```js
pdfMake.setFonts({
  Helvetica: {
    normal: "Helvetica",
    bold: "Helvetica-Bold",
    italics: "Helvetica-Oblique",
    bolditalics: "Helvetica-BoldOblique",
  },
  Times: { normal: "Times-Roman", bold: "Times-Bold", italics: "Times-Italic", bolditalics: "Times-BoldItalic" },
});
```

With no fonts registered, documents use Helvetica. Roboto (SIL Open Font License 1.1) ships
with the package:

| Import                        | Contents                                                                                  |
| ----------------------------- | ----------------------------------------------------------------------------------------- |
| `pdfmake-rs/fonts/roboto`     | browsers: URLs of the font files (downloaded by the async API); Node.js: the files' bytes |
| `pdfmake-rs/fonts/roboto/vfs` | the files embedded as base64 (about 840 KB of JS), for the browser sync API               |
| `pdfmake-rs/fonts/Roboto/*`   | the `.ttf` files and `OFL.txt`                                                            |

```js
import roboto from "pdfmake-rs/fonts/roboto";
pdfMake.addFontContainer(roboto);
```

Like pdfmake, the browser builds start with a `Roboto` entry pointing at `Roboto-Regular.ttf`
and friends, so files added with `addVirtualFileSystem` (e.g. from pdfmake's `vfs_fonts.js`)
are used without `addFonts`; until those files are added, that entry is ignored.

### Instances and helpers

The default export is one shared instance, like pdfmake's. `createPdfMake()` returns an
independent one with its own fonts, files and settings, for servers that render for several
tenants; `dispose()` (or `using`) frees its WebAssembly memory when it is no longer needed:

```js
import { createPdfMake } from "pdfmake-rs";

using tenant = createPdfMake();
tenant.addFontContainer(fonts);
const pdf = await tenant.render(docDefinition); // = createPdf(docDefinition).getBuffer()
```

`render(doc, options)` (async entries) and `renderSync(doc, options)` (sync entries) are also
exported for the default instance. Async documents have `getPageCount()`, sync documents a
`pageCount` property.

Pass `{ signal }` (an `AbortSignal`) in the options to cancel a document: its results reject with
the signal's reason and downloads no other document waits for are aborted (protocol handlers
receive the signal as their third argument). Rendering itself is one synchronous step and is not
interrupted.

The browser builds also export `downloadPdf(bytes, name)` and `openPdf(bytes, win)`.

### Errors and strict mode

Errors from configuring pdfmake-rs and generating documents are `PdfMakeError`s (exported by every
entry point) with a `code`, and the underlying error as `cause` where there is one. Failures to
load the `.wasm` file and a blocked popup in `open()`/`print()` stay plain errors.

| Code                                                | When                                                                               |
| --------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `FONT_NOT_FOUND`, `FILE_NOT_FOUND`                  | a font family, or a font/image file in the VFS, is missing                         |
| `INVALID_FONT`, `INVALID_IMAGE`, `INVALID_DOCUMENT` | unreadable font or image data, malformed document                                  |
| `UNBREAKABLE_OVERFLOW`                              | an `unbreakable` block is taller than a page (with `unbreakableOverflow: "error"`) |
| `RENDER_ERROR`, `ENCRYPTION_ERROR`                  | failures while writing the PDF                                                     |
| `CALLBACK_ERROR`                                    | a document callback threw (`cause`: what it threw)                                 |
| `URL_ACCESS_DENIED`, `LOCAL_ACCESS_DENIED`          | an access policy refused a URL or a local file                                     |
| `DOWNLOAD_FAILED`                                   | a URL could not be downloaded (`cause`: the network or handler error)              |
| `SYNC_DOWNLOAD`                                     | the sync API needs a URL that is not in the VFS                                    |
| `WASM_NOT_LOADED`, `DISPOSED`, `INVALID_ARGUMENT`   | API misuse                                                                         |
| `UNKNOWN_PROPERTIES`                                | the `strict` option found ignored properties                                       |

Cancelling with a `signal` rejects with the signal's reason instead.

`createPdf(doc, { strict: true })` rejects before rendering when the document has properties the
engine ignores; `error.properties` lists each with its path and whether it is `unsupported` (a
pdfmake feature not rendered yet, such as `snakingColumns`) or `unknown` (often a typo, such as
`colour`). `strict: "warn"` logs them and renders anyway. Properties inside values that can take
several shapes (such as a `header` object) are not checked.

## Differences from pdfmake

- Extra API: `initWasm`, `initWasmSync`, `createPdfMake`, `dispose`, `render`/`renderSync`,
  `getPageCount()`/`pageCount`, the `signal` option, font sources as bytes
  (`{ Roboto: { normal: uint8Array } }`), async URL access policies, the
  `unbreakableOverflow` document setting, and `table.columnAlignments` (the alignment of
  each column's cells, e.g. `[null, "right", "right"]`; a cell's own alignment or style wins).
- `registerUrlProtocol`, `unregisterUrlProtocol` and `setUrlResourceConcurrency` (default 5)
  follow pdfmake's unreleased API after 0.3.15. Handlers get
  `(url, headers, validateUrlAccessPolicy, signal)` and return `{ buffer, url }` (the final
  URL after redirects) or just the bytes. The access policy is checked on every redirect in
  Node.js and on the final URL in browsers, which hide redirects from `fetch`.
- Without a `Roboto` family, text without a `font` uses the first registered family (pdfmake
  reports an error).
- `getStream()` returns a web `ReadableStream` in browsers and a Node.js `Readable` in Node.js
  (pdfmake returns a pdfkit stream).
- Node.js: the URL and local access policy warnings are printed once per instance, when a URL or
  local file is first used, instead of on every `createPdf`.
- `addFontContainer({ standardFonts })` is accepted; the AFM data is ignored (the standard fonts
  are built in, in browsers too).
- With no fonts registered, text is set in Helvetica instead of failing.
- `canvas`: an ellipse without `r2` uses `r1` (pdfmake fails), a pattern fill is painted with
  its color, and an aligned canvas with margins is aligned by its own width, as pdfmake after
  0.3.15 (0.3.15 also subtracts the margins). Like pdfmake, `path` elements use page
  coordinates and a canvas taller than a page is an error.
- `pageReference` and `textReference` also work in a static `header`, `footer` or
  `background` (pdfmake 0.3.15 reports "Page reference id not found" there).
- An attachment from the VFS without a `name` is named after its VFS entry (pdfmake names it
  after the file's bytes), and an `attachment` node in an `auto`-width column is as wide as its
  icon (pdfmake fails).
- Output is deterministic: without `version` the header says PDF 1.7 (pdfmake writes 1.3 and
  uses the same later features), and `info` has only the entries you give (pdfmake adds
  `Producer` and `Creator` "pdfmake" and the current `CreationDate`). Encrypted documents are
  PDF 1.7 whatever the `version` (AES-256). Like pdfmake, versions other than 1.3 add XMP
  metadata, and `subset` only adds the PDF/A or PDF/UA identification (and an sRGB output
  intent); `tagged` marks the PDF as tagged without tagging its content.
- An outline entry opens at its line (pdfmake opens the top of its page), and closed entries
  with children have a negative `Count`, as the PDF specification asks.
- `fontFeatures` also accepts `{ liga: false }` and `"-liga"` to turn default features off.
- Some document features are accepted but not rendered yet; see the header of
  `src/types/document.ts`.

Types are included and do not depend on `@types/pdfmake`; documents typed with
`@types/pdfmake` are accepted.
