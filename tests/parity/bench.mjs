// Performance comparison: pdfmake 0.3.15 (Node) vs pdfmake-rs through the TS facade + WASM
// (Node) vs the Rust core natively (examples/render_json --iterations).
//
// Every renderer gets one warm-up render per document, then N timed renders; the table shows
// the median. Fixtures are small, so two large generated documents are added (big-text,
// big-table). Input cloning is outside the timed region; JSON parsing (Rust) and
// serialization (WASM facade) are inside it, since they are part of the real call.
//
// Usage: node bench.mjs [--iterations N] [--budget-ms MS] [name-filter]
//   (requires `pnpm build:wasm && pnpm build` at the repo root)
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { liberation, prepare, repoRoot, roboto, standardFonts, work } from "./prepare.mjs";

const require = createRequire(import.meta.url);
const args = process.argv.slice(2);
const opt = (name, def) => {
  const i = args.indexOf(name);
  return i >= 0 ? Number(args.splice(i, 2)[1]) : def;
};
const iterations = opt("--iterations", 10);
/** Stop timing a document early once a renderer has spent this long on it. */
const budgetMs = opt("--budget-ms", 20000);
const filter = args.find((a) => !a.startsWith("--"));

// ---------------------------------------------------------------- inputs
const { make: makeText } = await import("./fixtures/17-long-text.mjs");
const { make: makeTable } = await import("./fixtures/18-long-table.mjs");
const bigText = makeText(3000);
const bigTable = makeTable(3000);

const benchWork = path.join(work, "bench");
const { docs, docsDir, fontsDir, fontMap, liberationMap } = await prepare({
  workDir: benchWork,
  filter,
  extra: { "big-text": bigText, "big-table": bigTable },
});
const names = Object.keys(docs);
const pageCount = (bytes) =>
  (
    Buffer.from(bytes)
      .toString("latin1")
      .match(/\/Type\s*\/Page(?!s)/g) ?? []
  ).length;
const median = (xs) => xs.toSorted((a, b) => a - b)[Math.floor(xs.length / 2)];
const gc = () => globalThis.gc?.();

async function timeDoc(render, doc) {
  gc();
  const t0 = performance.now();
  const first = await render(structuredClone(doc));
  const firstMs = performance.now() - t0;
  const times = [];
  let spent = 0;
  for (let i = 0; i < iterations && spent < budgetMs; i++) {
    const input = structuredClone(doc);
    const t = performance.now();
    await render(input);
    const ms = performance.now() - t;
    times.push(ms);
    spent += ms;
  }
  return { first: firstMs, median: median(times), runs: times.length, bytes: first.length, pages: pageCount(first) };
}

const results = Object.fromEntries(names.map((n) => [n, {}]));
const cold = {};

// ---------------------------------------------------------------- pdfmake 0.3.15
{
  const t0 = performance.now();
  const pdfmake = require("pdfmake");
  pdfmake.setFonts({ Roboto: roboto, Liberation: liberation, ...standardFonts });
  pdfmake.setUrlAccessPolicy(() => true);
  pdfmake.setLocalAccessPolicy(() => true);
  cold.pdfmake = { load: performance.now() - t0 };
  const render = async (doc) => new Uint8Array(await pdfmake.createPdf(doc).getBuffer());
  for (const name of names) {
    results[name].js = await timeDoc(render, docs[name]);
    process.stdout.write(`pdfmake ${name}: ${results[name].js.median.toFixed(1)} ms\n`);
  }
}

// ---------------------------------------------------------------- pdfmake-rs WASM (TS facade)
{
  const t0 = performance.now();
  const pdfMake = (await import("pdfmake-rs")).default;
  await pdfMake.initWasm();
  const tInit = performance.now();
  const vfs = {};
  for (const file of [...Object.values(fontMap), ...Object.values(liberationMap)])
    vfs[file] = new Uint8Array(fs.readFileSync(path.join(fontsDir, file)));
  pdfMake.addVirtualFileSystem(vfs);
  pdfMake.addFonts({ Roboto: fontMap, Liberation: liberationMap, ...standardFonts });
  cold.wasm = { load: tInit - t0, fonts: performance.now() - tInit };
  const render = (doc) => pdfMake.createPdf(doc).getBuffer();
  for (const name of names) {
    results[name].wasm = await timeDoc(render, docs[name]);
    process.stdout.write(`wasm    ${name}: ${results[name].wasm.median.toFixed(1)} ms\n`);
  }
}

// ---------------------------------------------------------------- pdfmake-rs native
{
  const build = spawnSync("cargo", ["build", "--release", "-q", "-p", "pdfmake-core", "--example", "render_json"], {
    cwd: repoRoot,
    stdio: "inherit",
  });
  if (build.status !== 0) process.exit(1);
  const exe = path.join(
    repoRoot,
    "target",
    "release",
    "examples",
    process.platform === "win32" ? "render_json.exe" : "render_json",
  );
  const run = spawnSync(
    exe,
    [
      "--iterations",
      String(iterations),
      fontsDir,
      path.join(benchWork, "rs"),
      ...names.map((n) => path.join(docsDir, `${n}.json`)),
    ],
    { encoding: "utf8" },
  );
  if (run.status !== 0) {
    process.stderr.write(run.stdout + run.stderr);
    process.exit(1);
  }
  for (const line of run.stdout.trim().split(/\r?\n/)) {
    const m = line.match(/^ok (\S+) pages=(\d+) bytes=(\d+) first=([\d.]+) median=([\d.]+)/);
    if (m && results[m[1]]) {
      results[m[1]].rs = { pages: +m[2], bytes: +m[3], first: +m[4], median: +m[5], runs: iterations };
    }
  }
}

// ---------------------------------------------------------------- report
const f = (ms) => (ms === undefined ? "-" : ms < 10 ? ms.toFixed(2) : ms < 100 ? ms.toFixed(1) : ms.toFixed(0));
const x = (a, b) => (a && b ? `${(a / b).toFixed(1)}x` : "-");
console.log(
  `\nmedian ms per document (${iterations} runs after 1 warm-up; ${process.version}, ${process.platform})\n` +
    "document            pages   pdfmake    wasm   native   wasm vs js  native vs js   KiB js/rs",
);
const sum = { js: 0, wasm: 0, rs: 0 };
for (const name of names) {
  const r = results[name];
  for (const k of Object.keys(sum)) sum[k] += r[k]?.median ?? 0;
  console.log(
    `${name.padEnd(20)}${String(r.js?.pages ?? "-").padStart(5)}${f(r.js?.median).padStart(10)}${f(r.wasm?.median).padStart(8)}` +
      `${f(r.rs?.median).padStart(9)}${x(r.js?.median, r.wasm?.median).padStart(13)}${x(r.js?.median, r.rs?.median).padStart(14)}` +
      `${`${((r.js?.bytes ?? 0) / 1024).toFixed(0)}/${((r.rs?.bytes ?? 0) / 1024).toFixed(0)}`.padStart(12)}`,
  );
}
console.log(
  `${"total".padEnd(25)}${f(sum.js).padStart(10)}${f(sum.wasm).padStart(8)}${f(sum.rs).padStart(9)}` +
    `${x(sum.js, sum.wasm).padStart(13)}${x(sum.js, sum.rs).padStart(14)}`,
);
console.log(
  `\ncold start: pdfmake require ${f(cold.pdfmake.load)} ms; wasm import+compile+instantiate ${f(cold.wasm.load)} ms, ` +
    `font registration ${f(cold.wasm.fonts)} ms`,
);
console.log(
  `first render (incl. JIT/font parsing): ` +
    names
      .map((n) => `${n} ${f(results[n].js?.first)}/${f(results[n].wasm?.first)}/${f(results[n].rs?.first)}`)
      .slice(0, 3)
      .join(", ") +
    " ... (js/wasm/native ms; full data in .work/bench/results.json)",
);
fs.writeFileSync(path.join(benchWork, "results.json"), JSON.stringify({ iterations, cold, results }, null, 2));
