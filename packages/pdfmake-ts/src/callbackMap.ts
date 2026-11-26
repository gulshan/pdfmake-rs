export interface ExtractedCallbacks {
  sanitized: unknown;
  invokeCallback: (cbId: number, payload: unknown) => unknown;
}

/**
 * Walks `docDefinition` and optional `tableLayouts`, replacing JS functions
 * with `{ __cbId: number }` markers and returning a trampoline dispatcher.
 */
export function extractCallbacks(
  docDefinition: unknown,
  tableLayouts?: Record<string, unknown>
): ExtractedCallbacks {
  const callbacks = new Map<number, (...args: unknown[]) => unknown>();
  let nextId = 1;

  const visit = (value: unknown): unknown => {
    if (typeof value === "function") {
      const id = nextId++;
      callbacks.set(id, value as (...args: unknown[]) => unknown);
      return { __cbId: id };
    }
    if (Array.isArray(value)) {
      return value.map(visit);
    }
    if (value !== null && typeof value === "object") {
      const out: Record<string, unknown> = {};
      for (const [k, v] of Object.entries(value)) {
        if (v !== undefined) {
          out[k] = visit(v);
        }
      }
      return out;
    }
    return value;
  };

  const sanitized = visit(docDefinition);
  if (tableLayouts) {
    visit(tableLayouts);
  }

  const invokeCallback = (cbId: number, payload: unknown): unknown => {
    const fn = callbacks.get(cbId);
    if (!fn) {
      return undefined;
    }
    const p = (payload ?? {}) as Record<string, unknown>;
    if ("pageCount" in p) {
      return fn(p.currentPage, p.pageCount, p.pageSize);
    }
    if ("currentPage" in p) {
      return fn(p.currentPage, p.pageSize);
    }
    if ("currentNode" in p) {
      return fn(p.currentNode, p.pageNumber, p.pageSize);
    }
    return fn(payload);
  };

  return { sanitized, invokeCallback };
}
