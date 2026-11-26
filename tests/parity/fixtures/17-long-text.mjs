// Long wrapped paragraphs with mixed inline styles and alignments (also used by bench.mjs
// with a larger count).
const lorem =
  "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut " +
  "labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco " +
  "laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit.";

export function make(paragraphs) {
  return {
    footer: { text: "footer", alignment: "center", fontSize: 8 },
    content: Array.from({ length: paragraphs }, (_, i) =>
      i % 50 === 0
        ? { text: `Chapter ${i / 50 + 1}`, fontSize: 16, bold: true, margin: [0, 10, 0, 6] }
        : {
            text: [
              lorem.slice(0, 120 + (i % 7) * 10),
              { text: " bold part ", bold: true },
              { text: "italic tail.", italics: true },
            ],
            alignment: ["left", "right", "center"][i % 3],
            margin: [0, 0, 0, 4],
          }
    ),
  };
}

export default make(300);
