export default {
  content: [
    ...Array.from({ length: 40 }, (_, i) => `Filler line ${i + 1}`),
    { unbreakable: true, stack: Array.from({ length: 12 }, (_, i) => `Unbreakable line ${i + 1}`) },
    { stack: ["Stack a", "Stack b", { text: "Stack c with margin", margin: [10, 5, 0, 5] }] },
  ],
};
