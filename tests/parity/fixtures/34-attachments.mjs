const b64 = (s) => Buffer.from(s, "utf8").toString("base64");
const csv = `data:text/csv;base64,${b64("a,b\n1,2\n")}`;
export default {
  files: {
    "notes.txt": { src: `data:text/plain;base64,${b64("Embedded notes")}`, description: "Plain notes" },
    data: { src: csv, name: "data.csv", relationship: "Data" },
    hiddenOne: { src: `data:;base64,${b64("hidden")}`, name: "hidden.bin", hidden: true },
  },
  attachments: {
    report: { src: csv, name: "report.csv", description: "The report data" },
  },
  content: [
    "Document-level files are listed in the viewer's attachments panel.",
    { text: "Attachment icons:", margin: [0, 10, 0, 4] },
    { attachment: "report" },
    { attachment: "report", icon: "Paperclip", margin: [20, 0, 0, 0] },
    { attachment: { src: "data:text/plain;base64," + b64("inline"), name: "inline.txt" }, icon: "Tag", width: 20, height: 20 },
    "after the icons",
    { text: "Image that opens an attachment:", margin: [0, 10, 0, 4] },
    { image: "$PNG", width: 60, linkToFile: "report" },
    "End.",
  ],
};
