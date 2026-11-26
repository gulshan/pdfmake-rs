export default {
  header: { text: "Static header text", alignment: "right", margin: [40, 15, 40, 0] },
  footer: { text: "Static footer", alignment: "center", margin: [0, 10, 0, 0] },
  content: Array.from({ length: 70 }, (_, i) => `Body line ${i + 1}`),
};
