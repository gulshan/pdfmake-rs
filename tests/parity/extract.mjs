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
    pages.push({ width: vp.width, height: vp.height, lines });
  }
  return { pages };
}
