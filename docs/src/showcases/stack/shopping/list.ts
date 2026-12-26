import {
  type CellAddress,
  type CellScalar,
  createGrid,
  type DocumentOp,
  type Grid,
} from "@sheetwrite/core";

import type { SharedDocument, SharedSheetOptions } from "../../shared-sheet.js";
import { siteColorScheme, siteGridTheme } from "../../site-grid-theme.js";
import { focusSheet } from "../fit-sheet.js";

const SHEET = "list";
export const THINGS: readonly (readonly [name: string, amount: string])[] = [
  ["Milk", "2 l"],
  ["Eggs", "12"],
  ["Bread", "2"],
  ["Apples", "1 kg"],
  ["Cheese", "300 g"],
  ["Bananas", "6"],
  ["Carrots", "1 kg"],
  ["Tomatoes", "8"],
  ["Fish", "4"],
  ["Coffee", "500 g"],
  ["Juice", "3"],
  ["Honey", "1"],
];
const LAST = THINGS.length - 1;

const [WHO, AMOUNT] = [1, 2];
/** The widths are proportions: the columns fill the sheet. */
const COLUMNS = [
  { key: "what", header: "What", width: 44 },
  { key: "who", header: "Who has it", width: 32 },
  {
    key: "amount",
    header: "How much",
    width: 24,
    cellStyle: { alignment: { horizontal: "right" as const } },
  },
];
const area = (from: number, to: number) => ({
  sheet: SHEET,
  start: { row: 0, col: from },
  end: { row: LAST, col: to },
});

const literal = (value: CellScalar) => ({ kind: "literal" as const, value });

/** The list as the server has it before anybody goes shopping. */
export const firstList: SharedDocument = {
  schemaVersion: 2,
  documentId: "shopping",
  version: 0,
  workbook: { activeSheet: SHEET },
  sheets: [
    {
      id: SHEET,
      name: "Shopping",
      order: 0,
      rowCount: THINGS.length,
      columns: COLUMNS,
      validationRules: [
        {
          id: "who",
          range: area(WHO, WHO),
          condition: { kind: "list", values: ["You", "Sam"] },
          policy: "reject",
          helpText: "Choose You or Sam.",
        },
      ],
      cells: [
        {
          startRow: 0,
          startCol: 0,
          rowCount: THINGS.length,
          colCount: COLUMNS.length,
          cells: THINGS.flatMap(([name, amount], row) => [
            { rowOffset: row, colOffset: 0, value: literal(name) },
            { rowOffset: row, colOffset: AMOUNT, value: literal(amount) },
          ]),
        },
      ],
    },
  ],
};

/* ── One person's sheet ─────────────────────────────────────────────── */

const PHONE = "(max-width: 43.999rem)";

/** Shows the list in `host`, as the document of one person. */
export const openList =
  (host: HTMLElement, onChange: () => void): SharedSheetOptions["openGrid"] =>
  async (snapshot, chosen) => {
    const grid = await createGrid(host, {
      snapshot,
      presentation: "data-grid",
      config: { toolbar: false, tabs: false, freezeBars: false },
    });
    dress(grid, host);
    if (chosen !== undefined) grid.setSelection({ kind: "cell", addr: chosen });
    grid.on("change", onChange);
    return grid;
  };

/** Colours, widths and height: each person's own, so nothing of it goes to the server. */
export function dress(grid: Grid, host: HTMLElement): void {
  const is_phone = matchMedia(PHONE).matches;
  const is_dark = siteColorScheme() === "dark";
  const row_height = is_phone ? 28 : 34;
  grid.replaceTheme({
    ...siteGridTheme(host),
    rowHeight: row_height,
    ...(is_phone ? { rowHeaderWidth: 0 } : {}),
  });
  const { headerHeight, rowHeaderWidth } = grid.getTheme();
  const border = host.offsetHeight - host.clientHeight;
  host.style.height = `${headerHeight + THINGS.length * row_height + border}px`;
  grid.applyRemoteOperations([
    ...widths(host.clientWidth - rowHeaderWidth, is_phone),
    colors(is_dark),
  ]);
}

function widths(room: number, is_phone: boolean): DocumentOp[] {
  // A phone has no room for "How much" beside a second list.
  const shown = is_phone ? COLUMNS.slice(0, AMOUNT) : COLUMNS;
  const total = shown.reduce((sum, { width }) => sum + width, 0);
  const others = shown.slice(1).map(({ width }) => Math.floor((room * width) / total));
  const first = room - others.reduce((sum, width) => sum + width, 0);
  return COLUMNS.map((_, col) => {
    const width = [first, ...others][col];
    const patch = width === undefined ? { visible: false } : { visible: true, width };
    return { op: "setColumn", sheet: SHEET, col, patch };
  });
}

function colors(is_dark: boolean): DocumentOp {
  const line = (who: string, fill: string, color: string) => ({
    range: area(0, AMOUNT),
    when: { kind: "formula" as const, source: `=$B1="${who}"` },
    style: { fill: { solid: fill }, font: { bold: true, color } },
  });
  const conditionalFormats = is_dark
    ? [line("You", "#1b2d52", "#cfe0ff"), line("Sam", "#4a2115", "#ffd3c2")]
    : [line("You", "#cfe0ff", "#0c2461"), line("Sam", "#ffd9c9", "#5a1a06")];
  return { op: "setSheetMeta", sheet: SHEET, patch: { conditionalFormats } };
}

/* ── What stands in it ──────────────────────────────────────────────── */

const cellOf = (thing: number): CellAddress => ({ sheet: SHEET, row: thing, col: WHO });

/** Who has each thing, as this sheet says it. */
export const whoHas = (grid: Grid): string[] =>
  THINGS.map((_, thing) => grid.getCellText(cellOf(thing)));

/** Whether every cell of the two sheets is the same. */
export const isSameList = (one: Grid, other: Grid): boolean =>
  THINGS.every((_, row) =>
    COLUMNS.every((_, col) => {
      const addr = { sheet: SHEET, row, col };
      return one.store.getCell(addr).resolved === other.store.getCell(addr).resolved;
    }),
  );

export function setWho(grid: Grid, thing: number, who: string | null): void {
  grid.applyTransaction({ patches: [{ op: "set", addr: cellOf(thing), value: literal(who) }] });
}

/** Selects the thing's cell and gives it the keyboard, also for Ctrl+Z. */
export function goTo(grid: Grid, thing: number): void {
  grid.setSelection({ kind: "cell", addr: cellOf(thing) });
  focusSheet();
}

/* ── Sam goes shopping ──────────────────────────────────────────────── */

const SAM_TAKES = ["Bread", "Fish", "Bananas", "Juice", "Tomatoes"];
const SAM_EVERY_MS = 5_000;

/** Sam takes a thing now and then, until somebody uses his sheet. Returns a function that stops him. */
export function sendSam(sheet: HTMLElement, gridOf: () => Grid | undefined): () => void {
  const takes = [...SAM_TAKES];
  const work = setInterval(() => {
    const grid = gridOf();
    if (document.hidden || grid === undefined) return;
    const thing = THINGS.findIndex(([name]) => name === takes[0]);
    takes.shift();
    if (thing < 0) clearInterval(work);
    else if (whoHas(grid)[thing] === "") setWho(grid, thing, "Sam");
  }, SAM_EVERY_MS);
  const stop = () => clearInterval(work);
  // A click, not a pointer that goes down: a finger that scrolls past doesn't use the sheet.
  for (const event of ["click", "keydown"]) {
    sheet.addEventListener(event, stop, { capture: true, once: true });
  }
  return stop;
}
