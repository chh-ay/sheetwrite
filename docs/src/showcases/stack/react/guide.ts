import type { CellValue, Grid } from "@sheetwrite/core";

import type { StackApp } from "../stack-apps.js";

const sheet = "friday";
/** Zero-based, as friday.ts lays out the sheet. */
const GUESTS_EACH = { sheet, row: 1, col: 1 };
const MARTAS_FIRST_HOUR = 6;
const FREE = [4, 5, 6];
const OMAR = 11;
const omar = (from: number, to: number) => ({
  sheet,
  start: { row: OMAR, col: from },
  end: { row: OMAR, col: to },
});

const read = (grid: Grid, row: number, col: number) =>
  grid.store.getCell({ sheet, row, col }).resolved;
const one: CellValue = { kind: "literal", value: 1 };

export const PLANNER: StackApp = {
  claim: "You write the planner. The spreadsheet in it is already finished.",
  file: "Planner.tsx",
  packages: "@sheetwrite/react @sheetwrite/core",
  steps: [
    {
      title: "Marta can’t come tonight",
      hint: "The red squares are the hours without her. Give her shift to someone: press a name.",
      isDone: (grid) => FREE.some((row) => read(grid, row, MARTAS_FIRST_HOUR) === 1),
      result: "The hole is closed",
      why: "The button writes a 1 into nine cells. The squares, the people and the pay follow them.",
      lines: "function giveShift",
    },
    {
      title: "Omar stays until midnight",
      hint: "His shift is selected in the sheet. Pull its green corner two cells to the right.",
      isPull: true,
      start: (grid) => {
        grid.setSelection({ kind: "range", range: omar(5, 14) });
        // On a narrow screen the corner and midnight are farther right.
        grid.scrollToCell({ sheet, row: OMAR, col: 16 });
      },
      act: (grid) => {
        grid.applyTransaction({
          patches: [
            {
              op: "setRange",
              range: omar(15, 16),
              cells: [0, 1].map((colOffset) => ({ rowOffset: 0, colOffset, value: one })),
            },
          ],
        });
        grid.setSelection({ kind: "range", range: omar(5, 16) });
      },
      isDone: (grid) => read(grid, OMAR, 15) === 1,
      result: "He stays, and costs more",
      why: "Pulling, copying and undoing are part of the sheet.",
    },
    {
      title: "Now change a rule",
      hint: "One person serves 8 guests. That 8 is selected in the sheet: type 6 and press Enter.",
      start: (grid) => grid.setSelection({ kind: "cell", addr: GUESTS_EACH }),
      act: (grid) =>
        grid.applyTransaction({
          patches: [{ op: "set", addr: GUESTS_EACH, value: { kind: "literal", value: 6 } }],
        }),
      isDone: (grid) => read(grid, GUESTS_EACH.row, GUESTS_EACH.col) !== 8,
      result: "The evening is counted again",
      why: "The rules are formulas in the sheet. Your chart reads their results.",
      lines: "function useEvening",
      next: { label: "Undo it", act: (grid) => grid.undo() },
    },
  ],
  end: "Its picture and the evening’s data are two more files. Formulas, pulling, undo, and copy and paste with Excel came with the sheet.",
};
