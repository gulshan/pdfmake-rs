import type { UrlAccessPolicy } from "./types.js";

export type ProtocolHandler = (url: string) => Promise<Uint8Array>;

export class UrlResolver {
  private policy: UrlAccessPolicy | null = null;
  private protocols = new Map<string, ProtocolHandler>();
  private cachingEnabled = true;
  private concurrency = 4;
  private cache = new Map<string, Uint8Array>();

  setAccessPolicy(policy: UrlAccessPolicy | null): void {
    this.policy = policy;
  }

  registerProtocol(protocol: string, handler?: ProtocolHandler): void {
    const normalized = protocol.replace(/:\/\/$/, "").toLowerCase();
    this.protocols.set(
      normalized,
      handler ?? (async (url: string) => this.defaultFetch(url))
    );
  }

  unregisterProtocol(protocol: string): void {
    const normalized = protocol.replace(/:\/\/$/, "").toLowerCase();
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

  async resolve(url: string): Promise<Uint8Array> {
    if (this.cachingEnabled) {
      const cached = this.cache.get(url);
      if (cached) {
        return cached;
      }
    }

    if (this.policy) {
      const allowed = await this.policy(url);
      if (!allowed) {
        throw new Error(`URL access denied by policy: ${url}`);
      }
    }

    const scheme = url.split("://")[0]?.toLowerCase() ?? "";
    const handler = this.protocols.get(scheme);
    const bytes = handler ? await handler(url) : await this.defaultFetch(url);

    if (this.cachingEnabled) {
      this.cache.set(url, bytes);
    }
    return bytes;
  }

  private async defaultFetch(url: string): Promise<Uint8Array> {
    const response = await fetch(url);
    if (!response.ok) {
      throw new Error(`Failed to fetch resource ${url}: ${response.status} ${response.statusText}`);
    }
    return new Uint8Array(await response.arrayBuffer());
  }
}
