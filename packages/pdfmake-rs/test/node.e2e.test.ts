// End-to-end: Node.js entry (createPdf and createPdfSync) -> wasm-bindgen module -> Rust core.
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

describe.skipIf(!built)("node entry (async)", async () => {
  const { createPdfMake } = await import("../src/node.js");

  it("loads the module on first use and returns Buffers, streams and files", async () => {
    const pdfMake = createPdfMake();
    const doc = pdfMake.createPdf({ content: ["Hello"] });
    const buffer = await doc.getBuffer();
    expect(Buffer.isBuffer(buffer)).toBe(true);
    expect(latin1(buffer).startsWith("%PDF-")).toBe(true);

    const chunks: Buffer[] = [];
    for await (const chunk of await doc.getStream()) chunks.push(chunk as Buffer);
    expect(Buffer.concat(chunks).equals(buffer)).toBe(true);

    const file = path.join(tmp, "out.pdf");
    await doc.write(file);
    expect(fs.readFileSync(file).equals(buffer)).toBe(true);
    expect((await doc.getBlob()).type).toBe("application/pdf");
    expect(await doc.getDataUrl()).toBe(`data:application/pdf;base64,${buffer.toString("base64")}`);
  });

  it("validates arguments synchronously, like pdfmake", () => {
    const pdfMake = createPdfMake();
    expect(() => pdfMake.createPdf(null as never)).toThrow(/Object expected/);
    expect(() => pdfMake.setUrlResourceCaching("yes" as never)).toThrow(/Boolean expected/);
  });

  it("reads local image paths, subject to the local access policy", async () => {
    const pdfMake = createPdfMake();
    const image = path.join(tmp, "dot.png");
    fs.writeFileSync(image, PNG_1X1);
    const doc = { compress: false, content: [{ image, width: 10 }] };

    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(latin1(await pdfMake.createPdf(doc).getBuffer())).toContain("/Subtype /Image");
    await pdfMake.createPdf(doc).getBuffer();
    expect(warn).toHaveBeenCalledTimes(1); // once per instance, not per document
    warn.mockRestore();

    pdfMake.setLocalAccessPolicy((p) => !p.endsWith("dot.png"));
    await expect(pdfMake.createPdf(doc).getBuffer()).rejects.toThrow(/denied by policy/);
    pdfMake.setLocalAccessPolicy(() => true);
    expect(latin1(await pdfMake.createPdf(doc).getBuffer())).toContain("/Subtype /Image");
  });

  it("downloads URLs per document unless URL caching is on", async () => {
    const pdfMake = createPdfMake();
    pdfMake.setUrlAccessPolicy(() => true);
    let fetched = 0;
    pdfMake.registerUrlProtocol("test", async () => {
      fetched++;
      return PNG_1X1;
    });
    const doc = { content: [{ image: "test://dot.png" }, { image: "test://dot.png" }] };
    const render = () => pdfMake.createPdf(doc).getBuffer();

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

  it.skipIf(!fs.existsSync(robotoPath))("accepts font bytes and pdfmake's { data, encoding } VFS entries", async () => {
    const roboto = fs.readFileSync(robotoPath);
    const pdfMake = createPdfMake();
    pdfMake.fonts = { Bytes: { normal: roboto } };
    pdfMake.addVirtualFileSystem({ "r.ttf": { data: roboto.toString("hex"), encoding: "hex" } });
    pdfMake.addFonts({ Named: { normal: "r.ttf" } });
    expect(Object.keys(pdfMake.fonts)).toEqual(["Bytes", "Named"]);

    for (const font of ["Bytes", "Named"]) {
      const pdf = latin1(
        await pdfMake.createPdf({ compress: false, defaultStyle: { font }, content: ["Hi"] }).getBuffer(),
      );
      expect(pdf).toContain("/FontFile2");
      expect(pdf).toMatch(/\/BaseFont \/[A-Z]{6}\+Roboto/);
    }
  });

  it("keeps instances independent", async () => {
    const a = createPdfMake();
    const b = createPdfMake();
    a.addVirtualFileSystem({ "dot.png": new Uint8Array(PNG_1X1) });
    const doc = { content: [{ image: "dot.png" }] };
    await expect(a.createPdf(doc).getBuffer()).resolves.toBeInstanceOf(Buffer);
    await expect(b.createPdf(doc).getBuffer()).rejects.toThrow(/dot\.png/);
  });
});

describe.skipIf(!built)("node entry (createPdfSync)", async () => {
  const { createPdfMake } = await import("../src/node.js");

  it("renders synchronously with a page count", async () => {
    const pdfMake = createPdfMake();
    const twoPages = { content: [{ text: "one", pageBreak: "after" as const }, "two"] };
    const doc = pdfMake.createPdfSync(twoPages);
    const buffer = doc.getBuffer();
    expect(Buffer.isBuffer(buffer)).toBe(true);
    expect(doc.pageCount).toBe(2);
    expect(doc.getBase64()).toBe(buffer.toString("base64"));
    expect(doc.getDataUrl()).toBe(`data:application/pdf;base64,${buffer.toString("base64")}`);
    expect(doc.getBlob().size).toBe(buffer.length);
    expect(pdfMake.renderSync(twoPages).equals(await pdfMake.render(twoPages))).toBe(true);
  });

  it("shares fonts, files and downloaded URLs with createPdf", async () => {
    const pdfMake = createPdfMake();
    pdfMake.addVirtualFileSystem({ "custom.ttf": fs.readFileSync(robotoPath) });
    pdfMake.addFonts({ Custom: { normal: "custom.ttf" } });
    const custom = { compress: false, defaultStyle: { font: "Custom" }, content: ["x"] };
    expect(pdfMake.renderSync(custom).toString("latin1")).toMatch(/\/BaseFont \/[A-Z]{6}\+Roboto/);

    pdfMake.setUrlAccessPolicy(() => true);
    pdfMake.setUrlResourceCaching(true);
    pdfMake.registerUrlProtocol("test", async () => PNG_1X1);
    const remote = { content: [{ image: "test://dot.png" }] };
    expect(() => pdfMake.renderSync(remote)).toThrow(/cannot download URLs/);
    await pdfMake.render(remote);
    expect(pdfMake.createPdfSync(remote).pageCount).toBe(1);
  });

  it("calls document callbacks synchronously", () => {
    const pdfMake = createPdfMake();
    const pages: number[] = [];
    const doc = pdfMake.createPdfSync({
      footer: (page) => {
        pages.push(page);
        return `${page}`;
      },
      content: ["a", { text: "b", pageBreak: "before" }],
    });
    expect(doc.pageCount).toBe(2);
    expect(pages).toEqual([1, 2]);
  });

  it("refuses to download URLs but uses VFS entries named by URL", () => {
    const pdfMake = createPdfMake();
    const doc = { content: [{ image: "https://example.com/dot.png" }] };
    expect(() => pdfMake.createPdfSync(doc).getBuffer()).toThrow(
      /cannot download URLs.*https:\/\/example\.com\/dot\.png/,
    );
    pdfMake.addVirtualFileSystem({ "https://example.com/dot.png": new Uint8Array(PNG_1X1) });
    expect(pdfMake.createPdfSync(doc).pageCount).toBe(1);
  });
});
