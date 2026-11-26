import http from "node:http";
import type { AddressInfo } from "node:net";
import { describe, expect, it } from "vitest";
import { collectResources, collectResourceUrls, isFetchableUrl } from "../src/core/resources.js";
import { createUrlResolver, fetchUrl, registerProtocol, resolveUrl, setConcurrency } from "../src/core/urlResolver.js";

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
  it("limits parallel downloads", async () => {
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
    const urls = ["a", "b", "c", "d", "e"].map((s) => `test://${s}`);
    const results = await Promise.all(urls.map((url) => resolveUrl(resolver, url)));
    expect(new TextDecoder().decode(results[4])).toBe("test://e");
    expect(calls).toBe(5);
    expect(peak).toBe(2);
  });

  it("stops waiting for a slot when the signal aborts", async () => {
    const resolver = createUrlResolver();
    setConcurrency(resolver, 1);
    let release = () => {};
    registerProtocol(resolver, "test", (url) =>
      url.endsWith("slow")
        ? new Promise((r) => (release = () => r(new Uint8Array([1]))))
        : Promise.resolve(new Uint8Array([2])),
    );
    const slow = resolveUrl(resolver, "test://slow");
    const controller = new AbortController();
    const queued = resolveUrl(resolver, "test://queued", undefined, controller.signal);
    controller.abort(new Error("stop"));
    release();
    await expect(slow).resolves.toEqual(new Uint8Array([1]));
    await expect(queued).rejects.toThrow("stop");
  });

  it("rejects URLs denied by the access policy", async () => {
    const resolver = createUrlResolver();
    resolver.policy = (url) => !url.includes("blocked");
    registerProtocol(resolver, "test", async () => new Uint8Array([1]));
    await expect(resolveUrl(resolver, "test://blocked")).rejects.toThrow(/denied/);
    await expect(resolveUrl(resolver, "test://ok")).resolves.toEqual(new Uint8Array([1]));
  });

  it("checks the final URL a protocol handler reports", async () => {
    const resolver = createUrlResolver();
    resolver.policy = async (url) => !url.includes("internal");
    registerProtocol(resolver, "test", async (url) => ({
      buffer: new Uint8Array([7]),
      url: url.replace("public", "internal"),
    }));
    await expect(resolveUrl(resolver, "test://public")).rejects.toMatchObject({ code: "URL_ACCESS_DENIED" });
    await expect(resolveUrl(resolver, "test://other")).resolves.toEqual(new Uint8Array([7]));
  });

  it("gives handlers a validator that throws synchronously for a synchronous policy", async () => {
    const resolver = createUrlResolver();
    resolver.policy = (url) => !url.includes("internal");
    let reached = false;
    registerProtocol(resolver, "test", async (url, _headers, validate) => {
      validate("test://internal"); // pdfmake-style handlers do not await it
      reached = true;
      return { buffer: new Uint8Array([1]), url };
    });
    await expect(resolveUrl(resolver, "test://a")).rejects.toMatchObject({ code: "URL_ACCESS_DENIED" });
    expect(reached).toBe(false);
  });

  it("rejects handler results without bytes", async () => {
    const resolver = createUrlResolver();
    registerProtocol(resolver, "test", async () => ({ url: "test://x" }) as never);
    await expect(resolveUrl(resolver, "test://x")).rejects.toMatchObject({ code: "DOWNLOAD_FAILED" });
  });
});

describe("fetchUrl redirects", () => {
  /** Local server: `/to/<path>` redirects to `/<path>`; `/loop` redirects to itself. */
  async function withServer(run: (base: string, hits: string[]) => Promise<void>) {
    const hits: string[] = [];
    const server = http.createServer((req, res) => {
      hits.push(req.url ?? "");
      if (req.url?.startsWith("/to/")) {
        res.writeHead(302, { location: req.url.slice(3) }).end();
      } else if (req.url === "/loop") {
        res.writeHead(302, { location: "/loop" }).end();
      } else {
        res.end(req.url);
      }
    });
    await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
    const { port } = server.address() as AddressInfo;
    try {
      await run(`http://127.0.0.1:${port}`, hits);
    } finally {
      server.closeAllConnections();
      await new Promise((r) => server.close(r));
    }
  }

  it("checks the access policy before following each redirect", async () => {
    await withServer(async (base, hits) => {
      const resolver = createUrlResolver();
      resolver.policy = (url) => new URL(url).pathname !== "/secret";
      await expect(resolveUrl(resolver, `${base}/to/secret`)).rejects.toMatchObject({ code: "URL_ACCESS_DENIED" });
      expect(hits).toEqual(["/to/secret"]);

      const bytes = await resolveUrl(resolver, `${base}/to/public`);
      expect(new TextDecoder().decode(bytes)).toBe("/public");
    });
  });

  it("reports the final URL and gives up on redirect loops", async () => {
    await withServer(async (base) => {
      await expect(fetchUrl(`${base}/to/to/page`)).resolves.toMatchObject({ url: `${base}/page` });
      await expect(fetchUrl(`${base}/loop`)).rejects.toThrow(/too many redirects/);
    });
  });
});
