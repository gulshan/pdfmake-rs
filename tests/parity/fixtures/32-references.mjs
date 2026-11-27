const filler = (n) => Array.from({ length: n }, (_, i) => `Filler line ${i + 1}`);
export default {
  content: [
    { text: ["The target is on page ", { pageReference: "target" }, " and is called “", { textReference: "target" }, "”."] },
    { text: ["Centered: page ", { pageReference: "nested" }], alignment: "center" },
    { pageReference: "target", alignment: "right", fontSize: 20 },
    { table: { widths: ["*", "auto"], body: [["In a table", { pageReference: "later" }]] } },
    ...filler(60),
    { text: "The Target Heading", id: "target", fontSize: 16, bold: true },
    ...filler(70),
    { text: ["Paragraph whose ", { text: "nested part", id: "nested" }, " has an id."] },
    ...filler(120),
    { text: "Later", id: "later" },
  ],
};
