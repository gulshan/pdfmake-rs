import type { UrlResolver } from "./urlResolver.js";

/** A remote resource referenced by a document. */
export interface ResourceRequest {
  url: string;
  headers?: Record<string, string>;
}

/** Destination for fetched bytes (the WASM virtual file system). */
export interface ResourceSink {
  hasVfsFile(name: string): boolean;
  addVfsFile(name: string, bytes: Uint8Array): void;
}

const URL_PATTERN = /^[a-z][a-z0-9+.-]*:/i;

/** True for absolute URLs that must be fetched (`data:` URLs are decoded in Rust). */
export function isFetchableUrl(value: unknown): value is string {
  return typeof value === "string" && URL_PATTERN.test(value) && !value.startsWith("data:");
}

/**
 * Collects URLs referenced by `image` nodes, the `images` dictionary and font definitions.
 * The fetched bytes are stored in the VFS under the URL itself, which is what the Rust
 * core looks up.
 */
export function collectResourceUrls(docDefinition: unknown, fonts?: Record<string, unknown>): ResourceRequest[] {
  const found = new Map<string, ResourceRequest>();
  const add = (url: string, headers?: Record<string, string>) => {
    if (!found.has(url)) {
      found.set(url, headers ? { url, headers } : { url });
    }
  };

  const doc = (docDefinition ?? {}) as Record<string, unknown>;
  const images = (doc.images ?? {}) as Record<string, unknown>;
  for (const value of Object.values(images)) {
    if (isFetchableUrl(value)) {
      add(value);
    } else if (value && typeof value === "object" && isFetchableUrl((value as { url?: unknown }).url)) {
      const v = value as { url: string; headers?: Record<string, string> };
      add(v.url, v.headers);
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
    if (isFetchableUrl(obj.image) && !(obj.image in images)) {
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
      if (isFetchableUrl(file)) {
        add(file);
      }
    }
  }
  return [...found.values()];
}

/** Fetches resources missing from the sink, with at most `resolver.getConcurrency()` in flight. */
export async function prefetchResources(
  requests: ResourceRequest[],
  resolver: UrlResolver,
  sink: ResourceSink
): Promise<void> {
  const queue = requests.filter((r) => !sink.hasVfsFile(r.url));
  const workers = Array.from({ length: Math.min(resolver.getConcurrency(), queue.length) }, async () => {
    for (let next = queue.shift(); next; next = queue.shift()) {
      const bytes = await resolver.resolve(next.url, next.headers);
      sink.addVfsFile(next.url, bytes);
    }
  });
  await Promise.all(workers);
}
