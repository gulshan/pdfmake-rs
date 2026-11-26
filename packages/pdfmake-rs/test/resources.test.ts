import { describe, expect, it } from "vitest";
import { collectResourceUrls, isFetchableUrl, prefetchResources } from "../src/resources.js";
import { UrlResolver } from "../src/urlResolver.js";

describe("collectResourceUrls", () => {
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
      ],
    };
    const fonts = { Remote: { normal: "https://fonts.example.com/a.ttf", bold: "local.ttf" } };
    expect(collectResourceUrls(doc, fonts)).toEqual([
      { url: "https://cdn.example.com/logo.png" },
      { url: "https://api.example.com/img", headers: { Authorization: "Bearer x" } },
      { url: "https://cdn.example.com/photo.jpg" },
      { url: "https://fonts.example.com/a.ttf" },
    ]);
  });

  it("classifies URLs", () => {
    expect(isFetchableUrl("https://x/y.png")).toBe(true);
    expect(isFetchableUrl("custom-proto://asset")).toBe(true);
    expect(isFetchableUrl("data:image/png;base64,AA")).toBe(false);
    expect(isFetchableUrl("logo.png")).toBe(false);
  });
});

describe("prefetchResources", () => {
  it("fetches missing URLs into the sink with bounded concurrency", async () => {
    const resolver = new UrlResolver();
    resolver.setConcurrency(2);
    let active = 0;
    let peak = 0;
    resolver.registerProtocol("test", async (url) => {
      active++;
      peak = Math.max(peak, active);
      await new Promise((r) => setTimeout(r, 5));
      active--;
      return new TextEncoder().encode(url);
    });
    const store = new Map<string, Uint8Array>([["test://cached", new Uint8Array([1])]]);
    const sink = {
      hasVfsFile: (n: string) => store.has(n),
      addVfsFile: (n: string, b: Uint8Array) => void store.set(n, b),
    };
    const requests = ["a", "b", "c", "d", "cached"].map((s) => ({ url: `test://${s}` }));
    await prefetchResources(requests, resolver, sink);
    expect([...store.keys()].sort()).toEqual(["test://a", "test://b", "test://c", "test://cached", "test://d"]);
    expect(store.get("test://cached")).toEqual(new Uint8Array([1]));
    expect(peak).toBe(2);
  });

  it("rejects URLs denied by the access policy", async () => {
    const resolver = new UrlResolver();
    resolver.setAccessPolicy((url) => !url.includes("blocked"));
    resolver.registerProtocol("test", async () => new Uint8Array([1]));
    await expect(resolver.resolve("test://blocked")).rejects.toThrow(/denied/);
    await expect(resolver.resolve("test://ok")).resolves.toEqual(new Uint8Array([1]));
  });
});
