/** The plan that the two people share, and what a change to it says. */
import {
  type CellScalar,
  type CellValue,
  createGrid,
  type DocumentOp,
  type WorkbookSnapshot,
} from "@sheetwrite/core";

import { entry, MIDDLE, pageGridTheme, QUIET } from "./page-sheet.js";

export type PersonKey = "mine" | "hers";

export const SHEET = "stall";
export const DOCUMENT = "stall";
export const FIRST_VERSION = 1;
/** What each line plans to sell, and how much of it each of the two brings. */
export const LINES: readonly (readonly [name: string, mine: number, hers: number])[] = [
  ["Bread", 40, 20],
  ["Cheese", 12, 8],
  ["Apples", 60, 30],
  ["Honey", 10, 15],
  ["Flowers", 24, 0],
  ["Eggs", 30, 30],
];
const COLUMN_COUNT = 4;
export const MINE_COLUMN = 1;
export const HERS_COLUMN = 2;
const TOGETHER_COLUMN = 3;

/* ── The plan ───────────────────────────────────────────────────────── */

/** The first version of the document, as a server would keep it. */
export async function firstDocument(
  host: HTMLElement,
  top: number,
  width: number,
): Promise<WorkbookSnapshot> {
  // The plan stands in the page's own rows, so B in the formula is the B above it.
  const total = top + LINES.length + 1;
  const plan: (string | number)[][] = [
    ["Saturday", "You", "Ana", "Together"],
    ...LINES.map(([name, mine, hers], line) => {
      const row_number = top + line + 2;
      return [name, mine, hers, `=B${row_number}+C${row_number}`];
    }),
    ["Total", ...["B", "C", "D"].map((col) => `=SUM(${col}${top + 2}:${col}${total})`)],
  ];
  const maker = await createGrid(host, {
    workbook: {
      activeSheet: SHEET,
      sheets: [
        {
          id: SHEET,
          name: "Stall",
          rowCount: top + plan.length,
          columns: Array.from({ length: COLUMN_COUNT }, (_, col) => ({
            key: `c${col}`,
            header: "",
            width,
            cellStyle: { alignment: MIDDLE.alignment },
          })),
        },
      ],
    },
    theme: pageGridTheme(),
    config: QUIET,
  });
  maker.applyRemoteOperations([
    ...plan.flatMap((line, row) =>
      line.map((content, col) => entry(SHEET, top + row, col, content)),
    ),
    ...[top, total].map((row): DocumentOp => ({
      op: "setRangeStyle",
      range: { sheet: SHEET, start: { row, col: 0 }, end: { row, col: TOGETHER_COLUMN } },
      style: { font: { bold: true } },
    })),
    {
      op: "setRangeStyle",
      range: {
        sheet: SHEET,
        start: { row: top, col: MINE_COLUMN },
        end: { row: total, col: TOGETHER_COLUMN },
      },
      style: { alignment: { horizontal: "right" } },
    },
  ]);
  const first = { ...maker.exportSnapshot(), documentId: DOCUMENT, version: FIRST_VERSION };
  maker.destroy();
  return first;
}

/* ── What somebody wrote ────────────────────────────────────────────── */

/** A changed cell. Its row counts from the plan's first row. */
export interface CellEdit {
  readonly row: number;
  readonly col: number;
  readonly content: CellScalar;
}

export function contentOf(value: CellValue): CellScalar {
  if (value.kind === "literal") return value.value;
  return value.kind === "formula" ? value.src : value.error;
}

export function editsOf(operations: readonly DocumentOp[], top: number): CellEdit[] {
  return operations.flatMap((each) =>
    each.op === "set"
      ? [{ row: each.addr.row - top, col: each.addr.col, content: contentOf(each.value) }]
      : [],
  );
}
