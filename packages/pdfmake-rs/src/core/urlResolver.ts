import { PdfMakeError } from "./errors.js";
import type { UrlAccessPolicy, UrlProtocolHandler } from "../types/index.js";

/** Downloads remote resources with an access policy, per-protocol handlers and a parallel limit. */
export interface UrlResolver {
  policy: UrlAccessPolicy | null;
  protocols: Map<string, UrlProtocolHandler>;
  concurrency: number;
  active: number;
  waiting: Array<() => void>;
}

export function createUrlResolver(): UrlResolver {
  return { policy: null, protocols: new Map(), concurrency: 4, active: 0, waiting: [] };
}

const normalizeProtocol = (protocol: string) => protocol.replace(/:(\/\/)?$/, "").toLowerCase();

export function registerProtocol(
  resolver: UrlResolver,
  protocol: string,
  handler: UrlProtocolHandler = fetchUrl,
): void {
  resolver.protocols.set(normalizeProtocol(protocol), handler);
}

export function unregisterProtocol(resolver: UrlResolver, protocol: string): void {
  resolver.protocols.delete(normalizeProtocol(protocol));
}

export function setConcurrency(resolver: UrlResolver, limit: number): void {
  resolver.concurrency = Math.max(1, Math.floor(limit));
}

/**
 * Downloads `url` once a slot is free (requests for the same URL are shared by the engine);
 * `signal` cancels the wait and is passed to the protocol handler.
 */
export async function resolveUrl(
  resolver: UrlResolver,
  url: string,
  headers?: Record<string, string>,
  signal?: AbortSignal,
): Promise<Uint8Array> {
  while (resolver.active >= resolver.concurrency) {
    signal?.throwIfAborted();
    await new Promise<void>((resolve) => resolver.waiting.push(resolve));
  }
  signal?.throwIfAborted();
  resolver.active++;
  try {
    if (resolver.policy && !(await resolver.policy(url))) {
      throw new PdfMakeError("URL_ACCESS_DENIED", `URL access denied by policy: ${url}`);
    }
    const handler = resolver.protocols.get(url.split(":")[0]?.toLowerCase() ?? "") ?? fetchUrl;
    try {
      return await handler(url, headers, signal);
    } catch (error) {
      // Aborts keep the signal's reason; other failures become DOWNLOAD_FAILED.
      if (signal?.aborted || error instanceof PdfMakeError) {
        throw error;
      }
      const message = error instanceof Error ? error.message : String(error);
      throw new PdfMakeError("DOWNLOAD_FAILED", `Failed to fetch resource ${url}: ${message}`, { cause: error });
    }
  } finally {
    resolver.active--;
    resolver.waiting.shift()?.();
  }
}

/** Default download with `fetch`. */
export async function fetchUrl(
  url: string,
  headers?: Record<string, string>,
  signal?: AbortSignal,
): Promise<Uint8Array> {
  const response = await fetch(url, { headers, signal });
  if (!response.ok) {
    throw new PdfMakeError(
      "DOWNLOAD_FAILED",
      `Failed to fetch resource ${url}: ${response.status} ${response.statusText}`,
    );
  }
  return new Uint8Array(await response.arrayBuffer());
}
