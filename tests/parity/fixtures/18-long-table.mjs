// A long table with auto/star columns, wrapping cells and a repeated header (also used by
// bench.mjs with a larger row count).
const lorem = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor";

export function make(rows) {
  return {
    content: [
      {
        table: {
          headerRows: 1,
          widths: ["auto", "*", "*", 60, "auto"],
          body: [
            ["#", "Name", "Description", "Amount", "Status"].map((t) => ({ text: t, bold: true })),
            ...Array.from({ length: rows }, (_, i) => [
              String(i + 1),
              `Item ${i + 1}`,
              lorem.slice(0, 30 + (i % 5) * 10),
              { text: (i * 13.37).toFixed(2), alignment: "right" },
              i % 4 === 0 ? { text: "overdue", color: "red" } : "ok",
            ]),
          ],
        },
        layout: "lightHorizontalLines",
      },
    ],
  };
}

export default make(300);
