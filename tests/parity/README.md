# Parity harness (pdfmake-rs vs pdfmake 0.3.15)

Differential tests that render every fixture with **pdfmake 0.3.15** (Node) and with the
Rust core (`crates/pdfmake-core/examples/render_json.rs`), using the same Roboto fonts, then:

1. **Text layout**: extracts text lines with pdfjs and compares page count, line text and
   positions (tolerance 2 pt; a fixture passes when ≥ 90 % of lines match).
2. **Pixels**: rasterizes every page (pdfjs + `@napi-rs/canvas`, scale 1.5) and compares
   with pixelmatch (fails above 1 % differing pixels; anti-aliasing is ignored).
3. **Links**: compares link annotations (target and rectangle, merged per target and line,
   since pdfmake writes one per word) and named destinations, with the same tolerance.

```powershell
npm install
node run.mjs              # all fixtures
node run.mjs --strict     # exit code 1 on any failure
node run.mjs 10-table     # filter by name
node run.mjs --no-visual  # text comparison only
node dump.mjs 06-pagination 3   # side-by-side lines of page 3
```

Outputs go to `.work/` (`js/`, `rs/` PDFs, `diff/` PNGs, `report.json`).

## Benchmark

`bench.mjs` times pdfmake 0.3.15, the `pdfmake-rs` npm package (WASM; needs
`pnpm build:wasm && pnpm build` at the repo root) and the Rust core natively, on every
fixture plus two large generated documents (`big-text`, `big-table`). Median of N runs after one
warm-up; results in `.work/bench/results.json`.

```powershell
pnpm bench                                  # 10 runs per document
node --expose-gc bench.mjs --iterations 3 big
```

## Standard font metrics

`gen-standard-fonts.mjs` regenerates `crates/pdfmake-core/src/standard_fonts/data.rs` (widths,
kerning and WinAnsi mapping of the 14 standard fonts) from the pdfkit that pdfmake uses, so the
standard fonts measure exactly like pdfmake's.

## Fixtures

`fixtures/*.json` are document definitions; `fixtures/*.mjs` export one (for generated
content). The string `"$PNG"` is replaced with the data URL in `png-dataurl.txt`. Fixtures must
be JSON-serializable: callbacks (header functions, layout functions, `pageBreakBefore`) are
covered by the end-to-end tests in `packages/pdfmake-rs/test/*.e2e.test.ts`.
