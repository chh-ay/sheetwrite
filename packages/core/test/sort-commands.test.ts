import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellScalar, Workbook } from "../src/types.js";
import { answerDialog, elementAdded } from "./fixtures.js";

let restore: () => void;
const grids: GridImpl[] = [];
beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

const ROWS = 8;

/** A1:B4 holds a header and three rows; D1 is outside the current region. */
function setup() {
  const workbook: Workbook = {
    activeSheet: "s1",
    sheets: [
      {
        id: "s1",
        name: "Sheet",
        rowCount: ROWS,
        columns: ["Name", "Qty", "Gap", "Other"].map((header, col) => ({
          key: `c${col}`,
          header,
          type: "text" as const,
          width: 100,
        })),
      },
    ],
  };
  const blanks = (): CellScalar[] => Array.from({ length: ROWS }, () => null);
  const store = new SheetwriteStore(workbook, {
    rowCount: ROWS,
    columns: {
      c0: ["Name", "pear", "apple", "fig", null, null, null, null],
      c1: ["Qty", 3, 1, 2, null, null, null, null],
      c2: blanks(),
      c3: ["keep", "x", "y", "z", null, null, null, null],
    },
  });
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 800 }, clientHeight: { value: 400 } });
  document.body.appendChild(host);
  const grid = new GridImpl(host, { workbook }, store);
  grids.push(grid);
  const column = (col: number) =>
    [0, 1, 2, 3].map((row) => store.getCell({ sheet: "s1", row, col }).resolved);
  const focus = (row: number, col: number) =>
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row, col } });
  return { grid, store, host, column, focus };
}

it("quick sort moves the cells of the current region and keeps its header", () => {
  const { grid, column, focus } = setup();
  focus(2, 1);

  expect(grid.sortBy(1, true).status).toBe("applied");

  expect(column(0)).toEqual(["Name", "apple", "fig", "pear"]);
  expect(column(1)).toEqual(["Qty", 1, 2, 3]);
  expect(column(3)).toEqual(["keep", "x", "y", "z"]);

  grid.undo();
  expect(column(0)).toEqual(["Name", "pear", "apple", "fig"]);
});

/** Microsoft Learn: Excel refuses to sort merged cells of different sizes, and says so. */
it("quick sort over merged cells of different sizes changes nothing and tells why", async () => {
  const { grid, store, host, column, focus } = setup();
  store.applyTransaction({
    patches: [{ op: "addMerge", sheet: "s1", merge: { r0: 1, c0: 0, r1: 2, c1: 0 } }],
  });
  focus(1, 1);

  grid.actions.sort(true);
  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);

  expect(dialog.getAttribute("role")).toBe("alertdialog");
  expect(dialog.querySelector(".sheetwrite-dialog-message")?.textContent).toBe(
    "To do this, all the merged cells need to be the same size.",
  );
  expect(column(1)).toEqual(["Qty", 3, 1, 2]);
  await answerDialog(host, "OK");
});

it("quick sort in a table sorts the table body", () => {
  const { grid, store, column, focus } = setup();
  store.applyTransaction({
    patches: [
      {
        op: "addTable",
        table: {
          id: "t1",
          name: "Fruit",
          range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
          columns: [
            { id: "name", name: "Name" },
            { id: "qty", name: "Qty" },
          ],
          headerRow: true,
          totalsRow: false,
        },
      },
    ],
  });
  focus(1, 0);

  grid.sortBy(0, true);

  expect(column(0)).toEqual(["Name", "apple", "fig", "pear"]);
  expect(column(1)).toEqual(["Qty", 1, 2, 3]);
});

it("the Sort dialog sorts the cells, or only the view", async () => {
  const { grid, host, column, focus } = setup();
  focus(1, 0);
  // Data › Custom Sort with one level: column A in `order`.
  const sort = async (order: string, view_only: boolean): Promise<void> => {
    grid.actions.customSort();
    const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    const [column_box, , order_box] = dialog.querySelectorAll<HTMLButtonElement>("[role=combobox]");
    const view = [...dialog.querySelectorAll("label")]
      .find((label) => label.textContent?.startsWith("Sort view only"))
      ?.querySelector("input");
    if (!column_box || !order_box || !view) throw new Error("The Sort dialog has no level");
    for (const [control, value] of [
      [column_box, "0"],
      [order_box, order],
    ] as const) {
      control.value = value;
      control.dispatchEvent(new Event("change"));
    }
    view.checked = view_only;
    view.dispatchEvent(new Event("change"));
    await answerDialog(host, "OK");
  };

  await sort("descending", false);
  expect(column(0)).toEqual(["Name", "pear", "fig", "apple"]);

  await sort("ascending", true);
  expect(column(0)).toEqual(["Name", "pear", "fig", "apple"]);
  expect(grid.store.getWorkbook().sheets[0]?.sortKeys).toEqual([{ col: 0, ascending: true }]);
});

/** Excel names a date column's orders Oldest to Newest and Newest to Oldest. */
it("the Sort dialog orders a date column Oldest to Newest", async () => {
  const { grid, store, host, focus } = setup();
  store.applyTransaction({
    patches: [
      {
        op: "setRangeStyle",
        range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 3, col: 1 } },
        style: { numberFormat: "m/d/yyyy" },
      },
    ],
  });
  focus(1, 0);

  grid.actions.customSort();
  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  const [column_box, , order_box] = dialog.querySelectorAll<HTMLButtonElement>("[role=combobox]");
  if (!column_box || !order_box) throw new Error("The Sort dialog has no level");
  column_box.value = "1";
  column_box.dispatchEvent(new Event("change"));

  expect(order_box.textContent).toBe("Oldest to Newest");
  await answerDialog(host, "Cancel");
});

/**
 * Excel 16.0.20625: Order › Custom List… opens Custom Lists; entries typed
 * under NEW LIST and OK add the list and choose it, the level's orders gain
 * it and its reverse, and the sort puts the listed text first.
 */
it("the Sort dialog sorts by a custom list the user types", async () => {
  const { grid, host, column, focus } = setup();
  const changes: string[][][] = [];
  grid.on("custom-lists-change", ({ lists }) => changes.push(lists));
  focus(1, 0);

  grid.actions.customSort();
  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  const [column_box, , order_box] = dialog.querySelectorAll<HTMLButtonElement>("[role=combobox]");
  if (!column_box || !order_box) throw new Error("The Sort dialog has no level");
  column_box.value = "0";
  column_box.dispatchEvent(new Event("change"));
  order_box.value = "custom-list";
  order_box.dispatchEvent(new Event("change"));

  const lists = await elementAdded(host, ".sheetwrite-custom-lists", HTMLDivElement);
  const entries = lists.querySelector("textarea");
  const ok = [...(lists.closest("dialog")?.querySelectorAll("button") ?? [])].find(
    (button) => button.textContent === "OK",
  );
  if (!entries || !ok) throw new Error("Custom Lists has no entries box or OK");
  entries.value = "fig\npear";
  ok.click();
  // The Sort dialog takes the list once the answer settles, as `answerDialog` waits for.
  await new Promise((resolve) => setTimeout(resolve, 0));

  expect(order_box.textContent).toBe("fig, pear");
  expect(changes).toEqual([[["fig", "pear"]]]);
  await answerDialog(host, "OK");
  expect(column(0)).toEqual(["Name", "fig", "pear", "apple"]);
});
