import { describe, expect, it } from "vitest";
import { collectResources, collectResourceUrls, isFetchableUrl } from "../src/core/resources.js";
import { createUrlResolver, registerProtocol, resolveUrl, setConcurrency } from "../src/core/urlResolver.js";

describe("collectResources", () => {
  it("finds image nodes, the images dictionary and font URLs", () => {
    const doc = {
      images: {
        logo: "https://cdn.example.com/logo.png",
        secret: { url: "https://api.example.com/img", headers: { Authorization: "Bearer x" } },
        inline: "data:image/png;base64,AAAA",
        local: "vfs-name.png",
      },
      content: [
        { image: "logo" },
        { stack: [{ image: "https://cdn.example.com/photo.jpg" }] },
        { table: { body: [[{ image: "https://cdn.example.com/photo.jpg" }]] } },
        { image: "data:image/png;base64,BBBB" },
        { image: "C:\\images\\a.png" },
      ],
    };
    const fonts = { Remote: { normal: "https://fonts.example.com/a.ttf", bold: "local.ttf" } };
    expect(collectResourceUrls(doc, fonts)).toEqual([
      { url: "https://cdn.example.com/logo.png" },
      { url: "https://api.example.com/img", headers: { Authorization: "Bearer x" } },
      { url: "https://cdn.example.com/photo.jpg" },
      { url: "https://fonts.example.com/a.ttf" },
    ]);
    expect(collectResources(doc, fonts).paths).toEqual(["vfs-name.png", "C:\\images\\a.png", "local.ttf"]);
  });

  it("classifies URLs", () => {
    expect(isFetchableUrl("https://x/y.png")).toBe(true);
    expect(isFetchableUrl("custom-proto://asset")).toBe(true);
    expect(isFetchableUrl("data:image/png;base64,AA")).toBe(false);
    expect(isFetchableUrl("logo.png")).toBe(false);
    expect(isFetchableUrl("C:\\fonts\\a.ttf")).toBe(false);
  });
});

describe("resolveUrl", () => {
  it("limits parallel downloads and shares concurrent requests for one URL", async () => {
    const resolver = createUrlResolver();
    setConcurrency(resolver, 2);
    let active = 0;
    let peak = 0;
    let calls = 0;
    registerProtocol(resolver, "test", async (url) => {
      calls++;
      active++;
      peak = Math.max(peak, active);
      await new Promise((r) => setTimeout(r, 5));
      active--;
      return new TextEncoder().encode(url);
    });
    const urls = ["a", "b", "c", "d", "a"].map((s) => `test://${s}`);
    const results = await Promise.all(urls.map((url) => resolveUrl(resolver, url)));
    expect(new TextDecoder().decode(results[4])).toBe("test://a");
    expect(calls).toBe(4);
    expect(peak).toBe(2);
  });

  it("rejects URLs denied by the access policy", async () => {
    const resolver = createUrlResolver();
    resolver.policy = (url) => !url.includes("blocked");
    registerProtocol(resolver, "test", async () => new Uint8Array([1]));
    await expect(resolveUrl(resolver, "test://blocked")).rejects.toThrow(/denied/);
    await expect(resolveUrl(resolver, "test://ok")).resolves.toEqual(new Uint8Array([1]));
  });
});
