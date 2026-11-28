const cards = (n) =>
  Array.from({ length: n }, (_, i) => ({
    stack: [
      { text: `Card ${i + 1}`, fontSize: 14, bold: true, margin: [0, 0, 0, 5] },
      { text: `Description for card ${i + 1}; the card stays together.`, fontSize: 10 },
    ],
    margin: [0, 0, 0, 10],
    unbreakable: true,
  }));
const body = (n) => [
  [{ text: "Item", bold: true }, { text: "Qty", bold: true }],
  ...Array.from({ length: n }, (_, i) => [`Row ${i + 1}`, String(i * 3)]),
];

export default {
  content: [
    { text: "Unbreakable cards", fontSize: 16, bold: true },
    {
      columns: [{ stack: cards(24) }, { text: "" }, { text: "" }],
      columnGap: 10,
      snakingColumns: true,
    },
    "After the cards.",

    { text: "Table with a repeated header", fontSize: 16, bold: true, pageBreak: "before" },
    {
      columns: [
        { table: { headerRows: 1, widths: ["*", 40], body: body(90) } },
        { text: "" },
      ],
      columnGap: 20,
      snakingColumns: true,
    },
    "After the table.",

    { text: "Table without a header", fontSize: 16, bold: true, pageBreak: "before" },
    {
      columns: [{ table: { widths: ["*", 40], body: body(60) }, layout: "lightHorizontalLines" }, { text: "" }],
      columnGap: 20,
      snakingColumns: true,
    },
    "After the second table.",
  ],
};
