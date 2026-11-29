// Browser entry, pdfmake-compatible API: `import pdfMake from "pdfmake-rs/compat"`.
// Same settings as the default engine of `pdfmake-rs`.
import type { CompatApi } from "./types/compat.js";
import engine, { createPdf } from "./index.js";
import { openWindow, showPdf } from "./core/browser.js";
import { compatConfig, lazyPdf } from "./core/compat.js";

export type * from "./types/index.js";
export type * from "./types/compat.js";
export { PdfError } from "./core/errors.js";

// Object.assign keeps the fonts and vfs accessors of the config object.
const pdfMake: CompatApi = Object.assign(compatConfig(engine), {
  createPdf(docDefinition, options) {
    const pdf = lazyPdf(createPdf, docDefinition, options);
    const ready = () => pdf.main();
    return {
      getBuffer: async () => (await ready()).getBuffer(),
      getBase64: async () => (await ready()).getBase64(),
      getDataUrl: async () => (await ready()).getDataUrl(),
      getBlob: async () => (await ready()).getBlob(),
      getStream: async () => (await ready()).getStream(),
      download: async (fileName) => (await ready()).download(fileName),
      async open(win) {
        const target = openWindow(win);
        showPdf(target, (await ready()).getBuffer());
      },
      async print(win) {
        const target = openWindow(win);
        showPdf(target, (await pdf.printable()).getBuffer());
      },
    };
  },
} satisfies Pick<CompatApi, "createPdf">);
export default pdfMake;
