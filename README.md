# pdfmake-rs

A Rust port of [pdfmake](https://github.com/bpampuch/pdfmake): the same document definitions
(checked strictly: unknown properties are errors), with the layout engine and PDF writer in
Rust. Use it from JavaScript (compiled to WebAssembly, for browsers and Node.js) or natively
from Rust.

## Repository layout

| Path                  | What                                                                                            |
| --------------------- | ----------------------------------------------------------------------------------------------- |
| `crates/pdfmake-core` | The engine: document model, layout, PDF output, Rust builder API                                |
| `crates/pdfmake-wasm` | WebAssembly bindings                                                                            |
| `packages/pdfmake-rs` | The npm package; pdfmake's API in `pdfmake-rs/compat` ([README](packages/pdfmake-rs/README.md)) |
| `tests/parity`        | Tests that compare output with pdfmake ([README](tests/parity/README.md))                       |

## Usage

JavaScript:

```js
import { createPdf } from "pdfmake-rs";

const pdf = await createPdf({ content: ["Hello"] }); // loads, downloads and renders
await pdf.write("hello.pdf"); // Node.js; pdf.download("hello.pdf") in a browser
```

Rust:

```rust
use pdfmake_core::build::*;
use pdfmake_core::PdfMake;

let doc = DocumentDefinition::new().content(nodes![text("Hello").bold()]);
let pdf = PdfMake::new().render(&doc)?;
```

Code written for pdfmake can import `pdfmake-rs/compat` instead, which has pdfmake's API.

Fuller examples, the same invoice in both: [`invoice.ts`](packages/pdfmake-rs/examples/invoice.ts)
(TypeScript) and [`invoice.rs`](crates/pdfmake-core/examples/invoice.rs) (Rust).

## Building

Requires Rust 1.88+, the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` (matching the
`wasm-bindgen` crate version), Node.js and pnpm.

```sh
pnpm install
pnpm build:wasm    # Rust -> WebAssembly
pnpm build         # TypeScript package
pnpm test          # package tests
cargo test         # Rust tests
pnpm parity        # compare with pdfmake
pnpm check:package # after build: publint and attw check the published files and exports
```

## License

[MIT](LICENSE)
