import { describe, expect, it } from "vitest";
import { extractCallbacks, type LayoutNodeInfo } from "../src/core/callbackMap.js";

function node(text: string, page: number): LayoutNodeInfo {
  return {
    text,
    nodeType: "text",
    pageNumbers: [page],
    pages: 2,
    startPosition: {
      pageNumber: page,
      left: 40,
      top: 40,
      verticalRatio: 0,
      horizontalRatio: 0,
      pageInnerHeight: 760,
      pageInnerWidth: 515,
      pageOrientation: "portrait",
    },
  };
}

describe("extractCallbacks", () => {
  it("replaces functions with __cbId markers in the doc and table layouts", () => {
    const header = () => "h";
    const fill = () => "#eee";
    const { sanitized, sanitizedTableLayouts } = extractCallbacks(
      { header, content: ["x"] },
      { zebra: { fillColor: fill, hLineWidth: 1 } },
    );
    expect(sanitized).toEqual({ header: { __cbId: 1 }, content: ["x"] });
    expect(sanitizedTableLayouts).toEqual({ zebra: { fillColor: { __cbId: 2 }, hLineWidth: 1 } });
  });

  it("dispatches header/footer and background payloads by kind", () => {
    const { invokeCallback } = extractCallbacks({
      header: (page: number, count: number) => `${page}/${count}`,
      background: (page: number) => `bg${page}`,
    });
    expect(invokeCallback(1, { kind: "dynamic", currentPage: 2, pageCount: 5, pageSize: {} })).toBe("2/5");
    expect(invokeCallback(2, { kind: "background", currentPage: 3, pageSize: {} })).toBe("bg3");
  });

  it("passes a pdfmake-like table node to layout callbacks", () => {
    const { invokeCallback } = extractCallbacks(
      {},
      {
        custom: {
          hLineWidth: (i: number, n: { table: { body: unknown[]; widths: unknown[]; headerRows: number } }) =>
            i === 0 || i === n.table.body.length ? 2 : n.table.widths.length,
          fillColor: (row: number, _n: unknown, col: number) => (row % 2 === 0 && col === 1 ? "#ccc" : null),
        },
      },
    );
    const tableNode = { rowCount: 3, colCount: 4, widths: [10, 20, 30, 40], headerRows: 1 };
    expect(invokeCallback(1, { kind: "tableNumber", index: 3, node: tableNode })).toBe(2);
    expect(invokeCallback(1, { kind: "tableNumber", index: 1, node: tableNode })).toBe(4);
    expect(invokeCallback(2, { kind: "tableColor", index: 0, node: tableNode, colIndex: 1 })).toBe("#ccc");
    expect(invokeCallback(2, { kind: "tableColor", index: 1, node: tableNode, colIndex: 1 })).toBeNull();
  });

  it("supports both pdfmake 0.2 and 0.3 pageBreakBefore signatures", () => {
    const nodes = [node("a", 1), node("b", 1), node("c", 1), node("d", 2)];
    const v03 = (
      _current: LayoutNodeInfo,
      q: {
        getFollowingNodesOnPage(): LayoutNodeInfo[];
        getNodesOnNextPage(): LayoutNodeInfo[];
        getPreviousNodesOnPage(): LayoutNodeInfo[];
      },
    ) => [q.getFollowingNodesOnPage().length, q.getNodesOnNextPage().length, q.getPreviousNodesOnPage().length];
    const v02 = (
      current: LayoutNodeInfo,
      following: LayoutNodeInfo[],
      nextPage: LayoutNodeInfo[],
      previous: LayoutNodeInfo[],
    ) => [current.text, following.length, nextPage.length, previous.length];

    const { invokeCallback } = extractCallbacks({ a: v03, b: v02 });
    expect(invokeCallback(1, { kind: "pageBreak", index: 1, nodes })).toEqual([1, 1, 1]);
    expect(invokeCallback(2, { kind: "pageBreak", index: 1, nodes })).toEqual(["b", 1, 1, 1]);
  });
});

describe("extractCallbacks: SVG elements", () => {
  it("replaces elements given as `svg` with their markup", () => {
    const { sanitized } = extractCallbacks({ content: [{ svg: { outerHTML: "<svg/>" }, width: 5 }] });
    expect(sanitized).toEqual({ content: [{ svg: "<svg/>", width: 5 }] });
  });
});
