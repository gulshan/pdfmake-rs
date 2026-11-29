// End-to-end: the pdfmake-compatible browser API (pdfmake-rs/compat) -> wasm-bindgen module -> Rust
// core, run in Node.js.
// Requires `pnpm build:wasm` (skipped when src/wasm is not built).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { beforeAll, describe, expect, it } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(here, "..", "src", "wasm", "pdfmake_wasm_bg.wasm");
const built = fs.existsSync(wasmPath) && fs.existsSync(path.join(here, "..", "src", "wasm", "pdfmake_wasm.js"));

// 1x1 RGBA PNG
const PNG_1X1 = Uint8Array.from(
  atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="),
  (c) => c.charCodeAt(0),
);

const latin1 = (bytes: Uint8Array) => Buffer.from(bytes).toString("latin1");
/** Text shown with `TJ` in single-byte (standard 14) fonts, one line per operator. */
const shownText = (pdf: string) =>
  [...pdf.matchAll(/\[(.*?)\] TJ/g)]
    .map((m) => [...m[1].matchAll(/<([0-9A-F]+)>/g)].map((h) => Buffer.from(h[1], "hex").toString("latin1")).join(""))
    .join("\n");
const pageCount = (pdf: string) => (pdf.match(/\/Type \/Page(?!s)/g) ?? []).length;

describe.skipIf(!built)("browser compat entry (pdfmake API)", () => {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  let pdfMake: any;

  beforeAll(async () => {
    pdfMake = (await import("../src/compat.js")).default;
    await (await import("../src/index.js")).initWasm(fs.readFileSync(wasmPath));
  });

  it("renders a document with header/footer callbacks and progress", async () => {
    const headerCalls: Array<[number, number]> = [];
    const progress: number[] = [];
    const doc = {
      compress: false,
      header: (page: number, count: number) => {
        headerCalls.push([page, count]);
        return { text: `Page ${page} of ${count}`, alignment: "right" };
      },
      footer: { text: "static footer" },
      content: Array.from({ length: 80 }, (_, i) => `Line ${i + 1}`),
    };
    const out = pdfMake.createPdf(doc, { progressCallback: (p: number) => progress.push(p) });
    const pdf = latin1(await out.getBuffer());
    expect(pdf.startsWith("%PDF-")).toBe(true);
    expect(pageCount(pdf)).toBe(2);
    expect(headerCalls).toEqual([
      [1, 2],
      [2, 2],
    ]);
    expect(shownText(pdf)).toContain("Page 2 of 2");
    expect(shownText(pdf)).toContain("static footer");
    expect(progress.at(-1)).toBe(1);
    expect(await out.getDataUrl()).toMatch(/^data:application\/pdf;base64,JVBERi0/);
  });

  it("evaluates registered and inline table layout callbacks", async () => {
    const fillCalls: Array<[number, number]> = [];
    pdfMake.addTableLayouts({
      zebra: {
        fillColor: (row: number, _node: unknown, col: number) => {
          fillCalls.push([row, col]);
          return row % 2 === 0 ? "#ff0000" : null;
        },
        hLineWidth: (i: number, node: { table: { body: unknown[] } }) =>
          i === 0 || i === node.table.body.length ? 2 : 0,
        vLineWidth: () => 0,
      },
    });
    const doc = {
      compress: false,
      content: [
        {
          layout: "zebra",
          table: {
            body: [
              ["a", "b"],
              ["c", "d"],
              ["e", "f"],
            ],
          },
        },
      ],
    };
    const pdf = latin1(await pdfMake.createPdf(doc).getBuffer());
    expect(fillCalls).toContainEqual([0, 1]);
    expect(fillCalls).toContainEqual([2, 0]);
    expect(pdf).toContain("1 0 0 rg"); // red fill
    expect(pdf).toContain("2 w"); // 2pt outer lines
  });

  it("paints pattern fills, also from table layout callbacks", async () => {
    const doc = {
      compress: false,
      patterns: {
        stripes: { boundingBox: [1, 1, 4, 4], xStep: 3, yStep: 3, pattern: "1 w 0 1 m 4 5 l s" },
      },
      content: [
        { text: "bg", background: ["stripes", "red"] },
        {
          table: { body: [["a", { text: "b", overlayPattern: ["stripes", "blue"], overlayOpacity: 0.5 }]] },
          layout: {
            fillColor: (_row: number, _node: unknown, col: number) => (col === 0 ? ["stripes", "lime"] : null),
          },
        },
      ],
    } as never;
    const pdf = latin1(await pdfMake.createPdf(doc).getBuffer());
    expect(pdf.match(/\/PatternType 1/g)).toHaveLength(1);
    expect(pdf).toContain("1 0 0 /Tp1 scn"); // text background
    expect(pdf).toContain("0 1 0 /Tp1 scn"); // layout callback
    expect(pdf).toContain("0 0 1 /Tp1 scn"); // overlay
  });

  it("applies pageBreakBefore (pdfmake 0.3 node queries)", async () => {
    const doc = {
      compress: false,
      content: ["intro", { text: "Chapter", headlineLevel: 1 }, "body"],
      pageBreakBefore: (node: { headlineLevel?: number }, queries: { getPreviousNodesOnPage(): unknown[] }) =>
        node.headlineLevel === 1 && queries.getPreviousNodesOnPage().length > 0,
    };
    const pdf = latin1(await pdfMake.createPdf(doc).getBuffer());
    expect(pageCount(pdf)).toBe(2);
  });

  it("prefetches images through registered URL protocols", async () => {
    let fetched = 0;
    pdfMake.registerUrlProtocol("test", async () => {
      fetched++;
      return PNG_1X1;
    });
    const doc = {
      compress: false,
      images: { logo: "test://assets/logo.png" },
      content: [
        { image: "logo", width: 20 },
        { image: "test://assets/logo.png", width: 30 },
      ],
    };
    const pdf = latin1(await pdfMake.createPdf(doc).getBuffer());
    expect(fetched).toBe(1);
    expect(pdf).toContain("/Subtype /Image");
  });

  it("produces encrypted output and surfaces Rust errors as rejections", async () => {
    const enc = latin1(await pdfMake.createPdf({ userPassword: "pw", content: ["secret"] }).getBuffer());
    expect(enc).toContain("/Encrypt");
    await expect(pdfMake.createPdf({ content: [{ image: "missing.png" }] }).getBuffer()).rejects.toThrow(
      /missing\.png/,
    );
  });
});
