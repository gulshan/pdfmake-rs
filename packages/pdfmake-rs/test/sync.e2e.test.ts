// End-to-end: the browser entry's createPdfSync, run in Node.js. Requires `pnpm build:wasm`.
// Runs in its own module graph (vitest isolates test files), so the module starts unloaded.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(here, "..", "src", "wasm", "pdfmake_wasm_bg.wasm");
const built = fs.existsSync(wasmPath) && fs.existsSync(path.join(here, "..", "src", "wasm", "pdfmake_wasm.js"));

describe.skipIf(!built)("browser createPdfSync", async () => {
  const { default: pdfMake, createPdfSync, defineDocument, renderSync } = await import("../src/index.js");

  it("needs initWasm() first, then renders synchronously", async () => {
    const doc = pdfMake.createPdfSync({ content: ["Hello"] });
    expect(() => doc.getBuffer()).toThrow(/await pdfMake\.initWasm\(\)/);

    await pdfMake.initWasm(fs.readFileSync(wasmPath));
    const bytes = pdfMake.createPdfSync({ content: ["Hello"] }).getBuffer();
    expect(Buffer.from(bytes).toString("latin1").startsWith("%PDF-")).toBe(true);
    expect(pdfMake.createPdfSync({ content: ["Hello"] }).getDataUrl()).toMatch(/^data:application\/pdf;base64,JVBERi0/);
    expect(renderSync({ content: ["Hello"] })).toEqual(bytes);
    expect(createPdfSync(defineDocument({ content: ["Hello"] })).getBuffer()).toEqual(bytes);
    // The async API on the same instance gives the same document.
    expect(await pdfMake.createPdf({ content: ["Hello"] }).getBuffer()).toEqual(bytes);
  });
});
