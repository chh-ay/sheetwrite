import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { SheetwriteError } from "../src/errors.js";
import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid, GridViewState, Sheet } from "../src/types.js";
import { makeWorkbook, mountHost, scrollerOf } from "./fixtures.js";

let restore_stubs: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(() => {
  restore_stubs();
});

/** A grid over two sheets of `rows` rows; `change` adjusts the first sheet. */
function mount(rows = 200, change: (sheet: Sheet) => void = () => {}) {
  const workbook = makeWorkbook(rows);
  const first = workbook.sheets[0]!;
  change(first);
  workbook.sheets.push({ ...first, id: "s2", name: "Sheet 2", hiddenRows: undefined });
  const host = mountHost();
  const grid = buildGrid(host, { workbook });
  return { grid, host };
}

function round_trip(grid: Grid): GridViewState {
  return JSON.parse(JSON.stringify(grid.getViewState())) as GridViewState;
}

describe("view state", () => {
  it("gives each sheet back its selection, exact scroll and zoom after a reload", () => {
    const { grid: before } = mount();
    before.setZoom(1.5);
    before.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 20, col: 1 }, end: { row: 24, col: 2 } },
    });
    before.setScrollPosition({ row: 30, col: 1, rowOffset: 5, colOffset: 7 });
    before.setActiveSheet("s2");
    before.setSelection({ kind: "cell", addr: { sheet: "s2", row: 3, col: 0 } });
    const state = round_trip(before);

    const { grid: after } = mount();
    after.restoreViewState(state);

    expect(after.getActiveSheet()).toBe("s2");
    expect(after.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s2", row: 3, col: 0 } });
    after.setActiveSheet("s1");
    expect(after.getZoom()).toBe(1.5);
    expect(after.getSelection()).toEqual({
      kind: "range",
      range: { sheet: "s1", start: { row: 20, col: 1 }, end: { row: 24, col: 2 } },
    });
    const scroll = after.getScrollPosition();
    expect([scroll.row, scroll.col]).toEqual([30, 1]);
    expect(scroll.rowOffset).toBeCloseTo(5);
    expect(scroll.colOffset).toBeCloseTo(7);
  });

  it("keeps the scroll exact on a sheet tall enough to scale its scrollbar", () => {
    const { grid } = mount(1_048_576);

    grid.setScrollPosition({ row: 900_000, col: 0, rowOffset: 3, colOffset: 0 });

    const scroll = grid.getScrollPosition();
    expect(scroll.row).toBe(900_000);
    expect(scroll.rowOffset).toBeCloseTo(3);
  });

  it("scrolls to the next row that shows when the saved row is hidden", () => {
    const { grid } = mount(200, (sheet) => {
      sheet.hiddenRows = new Set([30, 31]);
    });

    grid.setScrollPosition({ row: 30, col: 0, rowOffset: 4, colOffset: 0 });

    expect(grid.getScrollPosition()).toMatchObject({ row: 32, rowOffset: 0 });
  });

  it("scrolls a right-to-left sheet from its right edge", () => {
    const { grid, host } = mount(200, (sheet) => {
      sheet.rightToLeft = true;
    });

    grid.setScrollPosition({ row: 0, col: 2, rowOffset: 0, colOffset: 10 });

    expect(scrollerOf(host).scrollLeft).toBeLessThan(0);
    expect(grid.getScrollPosition()).toMatchObject({ col: 2, colOffset: 10 });
  });

  it("skips sheets the workbook lacks and clamps what is out of range", () => {
    const { grid } = mount();

    grid.restoreViewState({
      version: 1,
      activeSheet: "gone",
      sheets: [
        {
          sheet: "gone",
          selection: null,
          scroll: { row: 0, col: 0, rowOffset: 0, colOffset: 0 },
          zoom: 1,
        },
        {
          sheet: "s1",
          selection: { kind: "cell", addr: { sheet: "s1", row: 5_000, col: 99 } },
          scroll: { row: 5_000, col: 99, rowOffset: 0, colOffset: 0 },
          zoom: 9,
        },
      ],
    });

    expect(grid.getActiveSheet()).toBe("s1");
    expect(grid.getZoom()).toBe(4);
    // Excel clamps to the grid's last column (XFD), not the last column with data.
    expect(grid.getActiveSheetCell()).toEqual({ sheet: "s1", row: 199, col: 99 });
  });

  it("applies none of a malformed state and names the field that is wrong", () => {
    const { grid } = mount();
    const state = {
      version: 1,
      activeSheet: "s2",
      sheets: [
        {
          sheet: "s2",
          selection: null,
          scroll: { row: 4, col: 0, rowOffset: 0, colOffset: 0 },
          zoom: 2,
        },
        {
          sheet: "s1",
          selection: null,
          scroll: { row: -1, col: 0, rowOffset: 0, colOffset: 0 },
          zoom: 1,
        },
      ],
    } as unknown as GridViewState;

    let failure: unknown;
    try {
      grid.restoreViewState(state);
    } catch (error) {
      failure = error;
    }

    expect(failure).toBeInstanceOf(SheetwriteError);
    expect(failure).toMatchObject({ code: "invalid-argument", operation: "view-state" });
    expect((failure as Error).message).toContain("sheets[1].scroll.row");
    expect(grid.getActiveSheet()).toBe("s1");
    expect(grid.getZoom()).toBe(1);
  });
});
