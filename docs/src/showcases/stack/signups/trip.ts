import {
  type CellScalar,
  type CellValue,
  type ChangeEvent,
  colToA1,
  type ConditionalFormatRule,
  type DocumentOp,
  type Grid,
  type Range,
  type SavedQuery,
  type Theme,
  type Workbook,
} from "@sheetwrite/core";

/** What the form asked, and what came in: also tests, and children who signed up twice. */
export const fields = ["sent", "id", "name", "class", "meal", "status", "browser"] as const;
type Field = (typeof fields)[number];
export type Line = Readonly<Record<Field, string>>;

const CHILDREN: readonly (readonly [name: string, group: string, meal: string, status?: string])[] =
  [
    ["test test", "4A", "V"],
    ["Mia Olsen", "4A", "P"],
    ["Noah Berg", "4A", "C"],
    ["Lena Fox", "4B", "V"],
    ["Emma Wolf", "4A", "P"],
    ["Emma Wolf", "4A", "P"],
    ["Tom Reed", "4B", "C"],
    ["Aisha Khan", "4B", "V"],
    ["Hugo Marin", "4A", "P"],
    ["Ben Carter", "4B", "P", "cancelled"],
    ["Sofia Rossi", "4A", "P"],
    ["Leo Novak", "4B", "C"],
    ["Leo Novak", "4B", "C"],
    ["Leo Novak", "4B", "C"],
    ["Yuki Sato", "4A", "V"],
    ["Test 2 (ignore)", "4B", "C"],
    ["Carlos Diaz", "4B", "P"],
    ["Ines Costa", "4A", "C"],
    ["Priya Nair", "4B", "V"],
    ["Kim Lund", "4A", "P", "cancelled"],
    ["Maya Cohen", "4B", "P"],
    ["Jonas Weber", "4A", "C"],
    ["Ella Smith", "4A", "V"],
    ["Ella Smith", "4A", "V"],
    ["Omar Haddad", "4B", "P"],
    ["Grace Hill", "4B", "C"],
    ["Farid Aziz", "4A", "P"],
    ["Anna Petrov", "4B", "V", "cancelled"],
    ["David Moss", "4A", "C"],
    ["test", "4A", "P"],
    ["Lucy Chen", "4B", "P"],
    ["Max Vogel", "4A", "C"],
  ];
const BROWSERS = ["Safari", "Chrome", "Firefox", "Chrome"] as const;
/** Four lines came in a day, in the order of their hours. */
const HOURS = [
  [7, 0],
  [9, 18],
  [13, 32],
  [18, 55],
] as const;
const twoDigits = (value: number) => String(value).padStart(2, "0");

export const lines: readonly Line[] = CHILDREN.map(([name, group, meal, status = "ok"], i) => {
  const [hour, minute] = HOURS[i % 4] ?? HOURS[0];
  const later = (minute + i * 7) % 60;
  return {
    sent: `06-${twoDigits(1 + Math.floor(i / 4))} ${twoDigits(hour)}:${twoDigits(later)}`,
    id: String(4711 + i * 3),
    name,
    class: group,
    meal,
    status,
    browser: BROWSERS[i % 4] ?? "Safari",
  };
});

const MEALS = [
  ["V", "Vegetables"],
  ["P", "Pasta"],
  ["C", "Chicken"],
] as const;

/** The two files that the queries read, by the names of their sources. */
export const files: Readonly<Record<string, string>> = {
  form: [fields, ...lines.map((line) => fields.map((field) => line[field]))].join("\n"),
  meals: [["code", "food"], ...MEALS].join("\n"),
};

export type Step = "tests" | "cancelled" | "once" | "meals";
export const switches: readonly { readonly step: Step; readonly title: string }[] = [
  { step: "tests", title: "Leave out tests" },
  { step: "cancelled", title: "Leave out who cancelled" },
  { step: "once", title: "Each child once" },
  { step: "meals", title: "Write the meals out" },
];
export const allSteps: ReadonlySet<Step> = new Set(switches.map(({ step }) => step));

/** The step that leaves a line out, if one does. */
export function leftOutBy(line: Line, on: ReadonlySet<Step>): Step | undefined {
  if (on.has("tests") && /test/i.test(line.name)) return "tests";
  if (on.has("cancelled") && line.status === "cancelled") return "cancelled";
  const first = lines.find(({ name }) => name === line.name);
  return on.has("once") && first !== line ? "once" : undefined;
}

const SHEET = "trip";
const [NAME, CLASS, MEAL, GAP, FOOD, NUMBER] = [0, 1, 2, 3, 4, 5];
const HEADINGS = 2;
const ROWS = 46;
const TABLE = "signups";
const textColumns = (names: readonly string[]) =>
  names.map((name) => ({ id: name, name, type: "text" as const }));

/** What the letters of the meals mean. */
const meals: SavedQuery = {
  id: "meals",
  name: "Meals",
  source: { kind: "csv", sourceId: "meals", columns: textColumns(["code", "food"]) },
  steps: [],
};
/** The query of the form's file; the app gives it its steps. */
export const signups = {
  id: "signups",
  name: "Sign-ups",
  source: { kind: "csv", sourceId: "form", columns: textColumns(fields) },
  output: {
    table: TABLE,
    tableName: "Signups",
    anchor: { sheet: SHEET, row: HEADINGS, col: NAME },
  },
} as const;

/** The steps that the workbook's own query has now, also after an undo. */
export function stepsIn(grid: Grid): ReadonlySet<Step> {
  const on = new Set<Step>();
  const query = grid.store.getWorkbook().queries?.find(({ id }) => id === signups.id);
  for (const step of query?.steps ?? []) {
    if (step.kind === "filter") on.add(step.predicate.kind === "not" ? "tests" : "cancelled");
    if (step.kind === "group") on.add("once");
    if (step.kind === "join") on.add("meals");
  }
  return on;
}

/** How many lines the query wrote into its table. */
export function childrenIn(grid: Grid): number | undefined {
  const table = grid.store.getWorkbook().sheets[0]?.tables?.find(({ id }) => id === TABLE);
  return table && table.range.end.row - table.range.start.row;
}

/**
 * A query and the table it fills change in two steps, one after the other. One
 * press of Ctrl+Z takes back both, and leaves the table that the page began with.
 */
export function undoTogether(grid: Grid, { commitReason, transaction }: ChangeEvent): void {
  const has = (test: (patch: DocumentOp) => boolean) => transaction.patches.some(test);
  if (commitReason === "undo" && has(({ op }) => op === "removeTable")) {
    queueMicrotask(() => grid.redo());
  } else if (
    commitReason === "undo" &&
    has((patch) => patch.op === "updateTable" && patch.patch.range !== undefined)
  ) {
    queueMicrotask(() => grid.undo());
  } else if (commitReason === "redo" && has(({ op }) => op === "setQuery")) {
    queueMicrotask(() => grid.redo());
  }
}

const area = (first: number, last: number, col: number, lastCol = col): Range => ({
  sheet: SHEET,
  start: { row: first, col },
  end: { row: last, col: lastCol },
});

export function workbookWith(query: SavedQuery): Workbook {
  /** The widths are proportions: the columns fill the sheet. */
  const widths = [215, 95, 185, 24, 155, 67];
  return {
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "Class trip",
        rowCount: ROWS,
        columns: widths.map((width, col) => ({ key: `c${col}`, header: colToA1(col), width })),
        activeCell: { row: HEADINGS + 1, col: NAME },
      },
    ],
    queries: [meals, query],
  };
}
/** The columns that a small screen leaves out, the first one first. */
export const leaving = [GAP, CLASS];

const TOTAL = HEADINGS + 1 + MEALS.length;
const formula = (src: string): CellValue => ({ kind: "formula", src });
const column = (cells: Readonly<Record<number, CellValue | CellScalar>>) =>
  Array.from({ length: ROWS }, (_, row) => cells[row] ?? null);

/** The meals to order, which count what the query brings. */
export const data = {
  rowCount: ROWS,
  columns: {
    c0: column({ 0: "Class trip, June 12" }),
    c4: column({
      [HEADINGS]: "Meals to order",
      ...Object.fromEntries(MEALS.map(([, food], i) => [HEADINGS + 1 + i, food])),
      [TOTAL]: "All children",
    }),
    c5: column({
      ...Object.fromEntries(
        MEALS.map((_, i) => {
          const row = HEADINGS + 1 + i;
          return [row, formula(`=COUNTIF(C$4:C$${ROWS},E${row + 1})`)];
        }),
      ),
      [TOTAL]: formula(`=COUNTA(A4:A${ROWS})`),
    }),
  },
};

const always = { kind: "formula", source: "=TRUE" } as const;
/** The sheet's colours: rules, which stay when the query writes its cells again. */
export function colors(isDark: boolean): DocumentOp[] {
  const heading = { fill: { solid: "#1f6f54" }, font: { color: "#ffffff", bold: true } };
  const conditionalFormats: ConditionalFormatRule[] = [
    { range: area(HEADINGS, HEADINGS, NAME, MEAL), when: always, style: heading },
    { range: area(HEADINGS, HEADINGS, FOOD, NUMBER), when: always, style: heading },
    {
      range: area(TOTAL, TOTAL, FOOD, NUMBER),
      when: always,
      style: { fill: { solid: isDark ? "#17352a" : "#e3f3ea" }, font: { bold: true } },
    },
    {
      range: area(HEADINGS + 1, ROWS - 1, NAME, MEAL),
      when: { kind: "formula", source: `=ISNUMBER(SEARCH("test",$A4))` },
      style: {
        fill: { solid: isDark ? "#4a2018" : "#ffd9cf" },
        font: { color: isDark ? "#ffb7a6" : "#9c2a12" },
      },
    },
    {
      range: area(HEADINGS + 1, ROWS - 1, NAME, MEAL),
      when: { kind: "formula", source: `=AND($A4<>"",COUNTIF($A$4:$A4,$A4)>1)` },
      style: {
        fill: { solid: isDark ? "#473a12" : "#ffecb0" },
        font: { color: isDark ? "#ffe08a" : "#6b4a00" },
      },
    },
  ];
  const title = { font: { bold: true, size: isSmall ? 13 : 16 } };
  return [
    { op: "setSheetMeta", sheet: SHEET, patch: { conditionalFormats } },
    { op: "setRangeStyle", range: area(0, 0, NAME), style: title },
  ];
}

const isSmall = matchMedia("(max-width: 43.999rem)").matches;
const isLarge = matchMedia("(min-width: 120rem) and (min-height: 70rem)").matches;
/** A phone has no room for row numbers; a very large window has larger text. */
export const look = (theme?: Partial<Theme>): Partial<Theme> => ({
  ...theme,
  rowHeight: isLarge ? 34 : 28,
  ...(isLarge ? { font: String(theme?.font).replace("13px", "16px") } : {}),
  ...(isSmall ? { rowHeaderWidth: 0 } : {}),
});
