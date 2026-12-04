// Excel's prompt when a PivotTable change would place its output over data:
// "There's already data in Sheet1!$A$3:$C$20. Do you want to replace it?".
// OK replaces the cells, in the change's undo step; Cancel reverts the
// change. An output over another PivotTable is refused: "A PivotTable report
// cannot overlap another PivotTable report." (parity checklist 8.8; Excel's
// "Move a PivotTable", https://support.microsoft.com/en-us/office/move-a-pivottable-58c726fd-a86d-41e1-bf63-a210883b016b).
// Pivots need the full engine, and engine selection is process-wide, so
// `full-engine.test.ts` runs this file apart from the default-engine suites.
import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import * as formulas from "@sheetwrite/formulas";

import {
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { updatePivot } from "../src/panels/pivot-update.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { answerDialog, elementAdded } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ engine: formulas });
});

let restore: () => void;
const grids: Grid[] = [];
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

/** Names in A1:A4 and scores in B1:B4; a note in D4, three rows below the pivot at D1. */
const LIST_RANGE = { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } };

/** A pivot at D1 with no fields yet: Excel's empty report. */
const EMPTY: PivotDefinition = {
  id: "names",
  name: "PivotTable1",
  source: { range: LIST_RANGE },
  anchor: { row: 0, col: 3 },
  rows: [],
  columns: [],
  values: [],
};

/** The same pivot with Name on rows: header, three names and the grand total in D1:D5. */
const BY_NAME: PivotDefinition = { ...EMPTY, rows: [0] };

function snapshot(pivots: PivotDefinition[], note: boolean): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "data" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 20,
        columns: ["a", "b", "c", "d", "e", "f", "g", "h"].map((key) => ({
          key,
          header: key,
          width: 80,
          type: "text" as const,
        })),
        pivots,
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 4,
            cells: [
              literal(0, 0, "Name"),
              literal(0, 1, "Score"),
              literal(1, 0, "Ann"),
              literal(1, 1, 5),
              literal(2, 0, "Bob"),
              literal(2, 1, 6),
              literal(3, 0, "Cy"),
              literal(3, 1, 7),
              ...(note ? [literal(3, 3, "note")] : []),
            ],
          },
        ],
      },
    ],
  };
}

function mount(pivots: PivotDefinition[], note = true): { grid: Grid; host: HTMLElement } {
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 600, configurable: true });
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot(pivots, note));
  grids.push(grid);
  return { grid, host };
}

const cell = (grid: Grid, row: number, col: number) =>
  grid.store.getCell({ sheet: "data", row, col }).resolved;

const result = (grid: Grid) => grid.getPivotResult("data", "names");

it("asks before replacing data in the output's way, and Replace places it in one undo step", async () => {
  const { grid, host } = mount([EMPTY]);
  expect(updatePivot(grid, "data", BY_NAME).status).toBe("applied");

  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  expect(dialog.getAttribute("role")).toBe("alertdialog");
  expect(dialog.textContent).toContain(
    "There's already data in Data!$D$1:$D$5. Do you want to replace it?",
  );
  await answerDialog(host, "OK");

  expect(result(grid)?.status).toBe("ok");
  expect(cell(grid, 0, 3)).toBe("Row Labels");
  expect(cell(grid, 3, 3)).toBe("Cy");

  // One undo restores the empty report and the note.
  grid.undo();
  expect(grid.getPivots("data").find((pivot) => pivot.id === "names")?.rows).toEqual([]);
  expect(cell(grid, 3, 3)).toBe("note");
});

it("Cancel reverts the change and leaves nothing to redo", async () => {
  const { grid, host } = mount([EMPTY]);
  expect(updatePivot(grid, "data", BY_NAME).status).toBe("applied");
  await answerDialog(host, "Cancel");

  expect(grid.getPivots("data").find((pivot) => pivot.id === "names")?.rows).toEqual([]);
  expect(cell(grid, 3, 3)).toBe("note");
  grid.redo();
  expect(grid.getPivots("data").find((pivot) => pivot.id === "names")?.rows).toEqual([]);
});

it("refuses an output over another PivotTable and reverts the change", async () => {
  // Sum of Score in D1:D2, and a second pivot at D4, placed first, where
  // Name on rows would take the first one down to D5.
  const sums: PivotDefinition = { ...EMPTY, values: [{ field: 1, aggregation: "SUM" }] };
  const other: PivotDefinition = {
    ...BY_NAME,
    id: "other",
    name: "PivotTable2",
    anchor: { row: 3, col: 3 },
  };
  const { grid, host } = mount([other, sums], false);
  expect(result(grid)?.status).toBe("ok");
  expect(updatePivot(grid, "data", { ...sums, rows: [0] }).status).toBe("applied");

  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  expect(dialog.textContent).toContain(
    "A PivotTable report cannot overlap another PivotTable report.",
  );
  await answerDialog(host, "OK");
  expect(grid.getPivots("data").find((pivot) => pivot.id === "names")?.rows).toEqual([]);
  expect(result(grid)?.status).toBe("ok");
});

it("does not ask when the output places, or when a host sets the pivot", () => {
  const { grid, host } = mount([EMPTY]);
  grid.setPivot(BY_NAME, "data");
  // The host's change keeps #SPILL!, as before.
  expect(result(grid)?.error).toBe("#SPILL!");
  expect(host.querySelector(".sheetwrite-dialog")).toBeNull();
});
