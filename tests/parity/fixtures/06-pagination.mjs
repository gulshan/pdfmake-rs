const para = (i) => `Paragraph ${i}: the quick brown fox jumps over the lazy dog while the page fills up with enough text to force pagination across several pages.`;
export default {
  pageSize: "LETTER",
  pageMargins: [50, 60, 50, 60],
  content: [
    "First page start",
    { text: "Forced break before", pageBreak: "before" },
    { text: "Break after this", pageBreak: "after" },
    "Third page",
    ...Array.from({ length: 60 }, (_, i) => para(i + 1)),
  ],
};
