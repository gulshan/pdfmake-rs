import { PdfMakeError } from "./errors.js";
import type {
  UrlAccessPolicy,
  UrlProtocolHandler,
  UrlProtocolResult,
  ValidateUrlAccessPolicy,
} from "../types/index.js";

/** Downloads remote resources with an access policy, per-protocol handlers and a parallel limit. */
export interface UrlResolver {
  policy: UrlAccessPolicy | null;
  protocols: Map<string, UrlProtocolHandler>;
  concurrency: number;
  active: number;
  waiting: Array<() => void>;
}

export function createUrlResolver(): UrlResolver {
  return { policy: null, protocols: new Map(), concurrency: 5, active: 0, waiting: [] };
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
    const validate = policyValidator(resolver);
    // Only async policies wait here; otherwise the handler starts in this tick.
    const checking = validate(url);
    if (checking) {
      await checking;
    }
    const handler = resolver.protocols.get(url.split(":")[0]?.toLowerCase() ?? "") ?? fetchUrl;
    let result: Awaited<ReturnType<UrlProtocolHandler>>;
    try {
      result = await handler(url, headers ?? {}, validate, signal);
    } catch (error) {
      // Aborts keep the signal's reason; other failures become DOWNLOAD_FAILED.
      if (signal?.aborted || error instanceof PdfMakeError) {
        throw error;
      }
      const message = error instanceof Error ? error.message : String(error);
      throw new PdfMakeError("DOWNLOAD_FAILED", `Failed to fetch resource ${url}: ${message}`, { cause: error });
    }
    const { buffer, finalUrl } = handlerResult(url, result);
    // The handler may have followed redirects: the final URL must be allowed too.
    await validate(finalUrl);
    return buffer;
  } finally {
    resolver.active--;
    resolver.waiting.shift()?.();
  }
}

/**
 * Checks a URL against the access policy: throws synchronously for a synchronous policy (so
 * handlers written for pdfmake, which do not await it, still stop) and rejects for an async one.
 */
function policyValidator(resolver: UrlResolver): ValidateUrlAccessPolicy {
  const policy = resolver.policy;
  const deny = (url: string) => new PdfMakeError("URL_ACCESS_DENIED", `URL access denied by policy: ${url}`);
  return (url) => {
    if (!policy) {
      return;
    }
    const allowed = policy(url);
    if (allowed instanceof Promise) {
      const checked = allowed.then((ok) => {
        if (!ok) {
          throw deny(url);
        }
      });
      // A handler that ignores the result must not cause an unhandled rejection; the final
      // URL is checked again after the handler anyway.
      checked.catch(() => {});
      return checked;
    }
    if (!allowed) {
      throw deny(url);
    }
  };
}

function handlerResult(url: string, result: unknown): { buffer: Uint8Array; finalUrl: string } {
  if (result instanceof Uint8Array) {
    return { buffer: result, finalUrl: url };
  }
  if (result instanceof ArrayBuffer) {
    return { buffer: new Uint8Array(result), finalUrl: url };
  }
  const { buffer, url: finalUrl } = (result ?? {}) as Partial<UrlProtocolResult>;
  if (!(buffer instanceof Uint8Array) && !(buffer instanceof ArrayBuffer)) {
    throw new PdfMakeError(
      "DOWNLOAD_FAILED",
      `Invalid protocol handler response for ${url}: bytes or { buffer, url } expected`,
    );
  }
  if (typeof finalUrl !== "string" || finalUrl.trim() === "") {
    throw new PdfMakeError(
      "DOWNLOAD_FAILED",
      `Invalid protocol handler response for ${url}: 'url' must be a non-empty string`,
    );
  }
  return { buffer: buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer), finalUrl };
}

/** Redirects followed by `fetchUrl` before it gives up (as pdfmake). */
const MAX_REDIRECTS = 30;

/**
 * Default download with `fetch`, checking the access policy on every redirect. Node.js
 * follows redirects one at a time (`redirect: "manual"`); browsers hide them, so there only
 * the final URL is checked (by the caller), as in pdfmake.
 */
export async function fetchUrl(
  url: string,
  headers: Record<string, string> = {},
  validateUrlAccessPolicy: ValidateUrlAccessPolicy = () => {},
  signal?: AbortSignal,
): Promise<UrlProtocolResult> {
  for (let redirects = 0; redirects <= MAX_REDIRECTS; redirects++) {
    await validateUrlAccessPolicy(url);
    let response = await fetch(url, { headers, signal, redirect: "manual" });
    if (response.status >= 300 && response.status < 400) {
      const location = response.headers.get("location");
      await response.body?.cancel();
      if (!location) {
        throw new PdfMakeError(
          "DOWNLOAD_FAILED",
          `Failed to fetch resource ${url}: redirect without a Location header`,
        );
      }
      url = new URL(location, url).href;
      continue;
    }
    if (response.type === "opaqueredirect") {
      // Browsers: the redirect target is not visible; follow it and check where it ended.
      response = await fetch(url, { headers, signal });
    }
    if (!response.ok) {
      await response.body?.cancel();
      throw new PdfMakeError(
        "DOWNLOAD_FAILED",
        `Failed to fetch resource ${url}: ${response.status} ${response.statusText}`,
      );
    }
    const finalUrl = response.redirected ? response.url : url;
    return { buffer: new Uint8Array(await response.arrayBuffer()), url: finalUrl };
  }
  throw new PdfMakeError("DOWNLOAD_FAILED", `Failed to fetch resource ${url}: too many redirects`);
}
