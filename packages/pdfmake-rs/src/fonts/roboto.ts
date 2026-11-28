// Browser: `import roboto from "pdfmake-rs/fonts/roboto"`, then `pdfMake.addFontContainer(roboto)`.
import type { TFontContainer } from "../types/index.js";

/**
 * Roboto 3.016 (SIL Open Font License 1.1, see `Roboto/OFL.txt`) as URLs of the font files
 * next to this module. `createPdf` downloads them on first use; bundlers that understand
 * `new URL(..., import.meta.url)` emit them as assets. For `createPdfSync` use
 * `pdfmake-rs/fonts/roboto/vfs`, which embeds them.
 */
const roboto: TFontContainer = {
  fonts: {
    Roboto: {
      normal: new URL("./Roboto/Roboto-Regular.ttf", import.meta.url).href,
      bold: new URL("./Roboto/Roboto-Medium.ttf", import.meta.url).href,
      italics: new URL("./Roboto/Roboto-Italic.ttf", import.meta.url).href,
      bolditalics: new URL("./Roboto/Roboto-MediumItalic.ttf", import.meta.url).href,
    },
  },
};

export default roboto;
