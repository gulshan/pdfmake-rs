// Copies the wasm-bindgen output next to the compiled JS (tsc does not copy .js/.wasm).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const pkgRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const from = path.join(pkgRoot, "src", "wasm");
const to = path.join(pkgRoot, "dist", "wasm");
fs.mkdirSync(to, { recursive: true });
for (const f of fs.readdirSync(from)) {
  if (/\.(js|wasm|d\.ts)$/.test(f)) fs.copyFileSync(path.join(from, f), path.join(to, f));
}
console.log(`copied wasm artifacts to ${path.relative(pkgRoot, to)}`);
