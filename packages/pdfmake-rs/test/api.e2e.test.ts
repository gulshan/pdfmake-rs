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

  it("renders in one call and reports page counts", async () => {
    const pdfMake = node.createPdfEngine();
    const bytes = await pdfMake.render(twoPages);
    expect(Buffer.isBuffer(bytes) && bytes.toString("latin1", 0, 5)).toBe("%PDF-");
    const pdf = await pdfMake.createPdf(twoPages);
    expect(pdf.pageCount).toBe(2);
    expect(pdf.getBuffer().equals(bytes)).toBe(true);
    expect((await node.render(twoPages)).equals(bytes)).toBe(true);
    expect((await node.createPdf(twoPages)).getBuffer().equals(bytes)).toBe(true);
  });

  it("returns arguments unchanged from the define* helpers", async () => {
    const layout = { hLineWidth: () => 2 };
    const styles = { title: { bold: true } };
    const content = ["a"];
    expect(node.defineDocument(twoPages)).toBe(twoPages);
    expect(node.defineContent(content)).toBe(content);
    expect(node.defineTableLayout(layout)).toBe(layout);
    expect(node.defineStyles(styles)).toBe(styles);
  });

  it("cancels documents with an AbortSignal, keeping downloads other documents share", async () => {
    const pdfMake = node.createPdfEngine();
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
  });

  it("frees an instance with dispose() or `using`", async () => {
    const pdfMake = node.createPdfEngine();
    await pdfMake.render(twoPages);
    pdfMake.dispose();
    await expect(pdfMake.render(twoPages)).rejects.toThrow(/disposed/);

    let escaped: ReturnType<typeof node.createPdfEngine> | undefined;
    {
      using scoped = node.createPdfEngine();
      expect((await scoped.render(twoPages)).length).toBeGreaterThan(0);
      escaped = scoped;
    }
    await expect(Promise.resolve(escaped?.render(twoPages))).rejects.toThrow(/disposed/);
  });

  it("aligns table columns with the columnAlignments extension", async () => {
    const table = (columnAlignments: unknown, body: unknown[][]) => ({
      content: [
        { table: { headerRows: 1, widths: ["*", 60], ...(columnAlignments ? { columnAlignments } : {}), body } },
      ],
    });
    const withColumns = table(
      [null, "right"],
      [
        [
          { text: "Item", bold: true },
          { text: "Qty", bold: true },
        ],
        ["a", "1"],
        ["b", { text: "22", alignment: "center" }],
      ],
    );
    const perCell = table(undefined, [
      [
        { text: "Item", bold: true },
        { text: "Qty", bold: true, alignment: "right" },
      ],
      ["a", { text: "1", alignment: "right" }],
      ["b", { text: "22", alignment: "center" }],
    ]);
    // A known property: strict mode accepts it.
    const bytes = await node.render(withColumns as never, { strict: true });
    expect(bytes.equals(await node.render(perCell as never))).toBe(true);
    expect(bytes.equals(await node.render(table(undefined, withColumns.content[0].table.body) as never))).toBe(false);
  });

  it("calls table line style callbacks and renders their dashes", async () => {
    const calls: Array<[string, number, number]> = [];
    const doc = (layout?: object) => ({
      content: [
        {
          table: {
            body: [
              ["a", "b"],
              ["c", "d"],
            ],
          },
          ...(layout ? { layout } : {}),
        },
      ],
    });
    const dashed = await node.render(
      doc({
        hLineStyle: (i: number, table: { table: { body: unknown[] } }) => {
          calls.push(["h", i, table.table.body.length]);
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
    const solid = await node.render(doc() as never);
    expect(dashed.equals(solid)).toBe(false);
    expect((await node.render(doc({ hLineStyle: () => null }) as never)).equals(solid)).toBe(true);
  });

  it("renders watermarks, sup/sub, noWrap, decoration styles and table alignment", async () => {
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
    const bytes = await node.render(doc as never, { strict: true });
    const { watermark: _, ...unmarked } = doc;
    expect(bytes.equals(await node.render(unmarked as never))).toBe(false);
  });

  it("renders tables of contents and page references", async () => {
    const doc = (target: string) => ({
      content: [
        { toc: { title: { text: "Contents", style: ["h", { italics: true }] }, numberStyle: { bold: true } } },
        { text: ["Chapter one is on page ", { pageReference: target }] },
        { text: "Chapter one", tocItem: true, id: "one", pageBreak: "before" },
      ],
      styles: { h: { fontSize: 18 } },
    });
    // Supported properties (including mixed style arrays): strict mode accepts them.
    expect((await node.render(doc("one") as never, { strict: true })).length).toBeGreaterThan(0);
    await expect(node.render(doc("missing") as never)).rejects.toThrow(/Page reference id not found: missing/);
  });

  it("renders QR codes", async () => {
    const doc = (qr: object) => ({ content: [{ qr: "https://example.com", ...qr }] });
    const plain = await node.render(doc({}) as never, { strict: true });
    const styled = await node.render(
      doc({ fit: 120, eccLevel: "H", foreground: "#1a237e", background: "#e8eaf6", padding: 2 }) as never,
      { strict: true },
    );
    expect(styled.equals(plain)).toBe(false);
    await expect(node.render(doc({ mode: "numeric" }) as never)).rejects.toThrow(/QR code: invalid data format/);
  });

  it("writes info dates and document settings", async () => {
    const pdfMake = node.createPdfEngine();
    const out = Buffer.from(
      await pdfMake.render(
        {
          version: "1.4",
          language: "de-DE",
          tagged: true,
          info: { title: "T", creationDate: new Date(Date.UTC(2026, 0, 2, 3, 4, 5)) },
          compress: false,
          content: [{ text: "x", fontFeatures: ["smcp"] }],
        },
        { strict: true },
      ),
    ).toString("latin1");
    expect(out.startsWith("%PDF-1.4")).toBe(true);
    expect(out).toContain("/CreationDate (D:20260102030405Z)");
    expect(out).toContain("<xmp:CreateDate>2026-01-02T03:04:05Z</xmp:CreateDate>");
    expect(out).toContain("/Lang (de-DE)");
    expect(out).toContain("/StructTreeRoot");
  });

  it("embeds files and attachments from bytes, data URLs and the VFS", async () => {
    const text = (bytes: Uint8Array) => Buffer.from(bytes).toString("latin1");
    const csv = new TextEncoder().encode("a,b\n1,2\n");
    const pdfMake = node.createPdfEngine();
    pdfMake.addVirtualFileSystem({ "notes.txt": btoa("Embedded notes") });
    const doc = {
      files: {
        "notes.txt": { src: "notes.txt", description: "Plain notes" },
        "data.csv": { src: csv, type: "text/csv" },
        "buffer.bin": { src: csv.buffer },
        "json.bin": { src: { type: "Buffer", data: [104, 105] } },
      },
      attachments: { report: { src: "data:text/csv;base64,YSxiCjEsMgo=", name: "report.csv" } },
      content: [{ attachment: "report", icon: "Paperclip" }, "text"],
    };
    // Supported properties: strict mode accepts them.
    const out = text(await pdfMake.render(doc as never, { strict: true }));
    expect(out.match(/\/Type \/Filespec/g)?.length).toBe(5);
    expect(out).toContain("/EmbeddedFiles");
    expect(out).toContain("/Subtype /FileAttachment");
    expect(out).toContain("/Subtype /text#2Fcsv");
    await expect(pdfMake.render({ content: [{ attachment: "missing" }] } as never)).rejects.toThrow(
      /No attachment: missing/,
    );
  });

  it("uses the first registered family when Roboto is not registered", async () => {
    const baseFont = async (fonts: Parameters<ReturnType<typeof node.createPdfEngine>["setFonts"]>[0]) => {
      const pdfMake = node.createPdfEngine();
      pdfMake.setFonts(fonts);
      return Buffer.from(await pdfMake.render({ compress: false, content: ["x"] }))
        .toString("latin1")
        .match(/\/BaseFont \/([\w-]+)/)?.[1];
    };
    expect(await baseFont({ Times: { normal: "Times-Roman" }, Courier: { normal: "Courier" } })).toBe("Times-Roman");
    expect(await baseFont({ Courier: { normal: "Courier" }, Times: { normal: "Times-Roman" } })).toBe("Courier");
  });
});
