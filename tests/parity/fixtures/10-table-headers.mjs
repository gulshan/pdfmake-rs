export default {
  content: [
    { text: "Long table with repeated header", margin: [0, 0, 0, 8] },
    {
      layout: "lightHorizontalLines",
      table: {
        headerRows: 1,
        widths: ["auto", "*", 60],
        body: [
          [{ text: "#", bold: true }, { text: "Item", bold: true }, { text: "Price", bold: true }],
          ...Array.from({ length: 90 }, (_, i) => [String(i + 1), `Item number ${i + 1}`, `${(i * 1.25).toFixed(2)}`]),
        ],
      },
    },
  ],
};
