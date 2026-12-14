import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid, GridOptions, RowSelectionChange } from "../src/types.js";
import { makeColumnarData, makeWorkbook, mountHost, scrollerOf } from "./fixtures.js";

const ROWS = 10;
/** The checkbox column's width at zoom 1. */
const CHECK_WIDTH = 28;

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

const mounted: { grid: Grid; store: SheetwriteStore }[] = [];

afterEach(() => {
  for (const { grid, store } of mounted.splice(0)) {
    grid.destroy();
    store.dispose();
  }
  restore_stubs();
  document.body.innerHTML = "";
});

function make_grid(row_selection: GridOptions["rowSelection"] = true): {
  grid: Grid;
  store: SheetwriteStore;
  host: HTMLDivElement;
  events: RowSelectionChange[];
} {
  const workbook = makeWorkbook(ROWS);
  const store = new SheetwriteStore(workbook, makeColumnarData(ROWS));
  const host = mountHost();
  const grid = new GridImpl(host, { workbook, rowSelection: row_selection }, store);
  mounted.push({ grid, store });
  const events: RowSelectionChange[] = [];
  grid.on("row-selection-change", (event) => events.push(event));
  return { grid, store, host, events };
}

/** A press at viewport x `x` on view row `row`, or on the corner with row -1. */
function press(host: HTMLElement, x: number, row: number, pointer_type = "mouse"): void {
  const y =
    row < 0
      ? DEFAULT_THEME.headerHeight / 2
      : DEFAULT_THEME.headerHeight + (row + 0.5) * DEFAULT_THEME.rowHeight;
  const init = {
    clientX: x,
    clientY: y,
    button: 0,
    pointerId: 1,
    pointerType: pointer_type,
    bubbles: true,
    cancelable: true,
  };
  scrollerOf(host).dispatchEvent(new PointerEvent("pointerdown", init));
  scrollerOf(host).dispatchEvent(new PointerEvent("pointerup", init));
}

function key(host: HTMLElement, init: KeyboardEventInit): void {
  host.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
}

describe("row selection column", () => {
  it("checks rows from their boxes and the corner, and reports each change", () => {
    const { grid, host, events } = make_grid();
    press(host, CHECK_WIDTH / 2, 2);
    press(host, CHECK_WIDTH / 2, 5);
    expect(grid.getSelectedRows()).toEqual([2, 5]);
    expect(events[events.length - 1]).toMatchObject({ sheet: "s1", rows: [2, 5], added: [5] });

    // The row number beside the box selects the row's cells, as in Excel.
    press(host, CHECK_WIDTH + 10, 7);
    expect(grid.getSelectedRows()).toEqual([2, 5]);
    expect(grid.getSelection()).toMatchObject({ kind: "row" });

    // A mixed corner clears, as in Gmail; an empty one checks every row.
    press(host, CHECK_WIDTH / 2, -1);
    expect(grid.getSelectedRows()).toEqual([]);
    press(host, CHECK_WIDTH / 2, -1);
    expect(grid.getSelectedRows()).toHaveLength(ROWS);
  });

  it("makes the whole row header the target on a touch screen", () => {
    const { grid, host } = make_grid();
    press(host, CHECK_WIDTH + 30, 3, "touch");
    expect(grid.getSelectedRows()).toEqual([3]);
  });

  it("selects the visible rows of a filtered list, or every row, without its header", () => {
    const { grid } = make_grid();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: ROWS - 1, col: 2 } });
    grid.setColumnFilter(2, { kind: "values", values: ["Tokyo"] });

    grid.selectAllRows();
    // makeColumnarData puts Tokyo in rows 1, 4 and 7; row 0 is the list's header.
    expect(grid.getSelectedRows()).toEqual([1, 4, 7]);
    grid.selectAllRows({ visibleOnly: false });
    expect(grid.getSelectedRows()).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9]);
  });

  it("keeps checks on their rows through inserts, deletes, sorts and undo", () => {
    const { grid } = make_grid();
    grid.setSelectedRows([2, 6]);
    grid.insertRows(0, 2);
    expect(grid.getSelectedRows()).toEqual([4, 8]);
    // Rows 5 to 7 go; row 8 moves up to 5.
    grid.removeRows(5, 3);
    expect(grid.getSelectedRows()).toEqual([4, 5]);
    grid.undo();
    expect(grid.getSelectedRows()).toEqual([4, 8]);
    // Amounts ascend with the row, so a descending sort reverses the rows.
    const range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 11, col: 2 } };
    expect(grid.sortRange(range, [{ col: 1, ascending: false }]).status).toBe("applied");
    expect(grid.getSelectedRows()).toEqual([3, 7]);
  });

  it("moves onto the boxes with Left and toggles them with Space, the corner too", () => {
    const { grid, host } = make_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 3, col: 0 } });
    key(host, { key: "ArrowLeft" });
    key(host, { key: " " });
    key(host, { key: "ArrowDown" });
    key(host, { key: " " });
    expect(grid.getSelectedRows()).toEqual([3, 4]);
    // The screen reader is on the box of the active row.
    grid.refresh();
    const active = host.getAttribute("aria-activedescendant") ?? "";
    expect(document.getElementById(active)?.getAttribute("aria-checked")).toBe("true");

    for (let step = 0; step < 6; step++) key(host, { key: "ArrowUp" });
    key(host, { key: " " });
    expect(grid.getSelectedRows()).toEqual([]);
    key(host, { key: "Escape" });
    key(host, { key: "ArrowRight" });
    expect(grid.getSelection()).toMatchObject({ kind: "cell" });
  });

  it("is off by default", () => {
    const workbook = makeWorkbook(ROWS);
    const store = new SheetwriteStore(workbook, makeColumnarData(ROWS));
    const host = mountHost();
    const grid = new GridImpl(host, { workbook }, store);
    mounted.push({ grid, store });
    // A press where the box would be selects the row's cells.
    press(host, CHECK_WIDTH / 2, 1);
    expect(grid.getSelection()).toMatchObject({ kind: "row" });
    grid.setSelectedRows([1]);
    expect(grid.getSelectedRows()).toEqual([]);
  });
});
