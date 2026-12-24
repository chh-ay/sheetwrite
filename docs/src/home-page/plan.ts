/**
 * The sales plan of the home page: its cells, and where each part of the
 * first sheet stands in the page's three layouts. The route renders the same
 * plan as text for the first paint, so this module needs neither the grid nor
 * a browser.
 */
import type { ChartDefinition, Range, SheetId } from "@sheetwrite/core";

import type { PageKind } from "./page-sheet.js";

export const HOME_LEAD =
  "Excel’s formulas, pivot tables, charts and .xlsx files, in a grid you add to your app. Your data stays in your app and on your server.";
export const HOME_HINT = "Change a number, and this follows.";
export const HOME_SENTENCE = "West sold 140 units at $48. All regions together made $21,808.";
export const FIRST_GRID_HREF = "/docs/start/first-grid/";
export const PACKAGE_MANAGERS = ["npm", "pnpm", "yarn", "bun"] as const;
const PACKAGE = "@sheetwrite/core";
export const INSTALL_COMMAND = `npm install ${PACKAGE}`;
const DOLLARS = "$#,##0";

export type PlanContent = string | number | null;
/** Formulas count from the plan's own first row. */
export const PLAN_ROWS: readonly (readonly PlanContent[])[] = [
  ["Region", "Units", "Price", "Revenue"],
  ["North", 128, 42, "=B2*C2"],
  ["West", 140, 48, "=B3*C3"],
  ["South", 112, 44, "=B4*C4"],
  ["East", 104, 46, "=B5*C5"],
  ["Total", "=SUM(B2:B5)", null, "=SUM(D2:D5)"],
];
/** The same rows as the reader sees them. */
export const PLAN_TEXT: readonly (readonly string[])[] = [
  ["Region", "Units", "Price", "Revenue"],
  ["North", "128", "$42", "$5,376"],
  ["West", "140", "$48", "$6,720"],
  ["South", "112", "$44", "$4,928"],
  ["East", "104", "$46", "$4,784"],
  ["Total", "484", "", "$21,808"],
];
export const PLAN_COLUMNS = 4;
/** The number that "Follow your edit" is about: the units of the West. */
export const WEST_UNITS = { row: 2, col: 1 } as const;

export const isFormula = (content: unknown): content is string =>
  typeof content === "string" && content.startsWith("=");

/** The plan's formulas, by their place in it. */
export const PLAN_FORMULAS = PLAN_ROWS.flatMap((line, row) =>
  line.flatMap((content, col) => (isFormula(content) ? [{ row, col }] : [])),
);

/** Moves the references of one of the plan's formulas down by `rows`, or up when negative. */
export const moveFormula = (source: string, rows: number): string =>
  source.replaceAll(
    /([A-D])(\d+)/g,
    (_, letter: string, row: string) => `${letter}${Number(row) + rows}`,
  );

export interface Cell {
  readonly row: number;
  readonly col: number;
}

/** `B9`, for the few columns of the first sheet that have one letter. */
export const cellName = ({ row, col }: Cell): string =>
  `${String.fromCharCode(65 + col)}${row + 1}`;
export const cellOf = (name: string): Cell => ({
  row: Number(name.slice(1)) - 1,
  col: name.charCodeAt(0) - 65,
});
/** The range that `A1:F5` or `B9` names. */
export function rangeOf(sheet: SheetId, name: string): Range {
  const [first = name, last = first] = name.split(":");
  return { sheet, start: cellOf(first), end: cellOf(last) };
}
export const firstCell = (name: string): string => name.split(":")[0] ?? name;

export interface SheetLayout {
  readonly rows: number;
  /** The row at which the plan starts, counted from 0. */
  readonly plan: number;
  readonly title: string;
  readonly titleSize: number;
  readonly lead: string;
  readonly leadSize: number;
  readonly go: string;
  readonly manager: string;
  readonly copy: string;
  readonly command: string;
  readonly sentence: string;
  readonly sentenceSize: number;
  readonly hint: string;
  readonly chart: {
    readonly row: number;
    readonly col: number;
    readonly rows: number;
    /** Every column up to the window's edge, when left out. */
    readonly columns?: number;
  };
}

/** Which cells each part takes. styles/home/sheet.css gives the text of the first paint the same places. */
export const SHEET_LAYOUTS: Readonly<Record<PageKind, SheetLayout>> = {
  wide: {
    rows: 25,
    plan: 6,
    title: "A1:F5",
    titleSize: 60,
    lead: "G1:L3",
    leadSize: 18,
    go: "G4:H5",
    manager: "I4:J4",
    copy: "K4:L4",
    command: "I5:L5",
    sentence: "A14:F15",
    sentenceSize: 20,
    hint: "A16:F16",
    chart: { row: 6, col: 6, rows: 16 },
  },
  narrow: {
    rows: 33,
    plan: 13,
    title: "A1:F4",
    titleSize: 48,
    lead: "A5:F7",
    leadSize: 17,
    go: "A8:B9",
    manager: "C8:D8",
    copy: "E8:F8",
    command: "C9:F9",
    sentence: "A30:F31",
    sentenceSize: 19,
    hint: "A32:F32",
    chart: { row: 20, col: 0, rows: 9, columns: 6 },
  },
  phone: {
    rows: 33,
    plan: 13,
    title: "A1:D3",
    titleSize: 34,
    lead: "A4:D7",
    leadSize: 17,
    go: "A8:D9",
    manager: "A10:B11",
    copy: "C10:D11",
    command: "A12:D12",
    sentence: "A30:D32",
    sentenceSize: 18,
    hint: "A33:D33",
    chart: { row: 20, col: 0, rows: 9, columns: 4 },
  },
};
export const MERGED_PARTS = [
  "title",
  "lead",
  "go",
  "manager",
  "copy",
  "command",
  "sentence",
  "hint",
] as const;

/** What every cell of the first sheet holds, by its name. */
export function sheetCells(layout: SheetLayout): Map<string, PlanContent> {
  const plan = (row: number, col: number): string => cellName({ row: layout.plan + row, col });
  const manager = firstCell(layout.manager);
  const cells = new Map<string, PlanContent>([
    [firstCell(layout.title), "A spreadsheet,\ninside your app"],
    [firstCell(layout.lead), HOME_LEAD],
    [firstCell(layout.go), "Build your first grid"],
    [manager, PACKAGE_MANAGERS[0]],
    [firstCell(layout.copy), "Copy"],
    [
      firstCell(layout.command),
      `=${manager}&IF(${manager}="npm"," install "," add ")&"${PACKAGE}"`,
    ],
    [
      firstCell(layout.sentence),
      `="West sold "&${plan(WEST_UNITS.row, WEST_UNITS.col)}&" units at "&TEXT(${plan(2, 2)},"${DOLLARS}")&". All regions together made "&TEXT(${plan(5, 3)},"${DOLLARS}")&"."`,
    ],
    [firstCell(layout.hint), HOME_HINT],
  ]);
  for (const [row, line] of PLAN_ROWS.entries()) {
    for (const [col, content] of line.entries()) {
      if (content === null) continue;
      cells.set(plan(row, col), isFormula(content) ? moveFormula(content, layout.plan) : content);
    }
  }
  return cells;
}

export interface PlanChartOptions {
  readonly sheet: SheetId;
  readonly layout: SheetLayout;
  readonly width: number;
  readonly rowHeight: number;
  readonly unit: number;
  readonly color: string;
}

/** The chart of revenue by region. */
export function planChart(options: PlanChartOptions): ChartDefinition {
  const { sheet, layout, width, rowHeight: row_height, unit, color } = options;
  const column = (col: number, first: number, last: number): Range => ({
    sheet,
    start: { row: layout.plan + first, col },
    end: { row: layout.plan + last, col },
  });
  return {
    id: "revenue",
    kind: "column",
    title: "Revenue by region",
    legend: "none",
    gapWidth: 150,
    text: { size: Math.round(9.5 * unit) },
    titleText: { size: Math.round(13 * unit) },
    anchor: {
      row: layout.chart.row,
      col: layout.chart.col,
      offsetX: 0,
      offsetY: 0,
      width,
      height: layout.chart.rows * row_height,
    },
    series: [
      {
        nameRange: column(3, 0, 0),
        values: column(3, 1, 4),
        categories: column(0, 1, 4),
        fill: color,
      },
    ],
  };
}
