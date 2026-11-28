// End-to-end: PdfMakeError codes and the `strict` option. Requires `pnpm build:wasm`.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";

const here = path.dirname(fileURLToPath(import.meta.url));
const wasmDir = path.join(here, "..", "src", "wasm");
const built =
  fs.existsSync(path.join(wasmDir, "pdfmake_wasm_bg.wasm")) && fs.existsSync(path.join(wasmDir, "pdfmake_wasm.js"));

/** Runs `fn` and returns what it threw (or rejected with). */
async function caught(fn: () => unknown): Promise<any> {
  try {
    await fn();
  } catch (error) {
    return error;
  }
  throw new Error("expected an error");
}

describe.skipIf(!built)("errors", async () => {
  const node = await import("../src/node.js");
  const sync = await import("../src/node-sync.js");
  const { PdfMakeError } = node;

  it("gives engine errors a code and keeps their messages", async () => {
    const pdfMake = node.createPdfMake();
    const missing = await caught(() => pdfMake.render({ content: [{ image: "missing.png" }] }));
    expect(missing).toBeInstanceOf(PdfMakeError);
    expect(missing).toMatchObject({ name: "PdfMakeError", code: "FILE_NOT_FOUND" });
    expect(missing.message).toMatch(/missing\.png/);

    const tall = { stack: Array.from({ length: 100 }, (_, i) => `line ${i}`), unbreakable: true };
    const overflow = await caught(() => pdfMake.render({ content: [tall], unbreakableOverflow: "error" } as never));
    expect(overflow.code).toBe("UNBREAKABLE_OVERFLOW");

    pdfMake.setFonts({ Body: { normal: "body.ttf" } });
    expect((await caught(() => pdfMake.render({ content: ["x"], defaultStyle: { font: "Missing" } }))).code).toBe(
      "FONT_NOT_FOUND",
    );
    expect((await caught(() => pdfMake.render({ content: ["x"] }))).code).toBe("FILE_NOT_FOUND");
  });

  it("reports what a document callback threw as the cause", async () => {
    const failure = new TypeError("header failed");
    const error = await caught(() =>
      node.render({
        header: () => {
          throw failure;
        },
        content: ["x"],
      }),
    );
    expect(error).toMatchObject({ code: "CALLBACK_ERROR", message: "A document callback threw: header failed" });
    expect(error.cause).toBe(failure);
  });

  it("codes errors raised by the JavaScript layer", async () => {
    const pdfMake = node.createPdfMake();
    expect((await caught(() => pdfMake.createPdf(null as never))).code).toBe("INVALID_ARGUMENT");
    expect((await caught(() => pdfMake.addVirtualFileSystem({ a: { data: "x", encoding: "ucs2" } }))).code).toBe(
      "INVALID_ARGUMENT",
    );

    pdfMake.setUrlAccessPolicy(() => false);
    expect((await caught(() => pdfMake.render({ content: [{ image: "https://example.com/a.png" }] }))).code).toBe(
      "URL_ACCESS_DENIED",
    );
    const offline = new Error("offline");
    pdfMake.setUrlAccessPolicy(() => true);
    pdfMake.registerUrlProtocol("test", async () => {
      throw offline;
    });
    const download = await caught(() => pdfMake.render({ content: [{ image: "test://a.png" }] }));
    expect(download).toMatchObject({ code: "DOWNLOAD_FAILED", cause: offline });

    const image = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "pdfmake-rs-")), "a.png");
    fs.writeFileSync(image, "png");
    pdfMake.setLocalAccessPolicy(() => false);
    expect((await caught(() => pdfMake.render({ content: [{ image }] }))).code).toBe("LOCAL_ACCESS_DENIED");

    expect((await caught(() => sync.renderSync({ content: [{ image: "https://example.com/a.png" }] }))).code).toBe(
      "SYNC_DOWNLOAD",
    );
    pdfMake.dispose();
    expect((await caught(() => pdfMake.render({ content: ["x"] }))).code).toBe("DISPOSED");
  });

  it("rejects or warns about ignored properties with the strict option", async () => {
    const doc = {
      patterns: {},
      content: [
        { table: { body: [[{ text: "x", overlayPattern: ["p", "red"] }]] } },
        { text: "a", colour: "red" },
      ],
    } as never;
    const error = await caught(() => node.render(doc, { strict: true }));
    expect(error.code).toBe("UNKNOWN_PROPERTIES");
    expect(error.properties).toEqual([
      {
        path: "content[0].table.body[0][0].overlayPattern",
        property: "overlayPattern",
        kind: "unsupported",
      },
      { path: "content[1].colour", property: "colour", kind: "unknown" },
      { path: "patterns", property: "patterns", kind: "unsupported" },
    ]);

    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(sync.renderSync(doc, { strict: "warn" }).length).toBeGreaterThan(0);
    expect(warn).toHaveBeenCalledWith(expect.stringContaining("content[1].colour (unknown)"));
    warn.mockRestore();

    // Documents using supported features only pass, and strict is off by default.
    await expect(node.render({ content: [{ text: "ok", bold: true }] }, { strict: true })).resolves.toBeInstanceOf(
      Buffer,
    );
    await expect(node.render(doc)).resolves.toBeInstanceOf(Buffer);
  });
});
