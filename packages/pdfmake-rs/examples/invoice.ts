// An invoice written as a pdfmake document definition, the TypeScript counterpart of
// crates/pdfmake-core/examples/invoice.rs: `node examples/invoice.ts [out.pdf]` (Node.js 23.6+,
// after `pnpm build:wasm && pnpm build`). Type-check with `tsc -p examples`.
import pdfMake from "pdfmake-rs";
import roboto from "pdfmake-rs/fonts/roboto";
import type { Content, TableCell, TDocumentDefinitions } from "pdfmake-rs";

interface Party {
  name: string;
  address: [string, string];
  email: string;
}

interface Item {
  sku: string;
  description: string;
  qty: number;
  unitPrice: number;
}

const money = (x: number): string => x.toFixed(2);

const party = (p: Party): Content => ({
  text: [{ text: `${p.name}\n`, bold: true }, `${p.address.join("\n")}\n${p.email}`],
});

function invoice(items: Item[]): TDocumentDefinitions {
  const from: Party = {
    name: "Example Supplier Inc",
    address: ["1 Main Road", "Shelbyville"],
    email: "billing@supplier.example",
  };
  const to: Party = {
    name: "Example Customer Ltd",
    address: ["12 Harbour Street", "Springfield"],
    email: "ap@customer.example",
  };
  const taxRate = 0.08;
  const subtotal = items.reduce((sum, it) => sum + it.qty * it.unitPrice, 0);
  const tax = subtotal * taxRate;
  const muted = "#646464";

  return {
    pageSize: "A4",
    defaultStyle: { fontSize: 10 },
    footer: (currentPage, pageCount) => ({
      text: `Page ${currentPage} of ${pageCount}`,
      alignment: "center",
      fontSize: 8,
    }),
    content: [
      {
        columns: [
          {
            stack: [
              { text: "INVOICE 2026-071", fontSize: 18, bold: true },
              { text: "Issued 2026-07-17 · Due 2026-08-16", color: muted },
            ],
          },
          { stack: [party(from)], alignment: "right" },
        ],
      },
      { text: "Bill to", bold: true, color: "#8c8c8c", margin: [0, 12, 0, 0] },
      party(to),
      {
        table: {
          headerRows: 1,
          widths: ["auto", "*", "auto", "auto", "auto"],
          columnAlignments: [null, null, "right", "right", "right"],
          body: [
            ["SKU", "Description", "Qty", "Unit", "Amount"].map((h): TableCell => ({ text: h, bold: true })),
            ...items.map((it): TableCell[] => [
              it.sku,
              it.description,
              String(it.qty),
              money(it.unitPrice),
              money(it.qty * it.unitPrice),
            ]),
          ],
        },
        layout: "lightHorizontalLines",
        margin: [0, 12, 0, 0],
      },
      {
        table: {
          widths: ["*", "auto"],
          body: [
            ["Subtotal", money(subtotal)],
            [`Tax ${taxRate * 100}%`, money(tax)],
            [
              { text: "Total", bold: true },
              { text: money(subtotal + tax), bold: true },
            ],
          ],
        },
        layout: "noBorders",
        alignment: "right",
        margin: [0, 8, 0, 8],
      },
      {
        text: "Payment by bank transfer within 30 days. Thank you for your business.",
        color: muted,
      },
    ],
  };
}

pdfMake.addFontContainer(roboto);

const items: Item[] = Array.from({ length: 40 }, (_, i) => ({
  sku: `SKU-${100 + i}`,
  description: `Consulting service, work package ${i + 1} of the project`,
  qty: 1 + (i % 4),
  unitPrice: 19.5 * (i + 1),
}));
const out = process.argv[2] ?? "invoice.pdf";
const pdf = pdfMake.createPdf(invoice(items));
await pdf.write(out);
console.log(`${out}: ${await pdf.getPageCount()} pages, ${(await pdf.getBuffer()).length} bytes`);
