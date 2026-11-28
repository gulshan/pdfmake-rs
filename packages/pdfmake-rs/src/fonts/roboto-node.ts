// Node.js: `import roboto from "pdfmake-rs/fonts/roboto"`, then `pdfMake.addFontContainer(roboto)`.
import { readFileSync } from "node:fs";
import type { TFontContainer } from "../types/index.js";

const read = (file: string) => readFileSync(new URL(`./Roboto/${file}`, import.meta.url));

/**
 * Roboto 3.016 (SIL Open Font License 1.1, see `Roboto/OFL.txt`), read from the files next
 * to this module. The bytes are passed directly, so local access policies do not apply and
 * `createPdfSync` works too.
 */
const roboto: TFontContainer = {
  fonts: {
    Roboto: {
      normal: read("Roboto-Regular.ttf"),
      bold: read("Roboto-Medium.ttf"),
      italics: read("Roboto-Italic.ttf"),
      bolditalics: read("Roboto-MediumItalic.ttf"),
    },
  },
};

export default roboto;
