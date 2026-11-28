const lorem =
  "Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. ";
const lines = (n) => Array.from({ length: n }, (_, i) => `Line ${i + 1}: lorem ipsum dolor sit amet.`);

export default {
  content: [
    { text: "Two equal columns", fontSize: 16, bold: true },
    {
      columns: [{ text: lorem.repeat(8), width: "*" }, { text: "ignored", width: "*" }],
      columnGap: 30,
      snakingColumns: true,
    },
    { text: "After the columns, below the lowest one.", margin: [0, 10, 0, 0] },

    { text: "Narrow then wide (text reflows)", fontSize: 16, bold: true, pageBreak: "before" },
    {
      columns: [{ text: lorem.repeat(14), width: 150, fontSize: 10 }, { text: "", width: "*" }],
      columnGap: 20,
      snakingColumns: true,
    },
    "After narrow/wide.",

    { text: "Three columns across pages", fontSize: 16, bold: true, pageBreak: "before" },
    {
      columns: [
        { stack: lines(150), width: "*", fontSize: 9 },
        { text: "", width: "*" },
        { text: "", width: 100 },
      ],
      columnGap: 15,
      snakingColumns: true,
    },
    "After three columns.",

    { text: "List and margins", fontSize: 16, bold: true, pageBreak: "before" },
    {
      columns: [
        {
          stack: [
            { ul: lines(40), margin: [10, 0, 0, 0] },
            { ol: lines(30).map((l) => ({ text: l, margin: [0, 2, 0, 2] })) },
          ],
        },
        { text: "" },
      ],
      columnGap: 20,
      snakingColumns: true,
    },
    "After the list.",
  ],
};
