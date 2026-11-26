// Builds the WebAssembly module: cargo (release, wasm32) -> wasm-bindgen (--target web)
// -> wasm-opt -Oz, then reports raw / optimized / gzip / brotli sizes.
//
// Usage: node scripts/build-wasm.mjs [--no-svg] [--no-opt] [--out-dir <dir>]
//
// Requires `wasm-bindgen-cli` matching the `wasm-bindgen` crate version
// (`cargo install wasm-bindgen-cli --version <x.y.z>`); `wasm-opt` comes from the
// `binaryen` dev dependency.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

const here = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(here, "..");
const repoRoot = path.resolve(pkgRoot, "../..");
const args = process.argv.slice(2);
const noSvg = args.includes("--no-svg");
const noOpt = args.includes("--no-opt");
const outIdx = args.indexOf("--out-dir");
const outDir = outIdx >= 0 ? path.resolve(args[outIdx + 1]) : path.join(pkgRoot, "src", "wasm");

function run(cmd, cmdArgs, cwd = repoRoot) {
  console.log(`> ${cmd} ${cmdArgs.join(" ")}`);
  const r = spawnSync(cmd, cmdArgs, { cwd, stdio: "inherit" });
  if (r.status !== 0) {
    throw new Error(`${cmd} failed with exit code ${r.status ?? r.error?.message}`);
  }
}

const kib = (n) => `${(n / 1024).toFixed(1)} KiB`;

run("cargo", [
  "build",
  "--release",
  "--target",
  "wasm32-unknown-unknown",
  "-p",
  "pdfmake-wasm",
  ...(noSvg ? ["--no-default-features"] : []),
]);
const rawWasm = path.join(repoRoot, "target", "wasm32-unknown-unknown", "release", "pdfmake_wasm.wasm");

fs.mkdirSync(outDir, { recursive: true });
run("wasm-bindgen", [rawWasm, "--target", "web", "--out-dir", outDir, "--out-name", "pdfmake_wasm"]);
const bgWasm = path.join(outDir, "pdfmake_wasm_bg.wasm");
const bindgenSize = fs.statSync(bgWasm).size;

if (!noOpt) {
  // binaryen's bin/wasm-opt is a Node script; run it with the current Node binary.
  const wasmOpt = path.join(pkgRoot, "node_modules", "binaryen", "bin", "wasm-opt");
  const features = [
    "--enable-bulk-memory",
    "--enable-mutable-globals",
    "--enable-nontrapping-float-to-int",
    "--enable-sign-ext",
    "--enable-reference-types",
    "--enable-multivalue",
  ];
  const r = spawnSync(
    process.execPath,
    [wasmOpt, "-Oz", "--strip-debug", "--strip-producers", ...features, bgWasm, "-o", bgWasm],
    { stdio: "inherit" },
  );
  if (r.status !== 0) throw new Error("wasm-opt failed");
}

const final = fs.readFileSync(bgWasm);
const sizes = {
  features: noSvg ? "no svg" : "svg",
  rawCargo: fs.statSync(rawWasm).size,
  wasmBindgen: bindgenSize,
  optimized: final.length,
  gzip: zlib.gzipSync(final, { level: 9 }).length,
  brotli: zlib.brotliCompressSync(final, { params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11 } }).length,
};
console.log(
  `\nwasm size (${sizes.features}): cargo ${kib(sizes.rawCargo)}, wasm-bindgen ${kib(sizes.wasmBindgen)}, ` +
    `wasm-opt ${kib(sizes.optimized)}, gzip ${kib(sizes.gzip)}, brotli ${kib(sizes.brotli)}`,
);
fs.writeFileSync(path.join(outDir, "size-report.json"), JSON.stringify(sizes, null, 2));
