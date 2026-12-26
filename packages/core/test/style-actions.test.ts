import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, Grid } from "../src/types.js";
import {
  answerDialog,
  elementAdded,
  makeColumnarData,
  makeWorkbook,
  mountHost,
} from "./fixtures.js";

let restore_canvas_stubs: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_canvas_stubs = installCanvasTestStubs();
});

afterEach(() => {
  restore_canvas_stubs();
  document.body.innerHTML = "";
});

function make_grid(row_count = 10, host = mountHost()): Grid {
  return buildGrid(host, {
    workbook: makeWorkbook(row_count),
    data: makeColumnarData(row_count),
    config: { toolbar: false, find: false, contextMenu: false },
  });
}

describe("StyleActions merge policy", () => {
  it("restores formulas and styles when undoing a merge", () => {
    const grid = make_grid(4);
    const anchor = { sheet: "s1", row: 1, col: 0 };
    const covered = { ...anchor, row: 2, col: 1 };
    const target = { ...anchor, row: 0, col: 1 };
    grid.applyTransaction({
      patches: [
        { op: "set", addr: target, value: { kind: "literal", value: 7 } },
        {
          op: "set",
          addr: anchor,
          value: { kind: "formula", src: "=B1*2" },
          style: { font: { bold: true } },
        },
        {
          op: "set",
          addr: covered,
          value: { kind: "formula", src: "=B1" },
          style: { font: { italic: true } },
        },
      ],
    });
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 1 } },
    });

    grid.actions.merge();
    expect(grid.store.getCell(covered).resolved).toBeNull();
    grid.actions.undo();
    expect(grid.store.getFormula(anchor)).toBe("=B1*2");
    expect(grid.store.getFormula(covered)).toBe("=B1");
    expect(grid.store.getCell(anchor)).toMatchObject({
      resolved: 14,
      style: { font: { bold: true } },
    });
    expect(grid.store.getCell(covered)).toMatchObject({
      resolved: 7,
      style: { font: { italic: true } },
    });
    grid.actions.redo();
    expect(grid.store.getCell(covered).resolved).toBeNull();
    grid.destroy();
  });

  it("formats merged areas whole, with the cells under them, and formulas beside them, as Excel does", () => {
    const grid = make_grid(4);
    const anchor = { sheet: "s1", row: 0, col: 0 };
    const adjacent = { ...anchor, col: 2 };
    const child = { ...anchor, col: 1 };
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: anchor,
          value: { kind: "formula", src: "=2+3" },
          style: { font: { italic: true } },
        },
        { op: "set", addr: adjacent, value: { kind: "formula", src: "=A1*2" } },
        { op: "addMerge", sheet: "s1", merge: { r0: 0, r1: 0, c0: 0, c1: 1 } },
      ],
    });
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 2, col: 2 } },
    });

    grid.actions.toggleUnderline();
    expect(grid.store.getCell(anchor).style).toEqual({
      font: { italic: true, underline: "single" },
    });
    expect(grid.store.getCell(adjacent).style?.font?.underline).toBe("single");
    expect(grid.store.getCell(child).style).toEqual({ font: { underline: "single" } });
    expect(grid.store.getFormula(anchor)).toBe("=2+3");
    expect(grid.store.getFormula(adjacent)).toBe("=A1*2");
    expect(grid.store.getCell({ ...anchor, row: 2, col: 1 }).style?.font?.underline).toBe("single");
    expect(grid.store.getCell({ ...anchor, row: 2 }).style?.font?.underline).toBeUndefined();

    grid.actions.undo();
    expect(grid.store.getCell(anchor).style).toEqual({ font: { italic: true } });
    expect(grid.store.getCell(adjacent).style?.font?.underline).toBeUndefined();
    expect(
      grid.store.getCell({ ...anchor, row: 2, col: 1 }).style?.font?.underline,
    ).toBeUndefined();
    grid.actions.redo();
    expect(grid.store.getCell(adjacent).resolved).toBe(10);

    grid.actions.clearFormat();
    for (const cell of [anchor, adjacent, child]) expect(grid.store.getCell(cell).style).toBeNull();
    expect(grid.store.getFormula(adjacent)).toBe("=A1*2");
    grid.actions.undo();
    expect(grid.store.getCell(anchor).style).toEqual({
      font: { italic: true, underline: "single" },
    });
    expect(grid.store.getCell({ ...anchor, row: 2, col: 1 }).style?.font?.underline).toBe("single");
    grid.destroy();
  });

  describe("warning before values are dropped, as in Excel", () => {
    const a6 = { sheet: "s1", row: 5, col: 0 };
    const b6 = { sheet: "s1", row: 5, col: 1 };

    /** A grid with `m1` in A6 and `m2` in B6, and A6:B6 selected. */
    function two_values(): { host: HTMLDivElement; grid: Grid } {
      const host = mountHost();
      const grid = make_grid(10, host);
      grid.applyTransaction({
        patches: [
          { op: "set", addr: a6, value: { kind: "literal", value: "m1" } },
          { op: "set", addr: b6, value: { kind: "literal", value: "m2" } },
        ],
      });
      grid.setSelection({ kind: "range", range: { sheet: "s1", start: a6, end: b6 } });
      return { host, grid };
    }

    const merges = (grid: Grid) => grid.store.getWorkbook().sheets[0]!.merges ?? [];

    it("asks first with `ask`, in a labelled alert dialog, and merges after Merge", async () => {
      const { host, grid } = two_values();
      grid.actions.mergeAndCenter({ ask: true });
      const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);

      expect(merges(grid)).toEqual([]);
      expect(grid.store.getCell(b6).resolved).toBe("m2");
      expect(dialog.getAttribute("role")).toBe("alertdialog");
      expect(dialog.getAttribute("aria-modal")).toBe("true");
      const title = document.getElementById(dialog.getAttribute("aria-labelledby") ?? "");
      expect(title?.textContent).toBe("Merge Cells");
      const warning = document.getElementById(dialog.getAttribute("aria-describedby") ?? "");
      expect(warning?.querySelector(".sheetwrite-dialog-message")?.textContent).toBe(
        "Merging cells only keeps the upper-left value and discards other values. This value will be discarded:",
      );
      expect([...(warning?.querySelectorAll("li") ?? [])].map((item) => item.textContent)).toEqual([
        "B6: m2",
      ]);
      expect(document.activeElement?.textContent).toBe("Merge");

      await answerDialog(host, "Merge");
      expect(host.querySelector(".sheetwrite-dialog")).toBeNull();
      expectSame(document.activeElement, host);
      expect(merges(grid)).toEqual([{ r0: 5, c0: 0, r1: 5, c1: 1 }]);
      expect(grid.store.getCell(a6)).toMatchObject({
        resolved: "m1",
        style: { alignment: { horizontal: "center" } },
      });
      expect(grid.store.getCell(b6).resolved).toBeNull();
      grid.actions.undo();
      expect(merges(grid)).toEqual([]);
      expect(grid.store.getCell(b6).resolved).toBe("m2");
      grid.destroy();
    });

    it("asks nothing on a table, where the merge is refused", async () => {
      const { host, grid } = two_values();
      const table = {
        id: "t",
        name: "Sales",
        range: { sheet: "s1", start: { row: 4, col: 0 }, end: { row: 6, col: 0 } },
        headerRow: true,
        totalsRow: false,
        columns: [{ id: "a", name: "Item" }],
      };
      const { status } = grid.applyTransaction({ patches: [{ op: "addTable", table }] });
      expect(status).toBe("applied");

      grid.actions.merge({ ask: true });
      await Promise.resolve();

      expect(host.querySelector(".sheetwrite-dialog")).toBeNull();
      expect(merges(grid)).toEqual([]);
      expect(grid.store.getCell(b6).resolved).toBe("m2");
      expect(host.textContent).toContain("Cells in a table can't be merged.");
      grid.destroy();
    });

    it("names the values it would discard and their cells: the first five, then a count", async () => {
      const host = mountHost();
      const grid = make_grid(10, host);
      const long_name = "A very long customer name indeed";
      const patches: DocumentOp[] = [];
      for (let row = 0; row < 5; row++) {
        for (let col = 0; col < 3; col++) {
          const value = row === 0 ? ["North", 0.5, long_name][col]! : row * 3 + col;
          patches.push({
            op: "set",
            addr: { sheet: "s1", row, col },
            value: { kind: "literal", value },
          });
        }
      }
      const b1 = { sheet: "s1", row: 0, col: 1 };
      patches.push({
        op: "setRangeStyle",
        range: { sheet: "s1", start: b1, end: b1 },
        style: { numberFormat: { code: "0%" } },
      });
      grid.applyTransaction({ patches });
      grid.setSelection({
        kind: "range",
        range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 4, col: 2 } },
      });

      grid.actions.merge({ ask: true });
      const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
      const warning = document.getElementById(dialog.getAttribute("aria-describedby") ?? "");
      expect([...(warning?.querySelectorAll("li") ?? [])].map((item) => item.textContent)).toEqual([
        "B1: 50%",
        "C1: A very long customer na…",
        "A2: 3",
        "B2: 4",
        "C2: 5",
        "and 9 more",
      ]);
      await answerDialog(host, "Cancel");
      grid.destroy();
    });

    it("keeps every value on Cancel, and keeps grid keys out", async () => {
      const { host, grid } = two_values();
      grid.actions.merge({ ask: true });
      const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
      // Delete would clear the selection if it reached the grid.
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Delete", bubbles: true }),
      );
      await answerDialog(host, "Cancel");
      expect(merges(grid)).toEqual([]);
      expect(grid.store.getCell(a6).resolved).toBe("m1");
      expect(grid.store.getCell(b6).resolved).toBe("m2");
      expectSame(document.activeElement, host);
      expect(dialog.isConnected).toBe(false);
      grid.destroy();
    });
  });
});
