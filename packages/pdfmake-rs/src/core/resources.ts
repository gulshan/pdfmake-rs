/** A remote resource referenced by a document. */
export interface ResourceRequest {
  url: string;
  headers?: Record<string, string>;
}

/** Files a document refers to that may need loading: URLs and other names (VFS or disk). */
export interface ResourceRefs {
  urls: ResourceRequest[];
  /** Non-URL names; the Node.js entry points read the ones that exist on disk. */
  paths: string[];
}

/** URL schemes have at least two characters, so `C:\fonts\a.ttf` is a path. */
const URL_PATTERN = /^[a-z][a-z0-9+.-]+:/i;

/** True for absolute URLs that must be downloaded (`data:` URLs are decoded in Rust). */
export function isFetchableUrl(value: unknown): value is string {
  return typeof value === "string" && URL_PATTERN.test(value) && !value.startsWith("data:");
}

/**
 * Collects the files referenced by `image` nodes, the `images` dictionary and font
 * definitions. Loaded bytes are stored in the VFS under the reference itself, which is
 * the name the Rust engine looks up.
 */
export function collectResources(docDefinition: unknown, fonts?: Record<string, unknown>): ResourceRefs {
  const urls = new Map<string, ResourceRequest>();
  const paths = new Set<string>();
  const add = (ref: unknown, headers?: Record<string, string>) => {
    if (typeof ref !== "string" || ref === "" || ref.startsWith("data:")) {
      return;
    }
    if (!isFetchableUrl(ref)) {
      paths.add(ref);
    } else if (!urls.has(ref)) {
      urls.set(ref, headers ? { url: ref, headers } : { url: ref });
    }
  };

  const doc = (docDefinition ?? {}) as Record<string, unknown>;
  const images = (doc.images ?? {}) as Record<string, unknown>;
  for (const value of Object.values(images)) {
    if (value && typeof value === "object") {
      const v = value as { url?: unknown; headers?: Record<string, string> };
      add(v.url, v.headers);
    } else {
      add(value);
    }
  }

  const visit = (node: unknown): void => {
    if (Array.isArray(node)) {
      node.forEach(visit);
      return;
    }
    if (!node || typeof node !== "object") {
      return;
    }
    const obj = node as Record<string, unknown>;
    if (typeof obj.image === "string" && !(obj.image in images)) {
      add(obj.image);
    }
    for (const [key, value] of Object.entries(obj)) {
      if (key !== "images" && value && typeof value === "object") {
        visit(value);
      }
    }
  };
  visit(doc);

  for (const family of Object.values(fonts ?? {})) {
    for (const file of Object.values((family ?? {}) as Record<string, unknown>)) {
      add(file);
    }
  }
  return { urls: [...urls.values()], paths: [...paths] };
}

/** URLs referenced by a document (see `collectResources`). */
export function collectResourceUrls(docDefinition: unknown, fonts?: Record<string, unknown>): ResourceRequest[] {
  return collectResources(docDefinition, fonts).urls;
}
