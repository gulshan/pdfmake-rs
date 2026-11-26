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

### Instances and helpers

The default export is one shared instance, like pdfmake's. `createPdfMake()` returns an
independent one with its own fonts, files and settings, for servers that render for several
tenants. The browser builds also export `downloadPdf(bytes, name)` and `openPdf(bytes, win)`.

## Differences from pdfmake

- Extra API: `initWasm`, `initWasmSync`, `createPdfMake`, `registerUrlProtocol`,
  `unregisterUrlProtocol`, `setUrlResourceConcurrency`, `pageCount` on sync documents, font
  sources as bytes (`{ Roboto: { normal: uint8Array } }`), async URL access policies, and the
  `unbreakableOverflow` document setting.
- `getStream()` returns a web `ReadableStream` in browsers and a Node.js `Readable` in Node.js
  (pdfmake returns a pdfkit stream).
- Node.js: the URL and local access policy warnings are printed once per instance, when a URL or
  local file is first used, instead of on every `createPdf`.
- `addFontContainer({ standardFonts })` is accepted; the AFM data is ignored.
- Some document features are accepted but not rendered yet; see the header of
  `src/types/document.ts`.

Types are included and do not depend on `@types/pdfmake`; documents typed with
`@types/pdfmake` are accepted.
