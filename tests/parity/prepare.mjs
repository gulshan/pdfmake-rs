// Shared input preparation for run.mjs and bench.mjs: loads fixtures, substitutes "$PNG",
// writes each doc as JSON and copies pdfmake's Roboto fonts (plus fonts.json) for render_json.
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const require = createRequire(import.meta.url);
export const here = path.dirname(fileURLToPath(import.meta.url));
export const repoRoot = path.resolve(here, "../..");
export const work = path.join(here, ".work");

export function reset(dir) {
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
}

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

/** pdfmake's bundled Roboto: `{ normal: <abs path>, bold: ..., ... }`. */
export const roboto = require("pdfmake/fonts/Roboto.js").Roboto;

/** Liberation Sans from pdfjs-dist (SIL OFL 1.1): a TrueType font with a non-zero line gap. */
const liberationDir = path.join(path.dirname(require.resolve("pdfjs-dist/package.json")), "standard_fonts");
export const liberation = Object.fromEntries(
  Object.entries({ normal: "Regular", bold: "Bold", italics: "Italic", bolditalics: "BoldItalic" }).map(
    ([style, file]) => [style, path.join(liberationDir, `LiberationSans-${file}.ttf`)],
  ),
);

/** pdfmake's standard 14 font families (`{ Helvetica: { normal: "Helvetica", ... } }`, ...). */
export const standardFonts = Object.assign(
  {},
  ...["Courier", "Helvetica", "Times", "Symbol", "ZapfDingbats"].map((name) =>
    require(`pdfmake/standard-fonts/${name}.js`),
  ),
);

/**
 * Loads fixtures (optionally filtered by name) plus `extra` docs, writes them to
 * `<workDir>/docs/<name>.json` and the fonts to `<workDir>/fonts`.
 */
export async function prepare({ workDir = work, filter, extra = {} } = {}) {
  const docsDir = path.join(workDir, "docs");
  const fontsDir = path.join(workDir, "fonts");
  [docsDir, fontsDir].forEach(reset);

  const docs = {};
  const fixtureFiles = fs
    .readdirSync(path.join(here, "fixtures"))
    .filter((f) => /\.(json|mjs)$/.test(f))
    .toSorted();
  for (const file of fixtureFiles) {
    const name = file.replace(/\.(json|mjs)$/, "");
    const full = path.join(here, "fixtures", file);
    docs[name] = substitute(
      file.endsWith(".mjs")
        ? (await import(pathToFileURL(full).href)).default
        : JSON.parse(fs.readFileSync(full, "utf8")),
    );
  }
  Object.assign(docs, extra);
  for (const name of Object.keys(docs)) {
    if (filter && !name.includes(filter)) {
      delete docs[name];
      continue;
    }
    fs.writeFileSync(path.join(docsDir, `${name}.json`), JSON.stringify(docs[name]));
  }

  const copyFamily = (family) => {
    const map = {};
    for (const [style, file] of Object.entries(family)) {
      fs.copyFileSync(file, path.join(fontsDir, path.basename(file)));
      map[style] = path.basename(file);
    }
    return map;
  };
  const fontMap = copyFamily(roboto);
  const liberationMap = copyFamily(liberation);
  fs.writeFileSync(
    path.join(fontsDir, "fonts.json"),
    JSON.stringify({ Roboto: fontMap, Liberation: liberationMap, ...standardFonts }),
  );

  return { docs, docsDir, fontsDir, fontMap, liberationMap };
}
