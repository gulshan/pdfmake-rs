// End-to-end: render helpers, page counts, AbortSignal, dispose and the default font.
// Requires `pnpm build:wasm` (skipped when src/wasm is not built).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmDir = path.join(here, "..", "src", "wasm");
const built =
  fs.existsSync(path.join(wasmDir, "pdfmake_wasm_bg.wasm")) && fs.existsSync(path.join(wasmDir, "pdfmake_wasm.js"));

const PNG_1X1 = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);
const twoPages = { content: [{ text: "one", pageBreak: "after" as const }, "two"] };
const tick = () => new Promise((resolve) => setTimeout(resolve, 10));

describe.skipIf(!built)("api extras", async () => {
  const node = await import("../src/node.js");
  const sync = await import("../src/node-sync.js");

  it("renders in one call and reports page counts", async () => {
    const pdfMake = node.createPdfMake();
    const bytes = await pdfMake.render(twoPages);
    expect(Buffer.isBuffer(bytes) && bytes.toString("latin1", 0, 5)).toBe("%PDF-");
    expect(await pdfMake.createPdf(twoPages).getPageCount()).toBe(2);
    expect((await node.render(twoPages)).equals(bytes)).toBe(true);

    expect(sync.createPdfMake().renderSync(twoPages).equals(bytes)).toBe(true);
    expect(sync.renderSync(twoPages).equals(bytes)).toBe(true);
  });

  it("cancels documents with an AbortSignal, keeping downloads other documents share", async () => {
    const pdfMake = node.createPdfMake();
    pdfMake.setUrlAccessPolicy(() => true);
    let cancelledDownloads = 0;
    let finish = () => {};
    pdfMake.registerUrlProtocol(
      "test",
      (_url, _headers, _validate, signal) =>
        new Promise((resolve, reject) => {
          finish = () => resolve(PNG_1X1);
          signal?.addEventListener("abort", () => {
            cancelledDownloads++;
            reject(signal.reason);
          });
        }),
    );
    const doc = { content: [{ image: "test://dot.png" }] };

    const controller = new AbortController();
    const cancelled = pdfMake.render(doc, { signal: controller.signal });
    const other = pdfMake.render(doc);
    await tick();
    controller.abort(new Error("cancelled"));
    await expect(cancelled).rejects.toThrow("cancelled");
    expect(cancelledDownloads).toBe(0); // the other document still waits for it
    finish();
    await expect(other).resolves.toBeInstanceOf(Buffer);

    const alone = new AbortController();
    const single = pdfMake.render(doc, { signal: alone.signal });
    await tick();
    alone.abort(new Error("stop"));
    await expect(single).rejects.toThrow("stop");
    expect(cancelledDownloads).toBe(1);

    await expect(pdfMake.render(doc, { signal: AbortSignal.abort(new Error("early")) })).rejects.toThrow("early");
    expect(() => sync.createPdfMake().renderSync(twoPages, { signal: AbortSignal.abort(new Error("sync")) })).toThrow(
      "sync",
    );
  });

  it("frees an instance with dispose() or `using`", async () => {
    const pdfMake = node.createPdfMake();
    await pdfMake.render(twoPages);
    pdfMake.dispose();
    await expect(pdfMake.render(twoPages)).rejects.toThrow(/disposed/);

    let escaped: ReturnType<typeof sync.createPdfMake> | undefined;
    {
      using scoped = sync.createPdfMake();
      expect(scoped.renderSync(twoPages).length).toBeGreaterThan(0);
      escaped = scoped;
    }
    expect(() => escaped?.renderSync(twoPages)).toThrow(/disposed/);
  });

  it("aligns table columns with the columnAlignments extension", () => {
    const table = (columnAlignments: unknown, body: unknown[][]) => ({
      content: [{ table: { headerRows: 1, widths: ["*", 60], ...(columnAlignments ? { columnAlignments } : {}), body } }],
    });
    const withColumns = table(
      [null, "right"],
      [
        [{ text: "Item", bold: true }, { text: "Qty", bold: true }],
        ["a", "1"],
        ["b", { text: "22", alignment: "center" }],
      ],
    );
    const perCell = table(undefined, [
      [{ text: "Item", bold: true }, { text: "Qty", bold: true, alignment: "right" }],
      ["a", { text: "1", alignment: "right" }],
      ["b", { text: "22", alignment: "center" }],
    ]);
    // A known property: strict mode accepts it.
    const bytes = sync.renderSync(withColumns as never, { strict: true });
    expect(bytes.equals(sync.renderSync(perCell as never))).toBe(true);
    expect(bytes.equals(sync.renderSync(table(undefined, withColumns.content[0].table.body) as never))).toBe(false);
  });

  it("calls table line style callbacks and renders their dashes", () => {
    const calls: Array<[string, number, number]> = [];
    const doc = (layout?: object) => ({
      content: [{ table: { body: [["a", "b"], ["c", "d"]] }, ...(layout ? { layout } : {}) }],
    });
    const dashed = sync.renderSync(
      doc({
        hLineStyle: (i: number, node: { table: { body: unknown[] } }) => {
          calls.push(["h", i, node.table.body.length]);
          return i === 1 ? { dash: { length: 4, space: 2 } } : null;
        },
        vLineStyle: (i: number) => {
          calls.push(["v", i, 0]);
          return undefined;
        },
      }) as never,
      { strict: true },
    );
    expect(calls.filter((c) => c[0] === "h").map((c) => c[1])).toEqual([0, 1, 2]);
    expect(calls.filter((c) => c[0] === "h").every((c) => c[2] === 2)).toBe(true);
    expect(calls.filter((c) => c[0] === "v").map((c) => c[1])).toEqual([0, 1, 2]);
    const solid = sync.renderSync(doc() as never);
    expect(dashed.equals(solid)).toBe(false);
    expect(sync.renderSync(doc({ hLineStyle: () => null }) as never).equals(solid)).toBe(true);
  });

  it("renders watermarks, sup/sub, noWrap, decoration styles and table alignment", () => {
    const doc = {
      watermark: { text: "DRAFT", opacity: 0.2 },
      content: [
        { text: ["x", { text: "2", sup: true }, " H", { text: "2", sub: true }, "O"] },
        { text: "dashed", decoration: "underline", decorationStyle: "dashed", decorationColor: "red" },
        { text: "no wrap", noWrap: true, wordBreak: "break-all", preserveTrailingSpaces: true },
        { tableAlignment: "center", table: { body: [[{ text: "c", verticalAlignment: "middle" }]] } },
      ],
    };
    // Supported properties: strict mode accepts them.
    const bytes = sync.renderSync(doc as never, { strict: true });
    const { watermark: _, ...unmarked } = doc;
    expect(bytes.equals(sync.renderSync(unmarked as never))).toBe(false);
  });

  it("renders tables of contents and page references", () => {
    const doc = (target: string) => ({
      content: [
        { toc: { title: { text: "Contents", style: ["h", { italics: true }] }, numberStyle: { bold: true } } },
        { text: ["Chapter one is on page ", { pageReference: target }] },
        { text: "Chapter one", tocItem: true, id: "one", pageBreak: "before" },
      ],
      styles: { h: { fontSize: 18 } },
    });
    // Supported properties (including mixed style arrays): strict mode accepts them.
    expect(sync.renderSync(doc("one") as never, { strict: true }).length).toBeGreaterThan(0);
    expect(() => sync.renderSync(doc("missing") as never)).toThrow(/Page reference id not found: missing/);
  });

  it("renders QR codes", () => {
    const doc = (qr: object) => ({ content: [{ qr: "https://example.com", ...qr }] });
    const plain = sync.renderSync(doc({}) as never, { strict: true });
    const styled = sync.renderSync(
      doc({ fit: 120, eccLevel: "H", foreground: "#1a237e", background: "#e8eaf6", padding: 2 }) as never,
      { strict: true },
    );
    expect(styled.equals(plain)).toBe(false);
    expect(() => sync.renderSync(doc({ mode: "numeric" }) as never)).toThrow(/QR code: invalid data format/);
  });

  it("uses the first registered family when Roboto is not registered", () => {
    const baseFont = (fonts: Parameters<ReturnType<typeof sync.createPdfMake>["setFonts"]>[0]) => {
      const pdfMake = sync.createPdfMake();
      pdfMake.setFonts(fonts);
      return Buffer.from(pdfMake.renderSync({ compress: false, content: ["x"] }))
        .toString("latin1")
        .match(/\/BaseFont \/([\w-]+)/)?.[1];
    };
    expect(baseFont({ Times: { normal: "Times-Roman" }, Courier: { normal: "Courier" } })).toBe("Times-Roman");
    expect(baseFont({ Courier: { normal: "Courier" }, Times: { normal: "Times-Roman" } })).toBe("Courier");
  });
});
