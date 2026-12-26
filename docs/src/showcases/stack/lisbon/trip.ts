import type {
  CellScalar,
  Column,
  ConditionalFormatRule,
  DocumentOp,
  Grid,
  MergeRange,
  Range,
  SheetId,
  Style,
  Theme,
  Workbook,
} from "@sheetwrite/core";

import { fitSheet } from "../fit-sheet.js";

const DAYS = ["Friday", "Saturday", "Sunday", "Monday"];
const FIRST_HOUR = 8;
const HOURS = Array.from({ length: 14 }, (_, i) => FIRST_HOUR + i);
/** The title, and the days under it. */
const PLAN_HEADINGS = 2;

type Kind = "way" | "food" | "sight" | "rest";
interface Stop {
  readonly day: number;
  readonly hour: number;
  readonly hours: number;
  readonly what: string;
  readonly kind: Kind;
}

const stop = (day: number, hour: number, hours: number, what: string, kind: Kind): Stop => ({
  day,
  hour,
  hours,
  what,
  kind,
});
const stops: readonly Stop[] = [
  stop(0, 9, 3, "Flight to Lisbon", "way"),
  stop(0, 13, 2, "Lunch at the market", "food"),
  stop(0, 16, 3, "Walk in Alfama", "sight"),
  stop(0, 20, 2, "Dinner with music", "food"),
  stop(1, 8, 2, "Pastéis de nata", "food"),
  stop(1, 10, 3, "Belém Tower", "sight"),
  stop(1, 14, 4, "Beach at Cascais", "rest"),
  stop(1, 19, 2, "Fish by the sea", "food"),
  stop(2, 9, 2, "Tram 28", "way"),
  stop(2, 11, 2, "Castle", "sight"),
  stop(2, 14, 3, "Aquarium", "sight"),
  stop(2, 18, 3, "Sunset boat", "rest"),
  stop(3, 8, 2, "Breakfast", "food"),
  stop(3, 11, 2, "Presents", "rest"),
  stop(3, 15, 3, "Flight home", "way"),
];

const budget: readonly (readonly CellScalar[])[] = [
  ["What", "Each", "How many", "Total"],
  ["Flights", 128, 4, "=B2*C2"],
  ["Hotel, a night", 142, 3, "=B3*C3"],
  ["Dinners", 74, 3, "=B4*C4"],
  ["Tickets", 18, 12, "=B5*C5"],
  ["Boat", 39, 4, "=B6*C6"],
  ["Presents", 60, 1, "=B7*C7"],
  ["All", null, null, "=SUM(D2:D7)"],
];

const packing: readonly (readonly CellScalar[])[] = [
  ["Take along", "Who", "Packed"],
  ["Passports", "Ana", "Yes"],
  ["Tickets", "Ana", "Yes"],
  ["Sun cream", "Ben", "No"],
  ["Swimwear", "Everybody", "Yes"],
  ["Chargers", "Ben", "No"],
  ["Rain jackets", "Mia", "No"],
  ["Camera", "Mia", "Yes"],
  ["Books", "Everybody", "Yes"],
  ["First aid", "Ana", "No"],
];

export const FILE_NAME = "Lisbon.xlsx";
const [PLAN, BUDGET, PACKING] = ["plan", "budget", "packing"];
const ROWS = 40;

const area = (sheet: SheetId, top: number, bottom: number, left: number, right: number): Range => ({
  sheet,
  start: { row: top, col: left },
  end: { row: bottom, col: right },
});
const block_of = ({ day, hour, hours }: Stop): Range => {
  const top = PLAN_HEADINGS + hour - FIRST_HOUR;
  return area(PLAN, top, top + hours - 1, day + 1, day + 1);
};
const merges: MergeRange[] = stops.map((each) => {
  const { start, end } = block_of(each);
  return { r0: start.row, c0: start.col, r1: end.row, c1: end.col };
});

const colored = (fill: string, color: string): Style => ({
  font: { bold: true, color },
  fill: { solid: fill },
});
const HEADING = colored("#1f6f54", "#ffffff");
const GOOD = colored("#c9f1dc", "#053b26");
const OPEN = colored("#ffd3c7", "#4f1406");
const KINDS: Readonly<Record<Kind, Style>> = {
  way: colored("#cfe0ff", "#0c2461"),
  food: colored("#ffe1a6", "#4a3300"),
  sight: GOOD,
  rest: OPEN,
};
/** "Yes" and "No" have their colours by a rule, so that a changed word changes its colour. */
const packed_rule = (value: string, style: Style): ConditionalFormatRule => ({
  range: area(PACKING, 1, ROWS - 1, 2, 2),
  when: { kind: "equal", value },
  style,
});

/** The widths are proportions: the columns fill the sheet. */
const columns = (widths: readonly number[], formats: Readonly<Record<number, string>>): Column[] =>
  widths.map((width, col) => ({
    key: `column-${col}`,
    header: "",
    width,
    ...(formats[col] === undefined ? {} : { numberFormat: formats[col] }),
  }));

export const workbook: Workbook = {
  activeSheet: PLAN,
  sheets: [
    {
      id: PLAN,
      name: "Plan",
      rowCount: ROWS,
      columns: columns([84, 190, 190, 190, 190], { 0: "h:mm" }),
      merges,
    },
    {
      id: BUDGET,
      name: "Budget",
      rowCount: ROWS,
      columns: columns([170, 100, 100, 120], { 1: "$#,##0", 3: "$#,##0" }),
    },
    {
      id: PACKING,
      name: "Packing",
      rowCount: ROWS,
      columns: columns([190, 120, 100], {}),
      conditionalFormats: [packed_rule("Yes", GOOD), packed_rule("No", OPEN)],
    },
  ],
};

const text = (sheet: SheetId, row: number, col: number, content: CellScalar): DocumentOp => ({
  op: "set",
  addr: { sheet, row, col },
  value:
    typeof content === "string" && content.startsWith("=")
      ? { kind: "formula", src: content }
      : { kind: "literal", value: content },
});
const table = (sheet: SheetId, rows: readonly (readonly CellScalar[])[]): DocumentOp[] =>
  rows.flatMap((row, r) =>
    row.flatMap((content, col) => (content === null ? [] : [text(sheet, r, col, content)])),
  );
const look = (range: Range, style: Style): DocumentOp => ({ op: "setRangeStyle", range, style });

/** Writes the three sheets. No step to undo. */
export function fillSheets(grid: Grid): void {
  const patches: DocumentOp[] = [
    text(PLAN, 0, 0, "Four days in Lisbon"),
    look(area(PLAN, 0, 0, 0, DAYS.length), { font: { bold: true, size: 15 } }),
    ...DAYS.map((day, i) => text(PLAN, 1, i + 1, day)),
    look(area(PLAN, 1, 1, 0, DAYS.length), HEADING),
    ...HOURS.map((hour, i) => text(PLAN, PLAN_HEADINGS + i, 0, hour / 24)),
    ...stops.flatMap((each) => {
      const range = block_of(each);
      const alignment = { vertical: "top", wrapText: true } as const;
      return [
        text(PLAN, range.start.row, range.start.col, each.what),
        look(range, { ...KINDS[each.kind], alignment }),
      ];
    }),
    ...table(BUDGET, budget),
    look(area(BUDGET, 0, 0, 0, 3), HEADING),
    look(area(BUDGET, budget.length - 1, budget.length - 1, 0, 3), GOOD),
    ...table(PACKING, packing),
    look(area(PACKING, 0, 0, 0, 2), HEADING),
  ];
  grid.store.applyTransaction({ patches });
}

const PHONE = "(max-width: 43.999rem)";

const LARGE = "(min-width: 120rem) and (min-height: 70rem)";

/** A phone gets smaller text and less room for the row numbers, a very large window larger text. */
export function roomy(theme: Partial<Theme> | undefined): Partial<Theme> {
  const font = (size: string) => String(theme?.font).replace("13px", size);
  if (matchMedia(LARGE).matches) return { ...theme, rowHeight: 36, font: font("16px") };
  if (!matchMedia(PHONE).matches) return { ...theme, rowHeight: 28 };
  return { ...theme, font: font("11px"), rowHeight: 28, rowHeaderWidth: 28 };
}

/** Each column of the plan has room for its longest word; the others go to the next line. */
const LONGEST_WORDS = ["20:00", "Saturday.", "Saturday.", "Aquarium.", "Breakfast."];

/** Fits the three sheets to the page; a very small one leaves out Monday. An opened file's sheets scroll. */
export function fitSheets(grid: Grid): void {
  fitSheet(grid, [DAYS.length], LONGEST_WORDS, PLAN);
  fitSheet(grid, [], undefined, BUDGET);
  fitSheet(grid, [], undefined, PACKING);
}
