# pdfmake-rs

pdfmake 0.3–compatible PDF generation, with the layout engine and PDF writer in Rust compiled to
WebAssembly, for browsers and Node.js. Same document definitions; pdfmake's API is available
from `pdfmake-rs/compat`.

```sh
npm install pdfmake-rs
```

## Entry points

| Import                                            | Contents                                                            |
| ------------------------------------------------- | ------------------------------------------------------------------- |
| `pdfmake-rs`                                      | the API below                                                       |
| `pdfmake-rs/compat`                               | pdfmake's API (see [pdfmake compatibility](#pdfmake-compatibility)) |
| `pdfmake-rs/browser`, `pdfmake-rs/browser/compat` | force the browser build                                             |
| `pdfmake-rs/node`, `pdfmake-rs/node/compat`       | force the Node.js build                                             |
| `pdfmake-rs/wasm`                                 | the `.wasm` file, for bundlers that need its URL                    |

The `node` export condition selects the Node.js build; everything else gets the browser build.

## Usage

`createPdf` does everything that waits: it loads the WebAssembly module, reads local files
(Node.js), downloads URLs and renders the document, then resolves with the PDF. Every error
rejects there; the PDF's methods are synchronous.

```js
import { createPdf } from "pdfmake-rs";

const pdf = await createPdf({ content: ["Hello"] });
pdf.pageCount; // 1
pdf.getBuffer(); // Uint8Array (Buffer in Node.js); also getBase64(), getDataUrl(), getBlob(), getStream()
pdf.download("hello.pdf"); // browsers; also open(win)
await pdf.write("hello.pdf"); // Node.js
```

To print, create the PDF with `{ openActionAsPrint: true }` and `open()` it. `render(doc)` is
`(await createPdf(doc)).getBuffer()`.

The WebAssembly module loads on the first `createPdf`. `initWasm(source?)` loads it earlier, or
from another place (bytes, a compiled module, a URL or a `fetch` response).

### Fonts

The 14 standard PDF fonts work without font files, measured like pdfkit (WinAnsi characters
only):

```js
import engine from "pdfmake-rs";

engine.setFonts({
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

| Import                        | Contents                                                                                |
| ----------------------------- | --------------------------------------------------------------------------------------- |
| `pdfmake-rs/fonts/roboto`     | browsers: URLs of the font files (downloaded by `createPdf`); Node.js: the files' bytes |
| `pdfmake-rs/fonts/roboto/vfs` | the files embedded as base64 (about 840 KB of JS), for browsers without downloads       |
| `pdfmake-rs/fonts/Roboto/*`   | the `.ttf` files and `OFL.txt`                                                          |

```js
import roboto from "pdfmake-rs/fonts/roboto";
engine.addFontContainer(roboto);
```

Like pdfmake, the browser builds start with a `Roboto` entry pointing at `Roboto-Regular.ttf`
and friends, so files added with `addVirtualFileSystem` (e.g. from pdfmake's `vfs_fonts.js`)
are used without `addFonts`; until those files are added, that entry is ignored.

### Engines

The default export is one shared engine: its fonts, files and settings are used by the named
`createPdf` and `render`. `createPdfEngine()` returns an independent one, for servers that render
for several tenants; `dispose()` (or `using`) frees its WebAssembly memory when it is no longer
needed:

```js
import { createPdfEngine } from "pdfmake-rs";

using tenant = createPdfEngine();
tenant.addFontContainer(fonts);
const bytes = await tenant.render(docDefinition);
```

Pass `{ signal }` (an `AbortSignal`) in the options to cancel a document: `createPdf` rejects
with the signal's reason and downloads no other document waits for are aborted (protocol
handlers receive the signal as their third argument). Rendering itself is one synchronous step
and is not interrupted.

The browser builds also export `downloadPdf(bytes, name)` and `openPdf(bytes, win)`.

### Errors and invalid documents

Errors from configuring an engine and generating documents are `PdfError`s (exported by every
entry point) with a `code`, and the underlying error as `cause` where there is one. Failures to
load the `.wasm` file and a blocked popup in `open()`/`print()` stay plain errors.

| Code                                                | When                                                                               |
| --------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `FONT_NOT_FOUND`, `FILE_NOT_FOUND`                  | a font family, or a font/image file in the VFS, is missing                         |
| `INVALID_FONT`, `INVALID_IMAGE`, `INVALID_DOCUMENT` | unreadable font or image data, invalid document (see below)                        |
| `UNBREAKABLE_OVERFLOW`                              | an `unbreakable` block is taller than a page (with `unbreakableOverflow: "error"`) |
| `RENDER_ERROR`, `ENCRYPTION_ERROR`                  | failures while writing the PDF                                                     |
| `CALLBACK_ERROR`                                    | a document callback threw (`cause`: what it threw)                                 |
| `URL_ACCESS_DENIED`, `LOCAL_ACCESS_DENIED`          | an access policy refused a URL or a local file                                     |
| `DOWNLOAD_FAILED`                                   | a URL could not be downloaded (`cause`: the network or handler error)              |
| `DISPOSED`, `INVALID_ARGUMENT`                      | API misuse                                                                         |

Cancelling with a `signal` rejects with the signal's reason instead.

Documents are checked strictly, before any resource is downloaded: an unknown property (often a
typo, such as `colour`), a node with several content properties (`{ text, stack }`), a property
of another kind of node (`fit` on a `text`), an unknown keyword (`decoration: "wavy"`), an
unknown color name (`color: "grren"`; colors are lowercase CSS names or `#rgb` / `#rrggbb`) or
a malformed value (`margin: [1, 2, 3]`, `width: "star"`) rejects with `INVALID_DOCUMENT`.
`error.path` says where, e.g. `content[2].stack[0].colour`. The TypeScript types reject the
same documents, so typed code finds these mistakes at compile time. A malformed `#` color
(`"#12"`) passes the types and is ignored, as in pdfmake.

## pdfmake compatibility

`pdfmake-rs/compat` exports pdfmake 0.3's API, for code written for pdfmake:

```js
import pdfMake from "pdfmake-rs/compat";

pdfMake.addVirtualFileSystem(vfs); // e.g. from pdfmake's vfs_fonts.js
pdfMake.createPdf(docDefinition).download("doc.pdf"); // browsers; write(file) in Node.js
```

`createPdf` returns the document at once and generates it on first use; its methods
(`getBuffer`, `getBase64`, `getDataUrl`, `getBlob`, `getStream`, `download`, `open`, `print`,
`write`) return promises. The settings are those of the default engine of `pdfmake-rs`.

## Differences from pdfmake

- The main entry has its own API (async `createPdf` resolving with the rendered PDF, `render`,
  `initWasm`, `createPdfEngine`/`dispose`, the `define*` helpers); pdfmake's is in
  `pdfmake-rs/compat`. Both accept the `signal` option, font sources as bytes
  (`{ Roboto: { normal: uint8Array } }`), async URL access policies, the `unbreakableOverflow`
  document setting, and `table.columnAlignments` (the alignment of each column's cells, e.g.
  `[null, "right", "right"]`; a cell's own alignment or style wins).
- Documents are checked strictly (see [Errors and invalid documents](#errors-and-invalid-documents)):
  pdfmake ignores unknown properties and keywords and, for a node with several content
  properties, picks one; pdfmake-rs rejects such documents. Its TypeScript types are stricter
  than `@types/pdfmake` accordingly.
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
- `canvas`: an ellipse without `r2` uses `r1` (pdfmake fails), and an aligned canvas with margins is aligned by its own width, as pdfmake after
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
- A pattern fill with a pattern the document does not define is painted with its color.

## Types

Types are included and do not depend on `@types/pdfmake`; documents typed with
`@types/pdfmake` are accepted. `DocumentDefinition` is another name for
`TDocumentDefinitions`.

In JavaScript, `defineDocument`, `defineContent`, `defineTableLayout` and `defineStyles`
give editors the types (like Vite's `defineConfig`): they return their argument unchanged, and
properties are completed and checked, callbacks included.

```js
import { createPdf, defineDocument, defineTableLayout } from "pdfmake-rs";

const zebra = defineTableLayout({ fillColor: (row) => (row % 2 ? "#eee" : null) });

const doc = defineDocument({
  header: (page, count) => `${page} / ${count}`, // page and count are numbers
  content: [{ table: { body: [["a"], ["b"]] }, layout: zebra }],
});
await (await createPdf(doc)).write("doc.pdf");
```
