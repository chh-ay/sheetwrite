import type {
  CellScalar,
  CellValue,
  Column,
  ConditionalFormatRule,
  Grid,
  Range,
  Store,
  Workbook,
} from "@sheetwrite/core";

/*
 * A company's cash over two years. "Plan" is the model; "Runs" calculates it
 * 1,000 times, each row with its own luck from "Luck". A run that is out of cash
 * stays out, even when new money arrives later.
 */

export const RUNS = 1000;
export const MONTHS = 24;

const NAMES = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
export const months = Array.from(
  { length: MONTHS },
  (_, month) => `${NAMES[month % 12]} ${27 + Math.floor(month / 12)}`,
);

/** The columns before the months. */
const LEFT = 4;
const letter = (index: number): string =>
  index < 26 ? String.fromCharCode(65 + index) : `A${letter(index - 26)}`;
/** A month's column on the sheet "Plan". */
const on = (month: number): string => letter(LEFT + month);
/** A month's column on the sheets "Runs" and "Luck", where column A counts the runs. */
const at = (month: number): string => letter(1 + month);
const run = (month: number): string => `Runs!${at(month)}:${at(month)}`;

/** What the company chooses, from B2 down. */
const choices: [label: string, value: CellScalar, format: string][] = [
  ["Cash today", 620_000, "#,##0"],
  ["New money", 500_000, "#,##0"],
  ["… arrives in", "Nov 27", "@"],
  ["Price per customer", 59, "#,##0"],
  ["New customers a month", 118, "#,##0"],
  ["Customers who leave", 0.034, "0.0%"],
  ["New people a month", 0.5, "0.00"],
  ["Cost of a person", 6_900, "#,##0"],
  ["Other costs", 14_000, "#,##0"],
  ["Revenue varies by", 0.16, "0%"],
];
const ARRIVES = { sheet: "plan", row: 3, col: 1 };

/** What follows from it, month by month. Text that starts with "=" is a formula. */
const lines: [label: string, cell: (month: number) => CellScalar, format: string][] = [
  ["Customers", (m) => (m === 0 ? 640 : `=${on(m - 1)}2*(1-$B$7)+$B$6`), "#,##0"],
  ["People", (m) => (m === 0 ? 9 : `=${on(m - 1)}3+$B$8`), "0.0"],
  ["Revenue", (m) => `=${on(m)}2*$B$5`, "#,##0"],
  ["Costs", (m) => `=${on(m)}3*$B$9+$B$10`, "#,##0"],
  ["Profit", (m) => `=${on(m)}4-${on(m)}5`, "#,##0"],
  ["New money", (m) => `=IF($B$4=${on(m)}$1,$B$3,0)`, "#,##0;;"],
  ["Cash, best 10%", (m) => `=PERCENTILE(${run(m)},0.9)`, "#,##0"],
  ["Cash, middle", (m) => `=MEDIAN(${run(m)})`, "#,##0"],
  ["Cash, worst 10%", (m) => `=PERCENTILE(${run(m)},0.1)`, "#,##0"],
  ["Runs with cash left", (m) => `=COUNTIF(${run(m)},">=0")/${RUNS}`, "0.0%"],
];
const LAST = lines.length;

const plan: CellScalar[][] = [
  ["What we choose", null, null, "What follows", ...months],
  ...lines.map(([label, cell], index) => [
    ...(choices[index]?.slice(0, 2) ?? []),
    null,
    label,
    ...months.map((_, month) => cell(month)),
  ]),
];

/** Each run's cash at the end of each month. */
const runs: CellScalar[][] = Array.from({ length: RUNS }, (_, index) => {
  const row = index + 2;
  return months.map((_, m) => {
    const flow = `Plan!${on(m)}$4*(1+Plan!$B$11*Luck!${at(m)}${row})-Plan!${on(m)}$5+Plan!${on(m)}$7`;
    if (m === 0) return `=Plan!$B$2+${flow}`;
    const before = `${at(m - 1)}${row}`;
    return `=IF(${before}<0,${before},${before}+${flow})`;
  });
});

/** Random, but the same on each visit. A good month makes the next one likely good. */
const luck: CellScalar[][] = (() => {
  let state = 21;
  const random = () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
  };
  const normal = () => Math.sqrt(-2 * Math.log(1 - random())) * Math.cos(2 * Math.PI * random());
  return Array.from({ length: RUNS }, () => {
    let value = 0;
    return months.map(() => (value = Math.round((value * 0.88 + normal() * 0.75) * 1000) / 1000));
  });
})();

const isFormula = (content: CellScalar): content is string =>
  typeof content === "string" && content.startsWith("=");
const value = (content: CellScalar): CellValue =>
  isFormula(content) ? { kind: "formula", src: content } : { kind: "literal", value: content };

const cells = (row: number, col: number, toRow = row, toCol = col, sheet = "plan"): Range => ({
  sheet,
  start: { row, col },
  end: { row: toRow, col: toCol },
});

const isNarrow = matchMedia("(max-width: 44rem)").matches;
const monthWidth = Math.max(78, Math.floor((innerWidth - 500) / MONTHS));
const monthColumns = (width: number, numberFormat: string): Column[] =>
  months.map((header, month) => ({ key: `m${month}`, header, width, numberFormat }));
const planColumns: Column[] = [
  { key: "choice", header: "", width: 172 },
  { key: "value", header: "", width: 78 },
  { key: "gap", header: "", width: 20 },
  { key: "line", header: "", width: 162 },
  ...monthColumns(monthWidth, "#,##0"),
];

const conditionalFormats: ConditionalFormatRule[] = [
  {
    range: cells(5, LEFT, 9, LEFT + MONTHS - 1),
    when: { kind: "lessThan", value: 0 },
    style: { font: { color: "#d8361f" } },
  },
  {
    range: cells(LAST, LEFT, LAST, LEFT + MONTHS - 1),
    when: {
      kind: "colorScale",
      points: [
        { type: "number", value: 0.6, color: "#ff8a66" },
        { type: "number", value: 0.85, color: "#ffe08a" },
        { type: "number", value: 1, color: "#7fe0b4" },
      ],
    },
    style: { font: { color: "#0d1f17" } },
  },
];

/** A sheet with a row for each run, under the months. */
const byRun = (width: number, numberFormat: string) => ({
  rowCount: 1 + RUNS,
  columns: [{ key: "run", header: "", width: 64 }, ...monthColumns(width, numberFormat)],
  frozenRows: 1,
  frozenCols: 1,
});

export const workbook: Workbook = {
  activeSheet: "plan",
  sheets: [
    {
      id: "plan",
      name: "Plan",
      rowCount: plan.length,
      columns: planColumns,
      frozenRows: 1,
      frozenCols: isNarrow ? 0 : LEFT,
      activeCell: { row: 7, col: 1 },
      conditionalFormats,
      validationRules: [
        {
          id: "month",
          range: cells(ARRIVES.row, ARRIVES.col),
          condition: { kind: "list", values: months },
          policy: "reject",
          helpText: "Choose one of the plan's months.",
        },
        ...[cells(1, 1, 2, 1), cells(4, 1, choices.length, 1)].map((range, index) => ({
          id: `number-${index}`,
          range,
          condition: { kind: "number" as const },
          policy: "reject" as const,
          helpText: "The plan needs a number here.",
        })),
      ],
    },
    { id: "runs", name: "Runs", ...byRun(82, "#,##0") },
    { id: "luck", name: "Luck", ...byRun(64, "0.00") },
  ],
};

export const data = {
  rowCount: plan.length,
  columns: Object.fromEntries(
    planColumns.map(({ key }, col) => [key, plan.map((row) => value(row[col] ?? null))]),
  ),
};

/** Fills the two other sheets, and gives the first one its formats. No step to undo. */
export function prepare({ store }: Grid): void {
  const heading = { font: { bold: true }, alignment: { horizontal: "right" as const } };
  for (const [sheet, rows] of Object.entries({ luck, runs })) {
    const formulas: [number, string][] = [];
    const values = [["Run", ...months], ...rows.map((row, index) => [index + 1, ...row])]
      .flat()
      .map((content, index) => {
        if (!isFormula(content)) return content;
        formulas.push([index, content]);
        return null;
      });
    const block = { rowCount: 1 + RUNS, colCount: 1 + MONTHS, values, formulas };
    store.applyTransaction({
      patches: [
        { op: "setBlock", range: cells(0, 0, RUNS, MONTHS, sheet), block },
        { op: "setRangeStyle", range: cells(0, 0, 0, MONTHS, sheet), style: heading },
      ],
    });
  }
  store.applyTransaction({
    patches: [
      {
        op: "setRangeStyle",
        range: cells(0, 0, 0, LEFT - 1),
        style: { font: { bold: true } },
      },
      { op: "setRangeStyle", range: cells(0, LEFT, 0, LEFT + MONTHS - 1), style: heading },
      ...choices.map(([, , code], index) => ({
        op: "setRangeStyle" as const,
        range: cells(index + 1, 1),
        style: {
          font: { color: "#2f74ea" },
          numberFormat: { code },
          alignment: { horizontal: "right" as const },
        },
      })),
      ...lines.map(([, , code], index) => ({
        op: "setRangeStyle" as const,
        range: cells(index + 1, LEFT, index + 1, LEFT + MONTHS - 1),
        style: { numberFormat: { code } },
      })),
    ],
  });
}

/** The month in which the new money arrives, as a change of its cell. */
export const arriveIn = (month: number) => ({
  patches: [{ op: "set" as const, addr: ARRIVES, value: value(months[month] ?? null) }],
});

export interface Outcome {
  /** Cash today, before the first month. */
  readonly today: number;
  /** Each run's cash, 24 months after 24 months. */
  readonly cash: Float64Array;
  /** The first month in which each run is out of cash, or 24. */
  readonly ends: Uint8Array;
  /** The share of runs with cash left at the end. */
  readonly left: number;
  readonly newMoney: number;
  /** The month it arrives in, or -1. */
  readonly arrives: number;
}

/** Reads what the picture shows: 24,000 results of "Runs", and four cells of "Plan". Null after an error. */
export function readOutcome(store: Store): Outcome | null {
  const columns = months.map((_, month) => 1 + month);
  const results = store.getDataWindow?.("runs", { start: 1, end: 1 + RUNS }, columns).values ?? [];
  const cash = Float64Array.from(results, Number);
  if (cash.some(Number.isNaN)) return null;
  const ends = Uint8Array.from({ length: RUNS }, (_, index) => {
    const end = cash.subarray(index * MONTHS, (index + 1) * MONTHS).findIndex((left) => left < 0);
    return end < 0 ? MONTHS : end;
  });
  const read = (row: number, col: number) => store.getCell({ sheet: "plan", row, col }).resolved;
  return {
    today: Number(read(1, 1)),
    cash,
    ends,
    left: Number(read(LAST, LEFT + MONTHS - 1)),
    newMoney: Number(read(2, 1)),
    arrives: months.indexOf(String(read(ARRIVES.row, ARRIVES.col))),
  };
}
