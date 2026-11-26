// Text-line extraction shared by run.mjs and dump.mjs.
import fs from "node:fs";

const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");

/** Returns `{ pages: [{ width, height, lines: [{ text, x, y, xEnd }] }] }` with top-down y. */
export async function extract(file) {
  if (!fs.existsSync(file)) return null;
  const pdf = await pdfjs.getDocument({ data: new Uint8Array(fs.readFileSync(file)), verbosity: 0 }).promise;
  const pages = [];
  for (let p = 1; p <= pdf.numPages; p++) {
    const page = await pdf.getPage(p);
    const vp = page.getViewport({ scale: 1 });
    const content = await page.getTextContent();
    const items = content.items
      .filter((it) => it.str !== undefined && it.str.trim() !== "")
      .map((it) => ({ str: it.str, x: it.transform[4], y: vp.height - it.transform[5], w: it.width }));
    // Group into lines by baseline, then order by x.
    items.sort((a, b) => a.y - b.y || a.x - b.x);
    const lines = [];
    for (const it of items) {
      const line = lines.find((l) => Math.abs(l.y - it.y) < 1 && it.x >= l.xEnd - 1 && it.x - l.xEnd < 30);
      if (line) {
        const gap = it.x - line.xEnd;
        line.text += (gap > 1 && !line.text.endsWith(" ") && !it.str.startsWith(" ") ? " " : "") + it.str;
        line.xEnd = it.x + it.w;
      } else {
        lines.push({ text: it.str, x: it.x, y: it.y, xEnd: it.x + it.w });
      }
    }
    for (const l of lines) l.text = l.text.replace(/\s+/g, " ").trim();
    pages.push({ width: vp.width, height: vp.height, lines, links: await linkAreas(pdf, page) });
  }
  return { pages, destinations: await namedDestinations(pdf) };
}

/**
 * Link annotations as `{ target, rect }`, one per target and line: pdfmake writes one per
 * word, pdfmake-rs one per span, so rectangles with the same target and bottom are merged.
 */
async function linkAreas(pdf, page) {
  const areas = new Map();
  for (const a of await page.getAnnotations()) {
    if (a.subtype !== "Link") continue;
    let target = a.url ?? a.unsafeUrl;
    if (!target && typeof a.dest === "string") target = `#${a.dest}`;
    if (!target && Array.isArray(a.dest)) {
      // pdfmake writes `linkToPage` as a page index, pdfmake-rs as a page reference.
      const index = typeof a.dest[0] === "number" ? a.dest[0] : await pdf.getPageIndex(a.dest[0]);
      target = `page ${index + 1}`;
    }
    const key = `${target} ${a.rect[1].toFixed(1)}`;
    const r = areas.get(key)?.rect ?? [Infinity, Infinity, -Infinity, -Infinity];
    const rect = [
      Math.min(r[0], a.rect[0]),
      Math.min(r[1], a.rect[1]),
      Math.max(r[2], a.rect[2]),
      Math.max(r[3], a.rect[3]),
    ];
    areas.set(key, { target, rect });
  }
  return [...areas.values()];
}

async function namedDestinations(pdf) {
  const out = {};
  for (const [name, d] of Object.entries((await pdf.getDestinations()) ?? {})) {
    out[name] = { page: (await pdf.getPageIndex(d[0])) + 1, x: d[2] ?? 0, y: d[3] ?? 0 };
  }
  return out;
}
