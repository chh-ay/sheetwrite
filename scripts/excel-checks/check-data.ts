/**
 * The cells of the checks done by hand whose steps start by typing values into a new
 * workbook. Each such check gets a data sheet right after its own, holding those cells at the
 * addresses the steps name, so the person doing the checks starts from them instead of typing.
 * Values a step itself types, or a format a step sets, stay out: they are what the check checks.
 */
import type { DataValidationCondition, Style } from "../../packages/core/dist/index.js";

/** A literal, or a formula with its leading `=`. */
export type DataValue = string | number | { readonly formula: string };

/** Values from cell `at` (A1), row by row, with one style for every cell of the block. */
export interface DataBlock {
  readonly at: string;
  readonly rows: readonly (readonly DataValue[])[];
  readonly style?: Style;
}

export interface CheckData {
  readonly blocks: readonly DataBlock[];
  /** Data validation rules, by A1 range. */
  readonly validation?: readonly {
    readonly range: string;
    readonly condition: DataValidationCondition;
  }[];
  /** Column widths in CSS pixels, by zero-based column. */
  readonly widths?: readonly (readonly [col: number, px: number])[];
  /** Row heights in CSS pixels, by zero-based row. */
  readonly heights?: readonly (readonly [row: number, px: number])[];
  /**
   * Why the steps go on in a new workbook, when they do: they need a new workbook's defaults,
   * or they save the file and read its parts. The person copies the data sheet into one.
   */
  readonly newBook?: string;
  /** What else to know about starting from the data. */
  readonly note?: string;
}

/** `count` rows of one column, each `value(index)`. */
const column = (count: number, value: (index: number) => DataValue): DataValue[][] =>
  Array.from({ length: count }, (_, index) => [value(index)]);

const DATE: Style = { numberFormat: { code: "m/d/yyyy" } };
/** Excel's Currency format in en-US, as Home › Number Format › Currency sets it. */
const CURRENCY: Style = { numberFormat: { code: '"$"#,##0.00' } };
// Date serials of the dates the steps type.
const JAN_1_2025 = 45_658;
const FEB_1_2025 = 45_689;
const JAN_5_2026 = 46_027;
const FEB_10_2026 = 46_063;
const MAR_20_2026 = 46_101;
const JAN_2_2026 = 46_024;
const JAN_2_2024 = 45_293;
const FEB_9_2026 = 46_062;
const MAR_14_2026 = 46_095;
const APR_2_2026 = 46_114;
const SECONDS_PER_DAY = 86_400;
/** 9:05:09 as a fraction of a day. */
const NINE_05_09 = (9 * 3600 + 5 * 60 + 9) / SECONDS_PER_DAY;
const LOW_ZOOM_ROWS = 200;
const SPLIT_ROWS = 200;
const SPLIT_COLUMNS = 26;
/** Three times Excel's default column width, for sheet-right-to-left's widened column A. */
const WIDE_COLUMN_PX = 192;
/** 20 characters of the default font, fill-underline-look's column width. */
const TWENTY_CHARACTERS_PX = 145;
/** 30 points, fill-underline-look's row height. */
const THIRTY_POINTS_PX = 40;
const SAVES_THE_FILE = "The steps save the file and read its parts.";

/** Data sheets, by check slug. */
export const CHECK_DATA: Readonly<Record<string, CheckData>> = {
  "validation-fill": {
    blocks: [
      { at: "A1", rows: [["Apple"]] },
      { at: "C1", rows: [[5]] },
    ],
    validation: [
      { range: "A1", condition: { kind: "list", values: ["Apple", "Pear"] } },
      { range: "A2", condition: { kind: "list", values: ["X", "Y"] } },
      { range: "C1", condition: { kind: "custom", formula: "=C1>D1" } },
    ],
    note: "A1, A2 and C1 already have the rules steps 1 and 5 give them.",
  },
  "status-bar-errors": {
    blocks: [{ at: "A1", rows: [[4], [{ formula: "=1/0" }], [8]] }],
  },
  "status-bar-format": {
    blocks: [
      { at: "A1", rows: [["Revenue"]] },
      { at: "A2", rows: [[1234.5], [99.25]], style: CURRENCY },
      { at: "C1", rows: [[JAN_2_2026]], style: DATE },
      { at: "D1", rows: [[10]] },
    ],
  },
  "pivot-default-style": {
    blocks: [
      { at: "A1", rows: [["Date", "Region", "Units"]] },
      { at: "A2", rows: [[JAN_1_2025], [JAN_1_2025], [FEB_1_2025]], style: DATE },
      {
        at: "B2",
        rows: [
          ["East", 1],
          ["West", 2],
          ["East", 3],
        ],
      },
    ],
    newBook: "A new workbook's default PivotTable style is what this check checks.",
  },
  "chart-quick-layouts-and-styles": {
    blocks: [
      {
        at: "A1",
        rows: [
          ["Quarter", "North", "South"],
          ["Q1", 12, 18],
          ["Q2", 27, 22],
          ["Q3", 35, 30],
          ["Q4", 41, 26],
        ],
      },
    ],
    newBook: `The charts need a new workbook's Office theme. ${SAVES_THE_FILE}`,
  },
  "conditional-format-rules": {
    blocks: [{ at: "A1", rows: column(7, (index) => [3, 1, 4, 1, 5, 9, "abc"][index] ?? "") }],
    newBook: SAVES_THE_FILE,
  },
  "low-zoom-text": {
    blocks: [
      { at: "A1", rows: column(LOW_ZOOM_ROWS, (index) => `Item ${index + 1}`) },
      { at: "B1", rows: column(LOW_ZOOM_ROWS, () => 12_345.67) },
      { at: "D1", rows: column(LOW_ZOOM_ROWS, () => "Item 1"), style: { font: { size: 3 } } },
    ],
    newBook: `The check needs a new workbook's default font. ${SAVES_THE_FILE}`,
  },
  "pivot-calculations": {
    blocks: [
      { at: "A1", rows: [["Date", "Units"]] },
      { at: "A2", rows: [[JAN_5_2026], [FEB_10_2026], [MAR_20_2026]], style: DATE },
      { at: "B2", rows: [[1], [2], [3]] },
      { at: "D1", rows: [["Score"], [0], [0.25], [0.3], [0.75]] },
      { at: "F1", rows: [["Time"]] },
      { at: "F2", rows: [[NINE_05_09]], style: { numberFormat: { code: "h:mm:ss" } } },
      {
        at: "H1",
        rows: [
          ["Region", "Quarter", "Sales"],
          ["East", "Q1", 10],
          ["East", "Q2", 5],
          ["West", "Q1", 30],
          ["North", "Q2", 20],
        ],
      },
    ],
  },
  "query-loaded-dates": {
    blocks: [
      { at: "A1", rows: [["Day"]] },
      { at: "A2", rows: [[JAN_2_2024]], style: DATE },
    ],
    newBook: "Step 1 saves the sheet as days.csv.",
  },
  "sheet-right-to-left": {
    blocks: [{ at: "A1", rows: [[42], ["Total"], ["שלום"], ["12 مرحبا"]] }],
    widths: [[0, WIDE_COLUMN_PX]],
  },
  "slicers-timelines": {
    blocks: [
      { at: "A1", rows: [["Region", "Date", "Amount"]] },
      { at: "A2", rows: [["North"], ["South"], ["North"], ["East"]] },
      { at: "B2", rows: [[JAN_5_2026], [FEB_9_2026], [MAR_14_2026], [APR_2_2026]], style: DATE },
      { at: "C2", rows: [[10], [20], [30], [40]] },
    ],
    newBook: "Step 5 saves the file, and its sheets are numbered as a new workbook's.",
  },
  "sort-dialog": {
    blocks: [
      {
        at: "A1",
        rows: [
          ["Item", "Qty"],
          ["fig", 2],
          ["apple", 3],
          ["fig", 1],
        ],
      },
    ],
  },
  "split-panes": {
    blocks: [
      {
        at: "A1",
        rows: Array.from({ length: SPLIT_ROWS }, () =>
          Array.from({ length: SPLIT_COLUMNS }, () => ({ formula: "=ROW()*100+COLUMN()" })),
        ),
      },
    ],
    newBook: "Step 9 opens the saved file on a phone or tablet.",
  },
  "table-autofilter": {
    blocks: ["A1", "D1"].map((at) => ({
      at,
      rows: [
        ["Item", "Qty"],
        ["apple", 3],
        ["Apricot", 12],
        ["banana", 7],
        ["fig", 20],
        ["grape", 12],
      ],
    })),
    newBook: `The steps name the new table Table1. ${SAVES_THE_FILE}`,
  },
  "text-date-codes": {
    blocks: [
      {
        at: "A1",
        rows: [
          '=TEXT(0.75,"h:mm am/pm")',
          '=TEXT(0.75,"h:mm a/p")',
          '=TEXT(40944,"y")',
          '=TEXT(40944,"yyy")',
          '=TEXT(40944,"mmmmmm")',
          '=TEXT(40944,"ddddd")',
          '=TEXT(0.999999,"hh:mm:ss")',
          '=TEXT(0.999999,"d hh:mm:ss")',
        ].map((formula) => [{ formula }]),
      },
    ],
  },
  "typed-error-values": {
    blocks: [
      {
        at: "B1",
        rows: [
          [{ formula: "=ISNA(A1)" }],
          [{ formula: "=ISERROR(A2)" }],
          [{ formula: "=ISERROR(A3)" }],
          [{ formula: "=ISERROR(A4)" }],
        ],
      },
    ],
    note: "B1:B4 hold the formulas. Type A1:A4 yourself: what typing stores is what this check checks.",
  },
  "union-name": {
    blocks: [
      {
        at: "A1",
        rows: [
          [1, 10],
          [2, 20],
          [3, 30],
        ],
      },
    ],
    newBook: SAVES_THE_FILE,
    note: "The steps name the sheet Sheet1: rename the copied sheet Sheet1 first.",
  },
  "fill-underline-look": {
    blocks: [{ at: "A1", rows: [["Ab"], ["Ab"], ["Ab"], ["Ab"], [1234.5]] }],
    widths: [0, 1, 2, 3].map((col) => [col, TWENTY_CHARACTERS_PX] as const),
    heights: [0, 1, 2, 3, 4, 5].map((row) => [row, THIRTY_POINTS_PX] as const),
    newBook: SAVES_THE_FILE,
    note: "Columns A to D and rows 1 to 6 already have the steps' size; the formats are yours to set.",
  },
};
