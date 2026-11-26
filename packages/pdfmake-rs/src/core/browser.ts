// Browser-only helpers: saving and showing a PDF.
import { toBlob } from "./output.js";

/** Saves a PDF with the browser's download mechanism. */
export function downloadPdf(pdf: Uint8Array | Blob, fileName = "file.pdf"): void {
  const url = URL.createObjectURL(pdf instanceof Blob ? pdf : toBlob(pdf));
  try {
    const a = document.createElement("a");
    a.href = url;
    a.download = fileName;
    a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
}

/**
 * Returns `win`, or opens a new window. Call it before any `await`, so popup blockers
 * treat it as part of the user's click.
 */
export function openWindow(win?: Window | null): Window {
  const target = win ?? window.open("", "_blank");
  if (!target) {
    throw new Error("Unable to open PDF window (popup blocked?)");
  }
  return target;
}

/** Shows a PDF in a window (default: a new one). */
export function openPdf(pdf: Uint8Array | Blob, win?: Window | null): void {
  showPdf(openWindow(win), pdf);
}

export function showPdf(target: Window, pdf: Uint8Array | Blob): void {
  target.location.href = URL.createObjectURL(pdf instanceof Blob ? pdf : toBlob(pdf));
}
