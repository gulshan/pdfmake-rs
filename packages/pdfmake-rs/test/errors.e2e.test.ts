// End-to-end: PdfError codes and invalid documents. Requires `pnpm build:wasm`.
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
  const { PdfError } = node;

  it("gives engine errors a code and keeps their messages", async () => {
    const pdfMake = node.createPdfEngine();
    const missing = await caught(() => pdfMake.render({ content: [{ image: "missing.png" }] }));
    expect(missing).toBeInstanceOf(PdfError);
    expect(missing).toMatchObject({ name: "PdfError", code: "FILE_NOT_FOUND" });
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
    const pdfMake = node.createPdfEngine();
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

    pdfMake.dispose();
    expect((await caught(() => pdfMake.render({ content: ["x"] }))).code).toBe("DISPOSED");
  });

  it("rejects invalid documents with the path of the property, before any download", async () => {
    const download = vi.fn<() => Promise<Uint8Array>>(async () => new Uint8Array());
    const pdfMake = node.createPdfEngine();
    pdfMake.setUrlAccessPolicy(() => true);
    pdfMake.registerUrlProtocol("test", download);
    const invalid = async (doc: unknown) =>
      (await caught(() => pdfMake.render(doc as never))) as InstanceType<typeof PdfError>;

    const typo = await invalid({
      content: [{ image: "test://a.png" }, { table: { body: [[{ text: "x", overlayPatern: ["p", "red"] }]] } }],
    });
    expect(typo).toBeInstanceOf(PdfError);
    expect(typo).toMatchObject({
      code: "INVALID_DOCUMENT",
      path: "content[1].table.body[0][0].overlayPatern",
    });
    expect(typo.message).toBe(
      "invalid document definition: content[1].table.body[0][0].overlayPatern: unknown field `overlayPatern`",
    );
    expect(download).not.toHaveBeenCalled();

    expect(await invalid({ content: [{ text: "a", stack: [] }] })).toMatchObject({
      path: "content[0]",
      message: expect.stringContaining("a node has one content property, found `stack`, `text`"),
    });
    expect(await invalid({ content: [{ text: "a", decoration: "wavy" }] })).toMatchObject({
      path: "content[0].decoration",
    });
    expect(await invalid({ patternz: {}, content: [] })).toMatchObject({
      path: "patternz",
    });

    await expect(pdfMake.render({ content: [{ text: "ok", bold: true }] })).resolves.toBeInstanceOf(Uint8Array);
  });
});
