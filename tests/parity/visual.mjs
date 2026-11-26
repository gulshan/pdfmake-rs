// Page rasterization (pdfjs + @napi-rs/canvas) and pixel comparison (pixelmatch).
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { createCanvas } from "@napi-rs/canvas";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";

const require = createRequire(import.meta.url);
const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
const standardFontDataUrl =
  path.join(path.dirname(require.resolve("pdfjs-dist/package.json")), "standard_fonts").replace(/\\/g, "/") + "/";

/** Renders every page of `file` to RGBA buffers. */
export async function renderPages(file, scale = 1.5) {
  const pdf = await pdfjs.getDocument({
    data: new Uint8Array(fs.readFileSync(file)),
    verbosity: 0,
    standardFontDataUrl,
  }).promise;
  const pages = [];
  for (let p = 1; p <= pdf.numPages; p++) {
    const page = await pdf.getPage(p);
    const vp = page.getViewport({ scale });
    const width = Math.ceil(vp.width);
    const height = Math.ceil(vp.height);
    const canvas = createCanvas(width, height);
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, width, height);
    await page.render({ canvas, canvasContext: ctx, viewport: vp }).promise;
    pages.push({ width, height, data: ctx.getImageData(0, 0, width, height).data });
  }
  return pages;
}

/**
 * Compares two rendered documents page by page. Returns the share of differing pixels per
 * page (anti-aliasing differences are ignored) and writes diff images for differing pages.
 */
export function comparePages(a, b, diffDir, name) {
  const results = [];
  const n = Math.max(a.length, b.length);
  for (let i = 0; i < n; i++) {
    const pa = a[i];
    const pb = b[i];
    if (!pa || !pb || pa.width !== pb.width || pa.height !== pb.height) {
      results.push(1);
      continue;
    }
    const diff = new PNG({ width: pa.width, height: pa.height });
    const count = pixelmatch(pa.data, pb.data, diff.data, pa.width, pa.height, { threshold: 0.1 });
    const ratio = count / (pa.width * pa.height);
    results.push(ratio);
    if (count > 0 && diffDir) {
      fs.mkdirSync(diffDir, { recursive: true });
      fs.writeFileSync(path.join(diffDir, `${name}-p${i + 1}.png`), PNG.sync.write(diff));
    }
  }
  return results;
}
