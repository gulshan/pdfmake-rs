import { describe, expect, it } from "vitest";
import { decodeVirtualFile } from "../src/core/vfs.js";

describe("decodeVirtualFile", () => {
  it("decodes pdfmake's VFS value forms", () => {
    const bytes = Uint8Array.from([0x41, 0x42, 0xff]);
    expect(decodeVirtualFile("QUL/")).toEqual(bytes);
    expect(decodeVirtualFile(bytes)).toBe(bytes);
    expect(decodeVirtualFile({ data: "QUL/" })).toEqual(bytes);
    expect(decodeVirtualFile({ data: "4142ff", encoding: "hex" })).toEqual(bytes);
    expect(decodeVirtualFile({ data: "ABÿ", encoding: "latin1" })).toEqual(bytes);
    expect(decodeVirtualFile({ data: "é", encoding: "utf8" })).toEqual(Uint8Array.from([0xc3, 0xa9]));
    expect(decodeVirtualFile({ data: bytes, encoding: "base64" })).toBe(bytes);
    expect(() => decodeVirtualFile({ data: "x", encoding: "ucs2" })).toThrow(/ucs2/);
  });
});
