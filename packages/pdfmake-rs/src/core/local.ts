// Node.js only: reads font and image paths from disk, like pdfmake on the server.
import { PdfMakeError } from "./errors.js";
import { readFileSync, statSync } from "node:fs";
import type { Engine } from "./engine.js";
import { needsLocalFile, trackLoaded, writeFile } from "./engine.js";
import type { ResourceRefs } from "./resources.js";

function isFile(path: string): boolean {
  try {
    return statSync(path).isFile();
  } catch {
    return false;
  }
}

/**
 * Reads referenced paths that are not in the VFS but exist on disk. Names that are neither
 * (a missing VFS file, a standard font name) are left for the engine to report.
 */
export function loadLocalFiles(engine: Engine, resources: ResourceRefs, held: string[]): void {
  for (const path of resources.paths) {
    if (!needsLocalFile(engine, path, held) || !isFile(path)) {
      continue;
    }
    if (!engine.localAccessPolicy) {
      engine.warn?.(
        "local",
        "No local access policy defined. Consider using setLocalAccessPolicy() to restrict local file system access.",
      );
    } else if (!engine.localAccessPolicy(path)) {
      throw new PdfMakeError("LOCAL_ACCESS_DENIED", `Local file access denied by policy: ${path}`);
    }
    writeFile(engine, path, readFileSync(path));
    trackLoaded(engine, path, false, held);
  }
}

/** One console warning per key, like pdfmake's policy warnings (but not on every document). */
export function warnOnce(): (key: string, message: string) => void {
  const seen = new Set<string>();
  return (key, message) => {
    if (!seen.has(key)) {
      seen.add(key);
      console.warn(message);
    }
  };
}

export function setLocalAccessPolicy(engine: Engine, policy: ((path: string) => boolean) | null | undefined): void {
  if (policy != null && typeof policy !== "function") {
    throw new PdfMakeError(
      "INVALID_ARGUMENT",
      "Parameter 'callback' has an invalid type. Function or undefined expected.",
    );
  }
  engine.localAccessPolicy = policy ?? null;
}
