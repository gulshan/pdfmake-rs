// Prints extracted text lines of one page for both renderers side by side.
// Usage: node dump.mjs <fixture-name> [page=1] [maxLines=40]
import path from "node:path";
import { fileURLToPath } from "node:url";
import { extract } from "./extract.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const [name, pageArg = "1", maxArg = "40"] = process.argv.slice(2);
const p = Number(pageArg) - 1;
const js = (await extract(path.join(here, ".work/js", `${name}.pdf`)))?.pages[p]?.lines ?? [];
const rs = (await extract(path.join(here, ".work/rs", `${name}.pdf`)))?.pages[p]?.lines ?? [];
const fmt = (l) =>
  l
    ? `${l.x.toFixed(1).padStart(6)},${l.y.toFixed(1).padStart(6)}-${l.xEnd.toFixed(1).padStart(6)} ${JSON.stringify(l.text).slice(0, 52)}`
    : "";
for (let i = 0; i < Math.min(Number(maxArg), Math.max(js.length, rs.length)); i++) {
  console.log(`${fmt(js[i]).padEnd(78)}| ${fmt(rs[i])}`);
}
