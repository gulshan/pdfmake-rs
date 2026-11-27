const para = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. ";
const chapter = (n, extra = {}) => [
  { text: `Chapter ${n}`, style: "h1", tocItem: true, pageBreak: n > 1 ? "before" : undefined, ...extra },
  ...Array.from({ length: n % 3 === 0 ? 70 : 8 }, () => para),
  { text: `Section ${n}.1`, style: "h2", tocItem: true, tocMargin: [20, 0, 0, 0], tocStyle: { italics: true } },
  para,
];
export default {
  content: [
    {
      toc: {
        title: { text: "Contents", style: "h1" },
        numberStyle: { bold: true },
        textMargin: [0, 2, 0, 2],
      },
    },
    { toc: { id: "figures", title: { text: "Figures", style: "h2" }, textStyle: "small", sortBy: "title" } },
    { toc: { id: "empty", title: "Hidden empty", hideEmpty: true } },
    { toc: { id: "none", title: "Shown empty title" } },
    ...[1, 2, 3, 4].flatMap((n) => chapter(n)),
    { text: "Zebra figure", tocItem: "figures" },
    { text: ["Inline ", { text: "alpha figure", tocItem: ["figures", "other"], tocNumberStyle: { color: "red" } }, " in a paragraph"] },
    { text: "Listed twice", tocItem: [true, "figures"], id: "twice" },
  ],
  styles: {
    h1: { fontSize: 18, bold: true, margin: [0, 10, 0, 6] },
    h2: { fontSize: 14, bold: true, margin: [0, 8, 0, 4] },
    small: { fontSize: 9 },
  },
};
