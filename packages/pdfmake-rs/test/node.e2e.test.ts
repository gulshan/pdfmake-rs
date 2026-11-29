// End-to-end: Node.js entries (pdfmake-rs and pdfmake-rs/compat) -> wasm-bindgen module -> Rust core.
// Requires `pnpm build:wasm` (skipped when src/wasm is not built).
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it, vi } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmDir = path.join(here, "..", "src", "wasm");
const built =
  fs.existsSync(path.join(wasmDir, "pdfmake_wasm_bg.wasm")) && fs.existsSync(path.join(wasmDir, "pdfmake_wasm.js"));
// Any TTF works; pdfmake's Roboto is installed for the parity tests.
const robotoPath = path.join(
  here,
  "..",
  "..",
  "..",
  "tests",
  "parity",
  "node_modules",
  "pdfmake",
  "fonts",
  "Roboto",
  "Roboto-Regular.ttf",
);

const PNG_1X1 = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);
const latin1 = (bytes: Uint8Array) => Buffer.from(bytes).toString("latin1");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "pdfmake-rs-"));
afterAll(() => fs.rmSync(tmp, { recursive: true, force: true }));

describe.skipIf(!built)("node entry", async () => {
  const { createPdfEngine } = await import("../src/node.js");
  const twoPages = { content: [{ text: "one", pageBreak: "after" as const }, "two"] };

  it("loads the module on first use, resolves with the rendered PDF", async () => {
    const pdfMake = createPdfEngine();
    const doc = await pdfMake.createPdf(twoPages);
    expect(doc.pageCount).toBe(2);
    const buffer = doc.getBuffer();
    expect(Buffer.isBuffer(buffer)).toBe(true);
    expect(latin1(buffer).startsWith("%PDF-")).toBe(true);
    expect(doc.getBase64()).toBe(buffer.toString("base64"));
    expect(doc.getDataUrl()).toBe(`data:application/pdf;base64,${buffer.toString("base64")}`);
    expect(doc.getBlob()).toMatchObject({ type: "application/pdf", size: buffer.length });

    const chunks: Buffer[] = [];
    for await (const chunk of doc.getStream()) chunks.push(chunk as Buffer);
    expect(Buffer.concat(chunks).equals(buffer)).toBe(true);

    const file = path.join(tmp, "out.pdf");
    await doc.write(file);
    expect(fs.readFileSync(file).equals(buffer)).toBe(true);
    expect((await pdfMake.render(twoPages)).equals(buffer)).toBe(true);
  });

  it("rejects invalid documents, throws on invalid settings", async () => {
    const pdfMake = createPdfEngine();
    await expect(pdfMake.createPdf(null as never)).rejects.toThrow(/Object expected/);
    expect(() => pdfMake.setUrlResourceCaching("yes" as never)).toThrow(/Boolean expected/);
  });

  it("calls document callbacks before createPdf resolves", async () => {
    const pages: number[] = [];
    const doc = createPdfEngine().createPdf({
      footer: (page) => {
        pages.push(page);
        return `${page}`;
      },
      content: ["a", { text: "b", pageBreak: "before" }],
    });
    expect((await doc).pageCount).toBe(2);
    expect(pages).toEqual([1, 2]);
  });

  it("reads local image paths, subject to the local access policy", async () => {
    const pdfMake = createPdfEngine();
    const image = path.join(tmp, "dot.png");
    fs.writeFileSync(image, PNG_1X1);
    const doc = { compress: false, content: [{ image, width: 10 }] };

    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(latin1(await pdfMake.render(doc))).toContain("/Subtype /Image");
    await pdfMake.render(doc);
    expect(warn).toHaveBeenCalledTimes(1); // once per instance, not per document
    warn.mockRestore();

    pdfMake.setLocalAccessPolicy((p) => !p.endsWith("dot.png"));
    await expect(pdfMake.render(doc)).rejects.toThrow(/denied by policy/);
    pdfMake.setLocalAccessPolicy(() => true);
    expect(latin1(await pdfMake.render(doc))).toContain("/Subtype /Image");
  });

  it("downloads URLs per document unless URL caching is on", async () => {
    const pdfMake = createPdfEngine();
    pdfMake.setUrlAccessPolicy(() => true);
    let fetched = 0;
    pdfMake.registerUrlProtocol("test", async () => {
      fetched++;
      return PNG_1X1;
    });
    const doc = { content: [{ image: "test://dot.png" }, { image: "test://dot.png" }] };
    const render = () => pdfMake.render(doc);

    await Promise.all([render(), render()]);
    expect(fetched).toBe(1); // concurrent documents share the download
    await render();
    expect(fetched).toBe(2); // pdfmake default: no caching between documents

    pdfMake.setUrlResourceCaching(true);
    await render();
    await render();
    expect(fetched).toBe(3);
    pdfMake.clearUrlResourceCache();
    await render();
    expect(fetched).toBe(4);
  });

  it("uses VFS entries named by URL instead of downloading", async () => {
    const pdfMake = createPdfEngine();
    pdfMake.setUrlAccessPolicy(() => false);
    pdfMake.addVirtualFileSystem({ "https://example.com/dot.png": new Uint8Array(PNG_1X1) });
    expect((await pdfMake.createPdf({ content: [{ image: "https://example.com/dot.png" }] })).pageCount).toBe(1);
  });

  it.skipIf(!fs.existsSync(robotoPath))("accepts font bytes and pdfmake's { data, encoding } VFS entries", async () => {
    const roboto = fs.readFileSync(robotoPath);
    const pdfMake = createPdfEngine();
    pdfMake.fonts = { Bytes: { normal: roboto } };
    pdfMake.addVirtualFileSystem({ "r.ttf": { data: roboto.toString("hex"), encoding: "hex" } });
    pdfMake.addFonts({ Named: { normal: "r.ttf" } });
    expect(Object.keys(pdfMake.fonts)).toEqual(["Bytes", "Named"]);

    for (const font of ["Bytes", "Named"]) {
      const pdf = latin1(await pdfMake.render({ compress: false, defaultStyle: { font }, content: ["Hi"] }));
      expect(pdf).toContain("/FontFile2");
      expect(pdf).toMatch(/\/BaseFont \/[A-Z]{6}\+Roboto/);
    }
  });

  it("keeps instances independent", async () => {
    const a = createPdfEngine();
    const b = createPdfEngine();
    a.addVirtualFileSystem({ "dot.png": new Uint8Array(PNG_1X1) });
    const doc = { content: [{ image: "dot.png" }] };
    await expect(a.render(doc)).resolves.toBeInstanceOf(Buffer);
    await expect(b.render(doc)).rejects.toThrow(/dot\.png/);
  });
});

describe.skipIf(!built)("node compat entry (pdfmake API)", async () => {
  const { default: pdfMake } = await import("../src/compat-node.js");
  const { default: engine } = await import("../src/node.js");

  it("returns documents at once, generated on first use, with promise methods", async () => {
    let calls = 0;
    const doc = pdfMake.createPdf({
      header: () => {
        calls++;
        return "";
      },
      content: ["Hello"],
    });
    expect(calls).toBe(0);
    const buffer = await doc.getBuffer();
    expect(Buffer.isBuffer(buffer) && latin1(buffer).startsWith("%PDF-")).toBe(true);
    expect(await doc.getBase64()).toBe(buffer.toString("base64"));
    expect(calls).toBe(1); // generated once

    const file = path.join(tmp, "compat.pdf");
    await doc.write(file);
    expect(fs.readFileSync(file).equals(buffer)).toBe(true);
    expect(() => pdfMake.createPdf(null as never)).toThrow(/Object expected/); // synchronously, like pdfmake
  });

  it("shares the settings of the default engine", async () => {
    pdfMake.addVirtualFileSystem({ "compat-dot.png": new Uint8Array(PNG_1X1) });
    const doc = { content: [{ image: "compat-dot.png" }] };
    await expect(engine.render(doc)).resolves.toBeInstanceOf(Buffer);
    expect(pdfMake.vfs).toBe(engine.vfs);
    pdfMake.fonts = { Courier: { normal: "Courier" } };
    expect(engine.fonts).toEqual({ Courier: { normal: "Courier" } });
  });
});
