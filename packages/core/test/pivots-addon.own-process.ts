import { afterEach, expect, it } from "bun:test";

import { ContextMenu } from "../src/context-menu.js";
// The pivot UI comes with the pivots add-on. Add-ons install page-wide, so
// `own-process.test.ts` runs this file in a process of its own: its first
// grid is made before `pivotsAddon()` is installed, its second after.
import { buildGrid } from "../src/grid-start.js";
import { DEFAULT_THEME, initSheetwrite } from "../src/grid.js";
import { pivotsAddon } from "../src/pivots.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid } from "../src/types.js";
import { makeColumnarData, makeWorkbook, mountHost } from "./fixtures.js";

/** The test's grid and menu, destroyed after it. */
const live: (() => void)[] = [];

afterEach(() => {
  for (const destroy of live.splice(0)) destroy();
  document.body.innerHTML = "";
});

/** A grid with a pivot over A1:B3, its output anchored at C1, and a context menu. */
function pivot_grid(): { host: HTMLElement; grid: Grid; menu: ContextMenu } {
  const restore = installCanvasTestStubs();
  const host = mountHost();
  const grid = buildGrid(host, {
    workbook: makeWorkbook(3),
    data: makeColumnarData(3),
    config: { contextMenu: false, find: false, toolbar: false },
  });
  const menu = new ContextMenu(host, {}, DEFAULT_THEME, grid.actions, grid);
  live.push(
    () => menu.destroy(),
    () => grid.destroy(),
    restore,
  );
  const placed = grid.setPivot(
    {
      id: "p1",
      name: "By name",
      source: { range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } } },
      anchor: { row: 0, col: 2 },
      rows: [0],
      columns: [],
      values: [{ field: 1, aggregation: "SUM" }],
    },
    "s1",
  );
  expect(placed.status).toBe("applied");
  return { host, grid, menu };
}

/** The row ids of the menu opened on the pivot's anchor cell. */
function pivot_menu_rows(host: HTMLElement, grid: Grid, menu: ContextMenu): string[] {
  const cell = { sheet: "s1", row: 0, col: 2 };
  grid.setSelection({ kind: "cell", addr: cell });
  menu.open({ cell, clientX: 10, clientY: 10 });
  return [
    ...host.querySelectorAll<HTMLElement>(".sheetwrite-context-menu [data-context-menu-item]"),
  ]
    .map((row) => row.dataset.contextMenuItem ?? "")
    .filter((id) => id !== "");
}

// In file order: the first grid is made before the add-on is installed.
it("gives a pivot's output Copy and Format Cells only, without the pivots add-on", async () => {
  await initSheetwrite();
  const { host, grid, menu } = pivot_grid();

  expect(pivot_menu_rows(host, grid, menu)).toEqual(["copy", "formatCells"]);
});

it("opens the PivotTable menu, with Show Field List, with the pivots add-on", async () => {
  await initSheetwrite({ addons: [pivotsAddon()] });
  const { host, grid, menu } = pivot_grid();

  expect(pivot_menu_rows(host, grid, menu)).toContain("pivotFields");
});
