// End-to-end: the browser entry (pdfmake-rs), run in Node.js. Requires `pnpm build:wasm`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(here, "..", "src", "wasm", "pdfmake_wasm_bg.wasm");
const built = fs.existsSync(wasmPath) && fs.existsSync(path.join(here, "..", "src", "wasm", "pdfmake_wasm.js"));

describe.skipIf(!built)("browser entry", async () => {
  const { default: engine, createPdf, defineDocument, initWasm, render } = await import("../src/index.js");
  await initWasm(fs.readFileSync(wasmPath));

  it("resolves with the rendered PDF, whose methods are synchronous", async () => {
    const doc = await engine.createPdf({ content: [{ text: "one", pageBreak: "after" }, "two"] });
    expect(doc.pageCount).toBe(2);
    const bytes = doc.getBuffer();
    expect(Buffer.from(bytes).toString("latin1").startsWith("%PDF-")).toBe(true);
    expect(doc.getDataUrl()).toMatch(/^data:application\/pdf;base64,JVBERi0/);
    expect(doc.getBlob()).toMatchObject({ type: "application/pdf", size: bytes.length });

    const reader = doc.getStream().getReader();
    const first = await reader.read();
    expect(first.value).toEqual(bytes);
    expect((await reader.read()).done).toBe(true);
  });

  it("has named exports for the default engine", async () => {
    const hello = defineDocument({ content: ["Hello"] });
    const bytes = (await createPdf(hello)).getBuffer();
    expect(await render(hello)).toEqual(bytes);
    expect(await engine.render(hello)).toEqual(bytes);
  });

  it("renders the print variant with openActionAsPrint", async () => {
    const pdf = (await createPdf({ compress: false, content: ["x"] }, { openActionAsPrint: true })).getBuffer();
    expect(Buffer.from(pdf).toString("latin1")).toMatch(/\/OpenAction/);
  });
});
