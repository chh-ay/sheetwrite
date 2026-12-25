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
 * 1,000 times, each row with its own luck from "Luck".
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
const run = (month: number): string => `Runs!${letter(month)}:${letter(month)}`;

/** What the company chooses, from B2 down. */
const choices: [label: string, value: CellScalar, format: string][] = [
  ["Cash today", 620_000, "#,##0"],
  ["Price per customer", 59, "#,##0"],
  ["New customers a month", 118, "#,##0"],
  ["Customers who leave", 0.034, "0.0%"],
  ["New people a month", 0.5, "0.00"],
  ["Cost of a person", 6_900, "#,##0"],
  ["Other costs", 14_000, "#,##0"],
  ["Revenue varies by", 0.16, "0%"],
  ["New money", 500_000, "#,##0"],
  ["… arrives in", "Nov 27", "@"],
];
const ARRIVES = { sheet: "plan", row: 10, col: 1 };

/** What follows from it, month by month. Text that starts with "=" is a formula. */
const lines: [label: string, cell: (month: number) => CellScalar, format: string][] = [
  ["Customers", (m) => (m === 0 ? 640 : `=${on(m - 1)}2*(1-$B$5)+$B$4`), "#,##0"],
  ["People", (m) => (m === 0 ? 9 : `=${on(m - 1)}3+$B$6`), "0.0"],
  ["Revenue", (m) => `=${on(m)}2*$B$3`, "#,##0"],
  ["Costs", (m) => `=${on(m)}3*$B$7+$B$8`, "#,##0"],
  ["Profit", (m) => `=${on(m)}4-${on(m)}5`, "#,##0"],
  ["New money", (m) => `=IF($B$11=${on(m)}$1,$B$10,0)`, "#,##0;;"],
  ["Cash, best 10%", (m) => `=PERCENTILE(${run(m)},0.9)`, "#,##0"],
  ["Cash, middle", (m) => `=MEDIAN(${run(m)})`, "#,##0"],
  ["Cash, worst 10%", (m) => `=PERCENTILE(${run(m)},0.1)`, "#,##0"],
  ["Runs with cash left", (m) => `=COUNTIF(Runs!Y:Y,">${m + 1}")/${RUNS}`, "0%"],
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

/** A run's cash in each month, and in column Y the month in which it runs out (99: never). */
const runs: CellScalar[][] = Array.from({ length: RUNS }, (_, index) => {
  const row = index + 1;
  const flow = (m: number) =>
    `Plan!${on(m)}$4*(1+Plan!$B$9*Luck!${letter(m)}${row})-Plan!${on(m)}$5+Plan!${on(m)}$7`;
  return [
    ...months.map((_, m) => `=${m === 0 ? "Plan!$B$2" : `${letter(m - 1)}${row}`}+${flow(m)}`),
    `=IFERROR(MATCH(TRUE,INDEX(A${row}:X${row}<0,0),0),99)`,
  ];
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

const value = (content: CellScalar): CellValue =>
  typeof content === "string" && content.startsWith("=")
    ? { kind: "formula", src: content }
    : { kind: "literal", value: content };

const cells = (row: number, col: number, toRow = row, toCol = col): Range => ({
  sheet: "plan",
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
        { type: "number", value: 0.3, color: "#ff8a66" },
        { type: "number", value: 0.7, color: "#ffe08a" },
        { type: "number", value: 1, color: "#7fe0b4" },
      ],
    },
    style: { font: { color: "#0d1f17" } },
  },
];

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
      activeCell: { row: 5, col: 1 },
      conditionalFormats,
      validationRules: [
        {
          id: "month",
          range: cells(ARRIVES.row, ARRIVES.col),
          condition: { kind: "list", values: months },
          policy: "reject",
          helpText: "Choose one of the plan's months.",
        },
      ],
    },
    {
      id: "runs",
      name: "Runs",
      rowCount: RUNS,
      columns: [...monthColumns(82, "#,##0"), { key: "end", header: "", width: 82 }],
    },
    { id: "luck", name: "Luck", rowCount: RUNS, columns: monthColumns(64, "0.00") },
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
  for (const [sheet, rows] of Object.entries({ luck, runs })) {
    const colCount = rows[0]?.length ?? 0;
    const formulas: [number, string][] = [];
    const values = rows.flat().map((content, index) => {
      if (typeof content !== "string") return content;
      formulas.push([index, content]);
      return null;
    });
    const range = {
      sheet,
      start: { row: 0, col: 0 },
      end: { row: RUNS - 1, col: colCount - 1 },
    };
    const block = { rowCount: RUNS, colCount, values, formulas };
    store.applyTransaction({ patches: [{ op: "setBlock", range, block }] });
  }
  store.applyTransaction({
    patches: [
      {
        op: "setRangeStyle",
        range: cells(0, 0, 0, LEFT + MONTHS - 1),
        style: { font: { bold: true } },
      },
      {
        op: "setRangeStyle",
        range: cells(0, LEFT, 0, LEFT + MONTHS - 1),
        style: { alignment: { horizontal: "right" } },
      },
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
  /** Each run's cash, 24 months after 24 months. */
  readonly cash: Float64Array;
  /** The month in which each run is out of cash, counted from 1; 99 when it never is. */
  readonly ends: Float64Array;
  /** The share of runs with cash left at the end. */
  readonly left: number;
  readonly newMoney: number;
  /** The month it arrives in, or -1. */
  readonly arrives: number;
}

/** Reads what the picture shows: 25,000 results of "Runs", and three cells of "Plan". */
export function readOutcome(store: Store): Outcome {
  const cash = new Float64Array(RUNS * MONTHS);
  const ends = new Float64Array(RUNS);
  const width = MONTHS + 1;
  const columns = Array.from({ length: width }, (_, col) => col);
  const results = store.getDataWindow?.("runs", { start: 0, end: RUNS }, columns).values ?? [];
  for (let index = 0; index < RUNS; index++) {
    for (let month = 0; month < MONTHS; month++)
      cash[index * MONTHS + month] = Number(results[index * width + month]);
    ends[index] = Number(results[index * width + MONTHS]);
  }
  const read = (row: number, col: number) => store.getCell({ sheet: "plan", row, col }).resolved;
  return {
    cash,
    ends,
    left: Number(read(LAST, LEFT + MONTHS - 1)),
    newMoney: Number(read(9, 1)),
    arrives: months.indexOf(String(read(ARRIVES.row, ARRIVES.col))),
  };
}
