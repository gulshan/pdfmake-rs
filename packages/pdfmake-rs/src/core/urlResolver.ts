import type { UrlAccessPolicy, UrlProtocolHandler } from "../types/index.js";

/** Downloads remote resources with an access policy, per-protocol handlers and a parallel limit. */
export interface UrlResolver {
  policy: UrlAccessPolicy | null;
  protocols: Map<string, UrlProtocolHandler>;
  concurrency: number;
  active: number;
  waiting: Array<() => void>;
  inFlight: Map<string, Promise<Uint8Array>>;
}

export function createUrlResolver(): UrlResolver {
  return { policy: null, protocols: new Map(), concurrency: 4, active: 0, waiting: [], inFlight: new Map() };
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

/** Downloads `url`; concurrent requests for the same URL share one download. */
export function resolveUrl(resolver: UrlResolver, url: string, headers?: Record<string, string>): Promise<Uint8Array> {
  let pending = resolver.inFlight.get(url);
  if (!pending) {
    pending = withSlot(resolver, () => load(resolver, url, headers)).finally(() => resolver.inFlight.delete(url));
    resolver.inFlight.set(url, pending);
  }
  return pending;
}

async function withSlot<T>(resolver: UrlResolver, task: () => Promise<T>): Promise<T> {
  while (resolver.active >= resolver.concurrency) {
    await new Promise<void>((resolve) => resolver.waiting.push(resolve));
  }
  resolver.active++;
  try {
    return await task();
  } finally {
    resolver.active--;
    resolver.waiting.shift()?.();
  }
}

async function load(resolver: UrlResolver, url: string, headers?: Record<string, string>): Promise<Uint8Array> {
  if (resolver.policy && !(await resolver.policy(url))) {
    throw new Error(`URL access denied by policy: ${url}`);
  }
  const handler = resolver.protocols.get(url.split(":")[0]?.toLowerCase() ?? "") ?? fetchUrl;
  return handler(url, headers);
}

/** Default download with `fetch`. */
export async function fetchUrl(url: string, headers?: Record<string, string>): Promise<Uint8Array> {
  const response = await fetch(url, headers ? { headers } : undefined);
  if (!response.ok) {
    throw new Error(`Failed to fetch resource ${url}: ${response.status} ${response.statusText}`);
  }
  return new Uint8Array(await response.arrayBuffer());
}
