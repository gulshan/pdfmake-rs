type AnyFn = (...args: unknown[]) => unknown;

/** Node info produced by the Rust layout engine for `pageBreakBefore`. */
export interface LayoutNodeInfo {
  id?: string;
  headlineLevel?: number;
  text?: string;
  style?: string | string[];
  pageBreak?: "before" | "after";
  pageOrientation?: "portrait" | "landscape";
  nodeType: string;
  pageNumbers: number[];
  pages: number;
  startPosition: {
    pageNumber: number;
    left: number;
    top: number;
    verticalRatio: number;
    horizontalRatio: number;
    pageInnerHeight: number;
    pageInnerWidth: number;
    pageOrientation: "portrait" | "landscape";
  };
}

/** Table metadata sent by Rust to table layout callbacks. */
interface TableNodePayload {
  rowCount: number;
  colCount: number;
  widths: number[];
  headerRows: number;
}

type TrampolinePayload =
  | { kind: "dynamic"; currentPage: number; pageCount: number; pageSize: unknown }
  | { kind: "background"; currentPage: number; pageSize: unknown }
  | { kind: "pageBreak"; index: number; nodes: LayoutNodeInfo[] }
  | {
      kind: "tableNumber" | "tableColor" | "tableLineStyle";
      index: number;
      node: TableNodePayload;
      colIndex?: number;
    };

export interface ExtractedCallbacks {
  sanitized: unknown;
  sanitizedTableLayouts: Record<string, unknown>;
  invokeCallback: (cbId: number, payload: unknown) => unknown;
  /** The first error a callback threw (`undefined`: none). */
  callbackError: () => unknown;
}

/**
 * Builds a pdfmake-like table node for layout callbacks, so `node.table.body.length`,
 * `node.table.widths.length` and `node.table.headerRows` work as in pdfmake.
 */
function tableNodeShim(node: TableNodePayload): unknown {
  return {
    table: {
      body: Array.from({ length: node.rowCount }, () => Array.from({ length: node.colCount }, () => ({}))),
      widths: node.widths.length
        ? node.widths.map((w) => ({ width: w, _calcWidth: w }))
        : Array.from({ length: node.colCount }, () => ({ width: "auto" })),
      headerRows: node.headerRows,
    },
  };
}

/** Adds pdfmake's `stack` flag to a node from the layout engine. */
function withStackFlag(node: LayoutNodeInfo): LayoutNodeInfo & { stack: boolean } {
  return { ...node, stack: node.nodeType === "stack" };
}

/**
 * Calls `pageBreakBefore` compatibly with both signatures:
 * - pdfmake 0.2: `(currentNode, followingNodesOnPage, nodesOnNextPage, previousNodesOnPage)`
 * - pdfmake 0.3: `(currentNode, { getFollowingNodesOnPage, getNodesOnNextPage, getPreviousNodesOnPage })`
 */
function callPageBreakBefore(fn: AnyFn, index: number, nodes: LayoutNodeInfo[]): unknown {
  const current = nodes[index];
  if (!current) {
    return false;
  }
  const page = current.pageNumbers[0];
  const after = nodes.slice(index + 1);
  const following = after.filter((n) => n.pageNumbers.includes(page)).map(withStackFlag);
  const nextPage = () => after.filter((n) => n.pageNumbers.includes(page + 1)).map(withStackFlag);
  const previous = () =>
    nodes
      .slice(0, index)
      .filter((n) => n.pageNumbers.includes(page))
      .map(withStackFlag);
  const queries = Object.assign(following, {
    getFollowingNodesOnPage: () => following,
    getNodesOnNextPage: nextPage,
    getPreviousNodesOnPage: previous,
  });
  return fn(withStackFlag(current), queries, nextPage(), previous());
}

/** A PDF date string in UTC: `D:YYYYMMDDHHmmssZ`. */
function pdfDate(date: Date): string {
  const p = (n: number, w = 2) => String(n).padStart(w, "0");
  return (
    `D:${p(date.getUTCFullYear(), 4)}${p(date.getUTCMonth() + 1)}${p(date.getUTCDate())}` +
    `${p(date.getUTCHours())}${p(date.getUTCMinutes())}${p(date.getUTCSeconds())}Z`
  );
}

/**
 * Walks `docDefinition` and `tableLayouts`, replacing JS functions with `{ __cbId: number }`
 * markers, and returns a trampoline dispatcher invoked from WASM.
 */
export function extractCallbacks(docDefinition: unknown, tableLayouts?: Record<string, unknown>): ExtractedCallbacks {
  const callbacks = new Map<number, AnyFn>();
  let nextId = 1;

  const visit = (value: unknown): unknown => {
    if (typeof value === "function") {
      const id = nextId++;
      callbacks.set(id, value as AnyFn);
      return { __cbId: id };
    }
    if (Array.isArray(value)) {
      return value.map(visit);
    }
    if (value instanceof Uint8Array || value instanceof ArrayBuffer) {
      return value;
    }
    if (value instanceof Date) {
      return pdfDate(value); // `info.creationDate` / `modDate`, as pdfkit writes them
    }
    if (
      value !== null &&
      typeof value === "object" &&
      typeof (value as { outerHTML?: unknown }).outerHTML === "string"
    ) {
      return (value as { outerHTML: string }).outerHTML; // an SVG element given as `svg`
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
  const sanitizedTableLayouts = (tableLayouts ? visit(tableLayouts) : {}) as Record<string, unknown>;

  let thrown: { error: unknown } | undefined;
  const invokeCallback = (cbId: number, payload: unknown): unknown => {
    try {
      return dispatch(cbId, payload);
    } catch (error) {
      thrown ??= { error };
      throw error;
    }
  };

  const dispatch = (cbId: number, payload: unknown): unknown => {
    const fn = callbacks.get(cbId);
    if (!fn) {
      return undefined;
    }
    const p = payload as TrampolinePayload;
    switch (p?.kind) {
      case "dynamic":
        return fn(p.currentPage, p.pageCount, p.pageSize);
      case "background":
        return fn(p.currentPage, p.pageSize);
      case "pageBreak":
        return callPageBreakBefore(fn, p.index, p.nodes);
      case "tableNumber":
      case "tableColor":
      case "tableLineStyle":
        return fn(p.index, tableNodeShim(p.node), p.colIndex);
      default:
        return fn(payload);
    }
  };

  return { sanitized, sanitizedTableLayouts, invokeCallback, callbackError: () => thrown?.error };
}
