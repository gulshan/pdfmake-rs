// End-to-end: browser sync entry, run in Node.js. Requires `pnpm build:wasm`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(here, "..", "src", "wasm", "pdfmake_wasm_bg.wasm");
const built = fs.existsSync(wasmPath) && fs.existsSync(path.join(here, "..", "src", "wasm", "pdfmake_wasm.js"));

describe.skipIf(!built)("browser sync entry", async () => {
  const { default: pdfMake } = await import("../src/sync.js");

  it("needs the module loaded first, then renders synchronously", () => {
    const doc = pdfMake.createPdf({ content: ["Hello"] });
    expect(() => doc.getBuffer()).toThrow(/initWasm/);

    pdfMake.initWasmSync(fs.readFileSync(wasmPath));
    const bytes = pdfMake.createPdf({ content: ["Hello"] }).getBuffer();
    expect(Buffer.from(bytes).toString("latin1").startsWith("%PDF-")).toBe(true);
    expect(pdfMake.createPdf({ content: ["Hello"] }).getDataUrl()).toMatch(/^data:application\/pdf;base64,JVBERi0/);
  });
});
