import type { UrlAccessPolicy } from "./types/index.js";

export type ProtocolHandler = (url: string, headers?: Record<string, string>) => Promise<Uint8Array>;

/**
 * Fetches remote resources (images, fonts) with an access policy, per-protocol handlers,
 * response caching and de-duplication of in-flight requests.
 */
export class UrlResolver {
  private policy: UrlAccessPolicy | null = null;
  private protocols = new Map<string, ProtocolHandler>();
  private cachingEnabled = true;
  private concurrency = 4;
  private cache = new Map<string, Uint8Array>();
  private inFlight = new Map<string, Promise<Uint8Array>>();

  setAccessPolicy(policy: UrlAccessPolicy | null): void {
    this.policy = policy;
  }

  registerProtocol(protocol: string, handler?: ProtocolHandler): void {
    const normalized = protocol.replace(/:(\/\/)?$/, "").toLowerCase();
    this.protocols.set(normalized, handler ?? ((url, headers) => this.defaultFetch(url, headers)));
  }

  unregisterProtocol(protocol: string): void {
    const normalized = protocol.replace(/:(\/\/)?$/, "").toLowerCase();
    this.protocols.delete(normalized);
  }

  setCaching(enabled: boolean): void {
    this.cachingEnabled = enabled;
    if (!enabled) {
      this.cache.clear();
    }
  }

  setConcurrency(limit: number): void {
    this.concurrency = Math.max(1, Math.floor(limit));
  }

  clearCache(): void {
    this.cache.clear();
  }

  getConcurrency(): number {
    return this.concurrency;
  }

  async resolve(url: string, headers?: Record<string, string>): Promise<Uint8Array> {
    if (this.cachingEnabled) {
      const cached = this.cache.get(url);
      if (cached) {
        return cached;
      }
    }
    const pending = this.inFlight.get(url);
    if (pending) {
      return pending;
    }
    const task = this.load(url, headers).finally(() => this.inFlight.delete(url));
    this.inFlight.set(url, task);
    return task;
  }

  private async load(url: string, headers?: Record<string, string>): Promise<Uint8Array> {
    if (this.policy) {
      const allowed = await this.policy(url);
      if (!allowed) {
        throw new Error(`URL access denied by policy: ${url}`);
      }
    }
    const scheme = url.split(":")[0]?.toLowerCase() ?? "";
    const handler = this.protocols.get(scheme);
    const bytes = handler ? await handler(url, headers) : await this.defaultFetch(url, headers);
    if (this.cachingEnabled) {
      this.cache.set(url, bytes);
    }
    return bytes;
  }

  private async defaultFetch(url: string, headers?: Record<string, string>): Promise<Uint8Array> {
    const response = await fetch(url, headers ? { headers } : undefined);
    if (!response.ok) {
      throw new Error(`Failed to fetch resource ${url}: ${response.status} ${response.statusText}`);
    }
    return new Uint8Array(await response.arrayBuffer());
  }
}
