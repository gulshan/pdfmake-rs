export default {
  "pageMargins": [40, 60, 40, 60],
  "header": [
    { "text": "Header in the flow", "margin": [40, 20, 40, 0] },
    { "text": "Header at (400, 25)", "absolutePosition": { "x": 400, "y": 25 }, "color": "gray" }
  ],
  "footer": { "text": "Footer moved by (300, 10)", "relativePosition": { "x": 300, "y": 10 } },
  "background": {
    "canvas": [{ "type": "rect", "x": 0, "y": 0, "w": 30, "h": 842, "color": "#eeeeee" }],
    "absolutePosition": { "x": 0, "y": 0 }
  },
  "content": [
    "Flow paragraph one: positioned nodes take no space, so the next paragraph follows this one directly.",
    { "text": "Absolute at (300, 200)", "absolutePosition": { "x": 300, "y": 200 }, "bold": true },
    { "text": "Absolute with only y (x is 0)", "absolutePosition": { "y": 230 } },
    {
      "text": "Absolute, right-aligned up to the right page margin, margins ignored",
      "absolutePosition": { "x": 200, "y": 260 },
      "alignment": "right",
      "margin": [50, 50, 50, 50]
    },
    "Flow paragraph two.",
    { "text": "Relative (+20, +5) from here", "relativePosition": { "x": 20, "y": 5 }, "color": "red" },
    "Flow paragraph three overlaps the relative node above.",
    {
      "columns": [
        ["Column A", { "text": "A moved (+30, +12)", "relativePosition": { "x": 30, "y": 12 } }],
        ["Column B", "Column B line two"]
      ],
      "columnGap": 10
    },
    {
      "table": {
        "widths": [150, "*"],
        "body": [
          ["Cell", { "stack": ["Cell with", { "text": "relative child", "relativePosition": { "x": 40, "y": -6 }, "color": "blue" }] }],
          [{ "text": "Absolute from a cell", "absolutePosition": { "x": 60, "y": 380 } }, "Row two"]
        ]
      }
    },
    {
      "stack": [
        { "text": "Absolute stack line 1", "fontSize": 14 },
        { "ul": ["item one", "item two"] }
      ],
      "absolutePosition": { "x": 350, "y": 420 }
    },
    {
      "canvas": [{ "type": "ellipse", "x": 30, "y": 30, "r1": 30, "r2": 30, "color": "orange" }],
      "absolutePosition": { "x": 480, "y": 760 }
    },
    { "qr": "positioned", "fit": 60, "absolutePosition": { "x": 40, "y": 700 } },
    { "ul": ["List item", { "text": "List item moved (+150, 0)", "relativePosition": { "x": 150, "y": 0 } }, "Last item"] },
    { "text": "Long absolute text near the bottom flows onto the next page. ".repeat(6), "absolutePosition": { "x": 300, "y": 770 } },
    {
      "stack": [
        { "text": "Unbreakable block with an absolute child", "fontSize": 16 },
        { "text": "Absolute inside unbreakable at (60, 300)", "absolutePosition": { "x": 60, "y": 300 }, "color": "green" },
        { "text": "Line", "margin": [0, 0, 0, 600] },
        "End of unbreakable block"
      ],
      "unbreakable": true
    },
    "After the unbreakable block."
  ]
};
