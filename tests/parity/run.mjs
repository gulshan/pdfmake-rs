// Differential parity harness: pdfmake-rs vs pdfmake 0.3.15.
//
// For every fixture in ./fixtures (*.json, or *.mjs exporting a JSON-serializable doc):
//   1. render with pdfmake 0.3.15 (Node) and with the Rust core (examples/render_json)
//   2. extract text lines (pdfjs) and compare page count, line text and positions
//   3. rasterize pages (pdfjs + @napi-rs/canvas) and compare pixels (pixelmatch)
//
// Usage: node run.mjs [--strict] [--no-visual] [fixture-name-filter]
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { extract } from "./extract.mjs";
import { comparePages, renderPages } from "./visual.mjs";

const require = createRequire(import.meta.url);
const here = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(here, "../..");
const work = path.join(here, ".work");
const args = process.argv.slice(2);
const strict = args.includes("--strict");
const filter = args.find((a) => !a.startsWith("--"));

/** Position tolerance in points for a matched line. */
const TOLERANCE = 2;
/** Minimum share of pdfmake lines that must match for a fixture to pass. */
const PASS_RATIO = 0.9;
/** Maximum share of differing pixels on any page. */
const VISUAL_LIMIT = 0.01;
const visual = !args.includes("--no-visual");

function reset(dir) {
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
}

// ---------------------------------------------------------------- prepare inputs
const png = fs.readFileSync(path.join(here, "png-dataurl.txt"), "utf8").trim();
const substitute = (v) =>
  typeof v === "string"
    ? v === "$PNG"
      ? png
      : v
    : Array.isArray(v)
      ? v.map(substitute)
      : v && typeof v === "object"
        ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, substitute(x)]))
        : v;

const docsDir = path.join(work, "docs");
const fontsDir = path.join(work, "fonts");
const jsOut = path.join(work, "js");
const rsOut = path.join(work, "rs");
const diffDir = path.join(work, "diff");
[docsDir, fontsDir, jsOut, rsOut, diffDir].forEach(reset);

const fixtureFiles = fs
  .readdirSync(path.join(here, "fixtures"))
  .filter((f) => /\.(json|mjs)$/.test(f))
  .filter((f) => !filter || f.includes(filter))
  .sort();

const docs = {};
for (const file of fixtureFiles) {
  const name = file.replace(/\.(json|mjs)$/, "");
  const full = path.join(here, "fixtures", file);
  const doc = file.endsWith(".mjs")
    ? (await import(pathToFileURL(full).href)).default
    : JSON.parse(fs.readFileSync(full, "utf8"));
  docs[name] = substitute(doc);
  fs.writeFileSync(path.join(docsDir, `${name}.json`), JSON.stringify(docs[name]));
}

const roboto = require("pdfmake/fonts/Roboto.js").Roboto;
const fontMap = {};
for (const [style, file] of Object.entries(roboto)) {
  fs.copyFileSync(file, path.join(fontsDir, path.basename(file)));
  fontMap[style] = path.basename(file);
}
fs.writeFileSync(path.join(fontsDir, "fonts.json"), JSON.stringify({ Roboto: fontMap }));

// ---------------------------------------------------------------- render
const rs = spawnSync(
  "cargo",
  [
    "run", "--release", "-q", "-p", "pdfmake-core", "--example", "render_json", "--",
    fontsDir, rsOut, ...Object.keys(docs).map((n) => path.join(docsDir, `${n}.json`)),
  ],
  { cwd: repoRoot, encoding: "utf8" }
);
process.stdout.write(rs.stdout ?? "");
if (rs.status !== 0) {
  process.stderr.write(rs.stderr ?? "");
}

const pdfmake = require("pdfmake");
pdfmake.setFonts({ Roboto: roboto });
pdfmake.setUrlAccessPolicy(() => true);
pdfmake.setLocalAccessPolicy(() => true);
for (const [name, doc] of Object.entries(docs)) {
  try {
    const buf = await pdfmake.createPdf(structuredClone(doc)).getBuffer();
    fs.writeFileSync(path.join(jsOut, `${name}.pdf`), buf);
  } catch (e) {
    console.log(`pdfmake error ${name}: ${e.message}`);
  }
}

// ---------------------------------------------------------------- compare
function compare(js, rs) {
  const result = { jsPages: js.pages.length, rsPages: rs.pages.length, total: 0, matched: 0, maxDx: 0, maxDy: 0, issues: [] };
  if (js.pages.length !== rs.pages.length) {
    result.issues.push(`page count: pdfmake ${js.pages.length}, rs ${rs.pages.length}`);
  }
  js.pages.forEach((page, p) => {
    const rp = rs.pages[p];
    if (rp && (Math.abs(rp.width - page.width) > 0.5 || Math.abs(rp.height - page.height) > 0.5)) {
      result.issues.push(`page ${p + 1} size: pdfmake ${page.width}x${page.height}, rs ${rp.width}x${rp.height}`);
    }
    const pool = rp ? [...rp.lines] : [];
    for (const line of page.lines) {
      result.total++;
      let best = -1;
      let bestD = Infinity;
      pool.forEach((c, i) => {
        if (c.text !== line.text) return;
        const d = Math.abs(c.y - line.y) + Math.abs(c.x - line.x);
        if (d < bestD) [best, bestD] = [i, d];
      });
      if (best < 0) {
        result.issues.push(`p${p + 1} missing "${line.text.slice(0, 60)}" @(${line.x.toFixed(1)},${line.y.toFixed(1)})`);
        continue;
      }
      const c = pool.splice(best, 1)[0];
      const dx = Math.abs(c.x - line.x);
      const dy = Math.abs(c.y - line.y);
      result.maxDx = Math.max(result.maxDx, dx);
      result.maxDy = Math.max(result.maxDy, dy);
      if (dx <= TOLERANCE && dy <= TOLERANCE) {
        result.matched++;
      } else {
        result.issues.push(
          `p${p + 1} moved "${line.text.slice(0, 40)}" pdfmake(${line.x.toFixed(1)},${line.y.toFixed(1)}) rs(${c.x.toFixed(1)},${c.y.toFixed(1)})`
        );
      }
    }
    for (const extra of pool) {
      result.issues.push(`p${p + 1} extra "${extra.text.slice(0, 60)}" @(${extra.x.toFixed(1)},${extra.y.toFixed(1)})`);
    }
  });
  result.ratio = result.total ? result.matched / result.total : 1;
  result.pass = result.jsPages === result.rsPages && result.ratio >= PASS_RATIO;
  return result;
}

const report = {};
let failures = 0;
console.log("\nfixture                 pages(js/rs)  lines   match   maxDx  maxDy  pixels  result");
for (const name of Object.keys(docs)) {
  const js = await extract(path.join(jsOut, `${name}.pdf`));
  const rsDoc = await extract(path.join(rsOut, `${name}.pdf`));
  if (!js || !rsDoc) {
    console.log(`${name.padEnd(24)}missing output (${!js ? "pdfmake" : "rs"})`);
    failures++;
    continue;
  }
  const r = compare(js, rsDoc);
  if (visual) {
    const diffs = comparePages(
      await renderPages(path.join(jsOut, `${name}.pdf`)),
      await renderPages(path.join(rsOut, `${name}.pdf`)),
      diffDir,
      name
    );
    r.pixelDiff = diffs;
    r.maxPixelDiff = Math.max(0, ...diffs);
    if (r.maxPixelDiff > VISUAL_LIMIT) {
      r.pass = false;
      r.issues.push(`pixels: worst page differs by ${(r.maxPixelDiff * 100).toFixed(2)}% (see .work/diff)`);
    }
  }
  report[name] = r;
  if (!r.pass) failures++;
  const px = visual ? `${(r.maxPixelDiff * 100).toFixed(2)}%` : "-";
  console.log(
    `${name.padEnd(24)}${`${r.jsPages}/${r.rsPages}`.padEnd(14)}${String(r.total).padEnd(8)}${(r.ratio * 100).toFixed(0).padStart(4)}%  ${r.maxDx.toFixed(1).padStart(6)} ${r.maxDy.toFixed(1).padStart(6)}  ${px.padStart(6)}  ${r.pass ? "PASS" : "FAIL"}`
  );
}
fs.writeFileSync(path.join(work, "report.json"), JSON.stringify(report, null, 2));
console.log(`\n${Object.keys(report).length - failures} / ${Object.keys(docs).length} fixtures at parity (details: .work/report.json)`);
if (strict && failures > 0) process.exit(1);
