// Node.js entry, pdfmake-compatible API: `import pdfMake from "pdfmake-rs/compat"` (the "node"
// export condition). Same settings as the default engine of `pdfmake-rs`.
import type { CompatApiNode } from "./types/compat-node.js";
import engine, { createPdf } from "./node.js";
import { compatConfig, lazyPdf } from "./core/compat.js";

export type * from "./types/index.js";
export type * from "./types/node.js";
export type * from "./types/compat.js";
export type * from "./types/compat-node.js";
export { PdfError } from "./core/errors.js";

// Object.assign keeps the fonts and vfs accessors of the config object.
const pdfMake: CompatApiNode = Object.assign(compatConfig(engine), {
  setLocalAccessPolicy: (policy) => engine.setLocalAccessPolicy(policy),
  createPdf(docDefinition, options) {
    const pdf = lazyPdf(createPdf, docDefinition, options);
    const ready = () => pdf.main();
    return {
      getBuffer: async () => (await ready()).getBuffer(),
      getBase64: async () => (await ready()).getBase64(),
      getDataUrl: async () => (await ready()).getDataUrl(),
      getBlob: async () => (await ready()).getBlob(),
      getStream: async () => (await ready()).getStream(),
      write: async (filename) => (await ready()).write(filename),
    };
  },
} satisfies Pick<CompatApiNode, "createPdf" | "setLocalAccessPolicy">);
export default pdfMake;
