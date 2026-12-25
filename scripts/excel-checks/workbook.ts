/**
 * The open Excel checks in one workbook, one sheet per check, named by the
 * check's slug: those of docs/contributing/excel-checks, #605's GROUPBY blank keys, whether a
 * spilling formula Sheetwrite exported still spills in Excel, and the value
 * of a formula that reads an empty cell. Sheetwrite writes it through the
 * XLSX export a user runs.
 *
 * Each check sheet holds its steps (none when Excel computes everything on
 * open), its inputs and a results block: what is compared, Sheetwrite's
 * answer, "Excel shows" (a formula that Excel computes when the file opens or
 * after the steps) and "Same?". Sheetwrite's answer is Sheetwrite's own value
 * of the same "Excel shows" formula, after Sheetwrite did the same steps.
 * Checks whose answer is in the file's structure (sort state, data model,
 * links, charts, dashboards) are compared by scripts/excel-checks-read.ts.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { GlobalRegistrator } from "@happy-dom/global-registrator";

import type {
  CellHyperlink,
  Style,
  ChartDefinition,
  DataValidationRule,
  Grid,
  PivotDefinition,
  PowerQueryCodec,
  RowMetadata,
  SavedQuery,
  SheetSnapshot,
  SnapshotCell,
  TableRelationship,
  WorkbookSnapshot,
  WorkbookTable,
} from "../../packages/core/dist/index.js";
import type * as Testing from "../../packages/core/dist/testing.js";
import { detectFillSeries, type FillOptions } from "../../packages/core/src/fill-series.js";
import {
  type ChartSource,
  chartFromRange,
  chartSourceReader,
} from "../../packages/core/src/panels/chart-model.js";
import { EXCEL_CHECKS_DIRECTORY, type ExcelCheck, readExcelChecks } from "./catalog.js";
import { CHECK_DATA, type CheckData } from "./check-data.js";
import { EXPORTED_INPUTS, INPUTS_DIRECTORY } from "./inputs.js";

type Core = typeof import("../../packages/core/dist/index.js");

/** The engine, the XLSX add-on and the Power Query codec, loaded once. */
export interface Sheetwrite {
  readonly core: Core;
  readonly powerQuery: PowerQueryCodec;
}

const ROOT = resolve(import.meta.dir, "../..");
// The XLSX add-on resolves `@sheetwrite/core` to the bundled build under Bun; load the same copy.
const BUNDLED_CORE: string = "../../packages/core/dist/bundled/index.js";
const BUNDLED_TESTING: string = "../../packages/core/dist/bundled/testing.js";

/** The release these checks are for: it names the file and its Start sheet. */
const RELEASE = "0.8.0";
export const WORKBOOK_NAME = `excel-checks-${RELEASE}.xlsx`;
/** The name the person doing the checks saves Excel's copy under. */
export const SAVED_NAME = `excel-checks-${RELEASE}-excel.xlsx`;
/** A guess at the time a check done by hand takes, for the Start sheet's total. */
const MANUAL_SECONDS = 120;

/** Load the engine with the XLSX add-on in a DOM, as excel-check-fixtures.ts does. */
export async function loadSheetwrite(): Promise<Sheetwrite> {
  GlobalRegistrator.register();
  const core = (await import(BUNDLED_CORE)) as Core;
  const { xlsxAddon: xlsx_addon } = await import("../../packages/xlsx/dist/index.js");
  const { loadPowerQueryCodec: load_power_query_codec } =
    await import("../../packages/queries/dist/node.js");
  await core.initSheetwrite({ addons: [xlsx_addon()] });
  const { installCanvasTestStubs: install_canvas_test_stubs } = (await import(
    BUNDLED_TESTING
  )) as typeof Testing;
  install_canvas_test_stubs();
  install_memory_clipboard();
  return { core, powerQuery: await load_power_query_codec() };
}

/** Paste Special reads the copied cells back from the system clipboard; keep them in memory. */
function install_memory_clipboard(): void {
  let items: MemoryClipboardItem[] = [];
  Object.defineProperty(globalThis, "ClipboardItem", {
    configurable: true,
    value: MemoryClipboardItem,
  });
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      write: (next: MemoryClipboardItem[]) => {
        items = next;
        return Promise.resolve();
      },
      read: () => Promise.resolve(items),
    },
  });
}

class MemoryClipboardItem {
  readonly types: string[];

  constructor(private readonly entries: Record<string, Blob>) {
    this.types = Object.keys(entries);
  }

  getType(type: string): Promise<Blob> {
    const blob = this.entries[type];
    return blob
      ? Promise.resolve(blob)
      : Promise.reject(new Error(`No clipboard data of type ${type}`));
  }
}

// Layout of every check sheet: title, purpose and up to five steps in A1:A7,
// a blank row, then inputs and the results block from row 9.
const TITLE_ROW = 0;
const PURPOSE_ROW = 1;
const FIRST_STEP_ROW = 2;
const MAX_STEPS = 5;
const INPUT_ROW = 8;
const RESULT_HEADERS = ["What", "Sheetwrite", "Excel shows", "Same?"] as const;
export const SHEETWRITE_OFFSET = 1;
export const EXCEL_OFFSET = 2;
export const SAME_OFFSET = 3;
const DEFAULT_WIDTH = 90;
const WIDE = 260;
/** Each check sheet is at least this big, so charts and fills stay inside it. */
const MIN_ROWS = 100;
const MIN_COLUMNS = 26;
const BOLD: Style = { font: { bold: true } };
const DATE_FORMAT = "yyyy-mm-dd";

/** Excel's error values by their ERROR.TYPE number, starting at 1. */
const ERROR_TEXTS = [
  "#NULL!",
  "#DIV/0!",
  "#VALUE!",
  "#REF!",
  "#NAME?",
  "#NUM!",
  "#N/A",
  "#GETTING_DATA",
  "#SPILL!",
  "#CONNECT!",
  "#BLOCKED!",
  "#UNKNOWN!",
  "#FIELD!",
  "#CALC!",
];

const quoted = (text: string) => `"${text.replaceAll('"', '""')}"`;
const error_text = (expression: string) =>
  `CHOOSE(ERROR.TYPE(${expression}),${ERROR_TEXTS.map(quoted).join(",")})`;

/** A value as text, an error as its name: the same text in Excel and in Sheetwrite. */
export const shown = (expression: string) =>
  `=IF(ISERROR(${expression}),${error_text(expression)},${expression}&"")`;

/** What a cell holds: its formula, "(blank)", or its value as text. */
const content = (ref: string) =>
  `=IF(ISFORMULA(${ref}),FORMULATEXT(${ref}),IF(ISBLANK(${ref}),"(blank)",IF(ISERROR(${ref}),${error_text(ref)},${ref}&"")))`;

/**
 * What a cell with an external reference holds, without the folder Excel
 * shows for a closed book (`'C:\Books\[Budget.xlsx]Annual'!C10` is
 * `[Budget.xlsx]Annual!C10`): the folder is where the file was opened, which
 * Sheetwrite cannot know.
 */
const link_content = (ref: string) =>
  `=REGEXREPLACE(${content(ref).slice(1)},"'[^'\\[]*\\[([^\\]]+)\\]([^']*)'!","[$1]$2!")`;

/** A date cell's day, or what another cell holds. */
const date_content = (ref: string) =>
  `=IF(ISBLANK(${ref}),"(blank)",TEXT(${ref},${quoted(DATE_FORMAT)}))`;

export function columnName(col: number): string {
  let name = "";
  for (let rest = col + 1; rest > 0; rest = Math.floor((rest - 1) / 26)) {
    name = String.fromCharCode(65 + ((rest - 1) % 26)) + name;
  }
  return name;
}

export const a1 = (row: number, col: number) => `${columnName(col)}${row + 1}`;

const range = (
  sheet: string,
  start_row: number,
  start_col: number,
  end_row: number,
  end_col: number,
) => ({
  sheet,
  start: { row: start_row, col: start_col },
  end: { row: end_row, col: end_col },
});

interface ResultRow {
  readonly what: string;
  /** The "Excel shows" formula. */
  readonly excel: string;
}

/** Where a sheet's results block is and how many rows it has. */
export interface ResultBlock {
  readonly row: number;
  readonly col: number;
  readonly count: number;
}

/** An input cell: a literal, a formula, or blank. */
type Input = string | number | boolean | null | { readonly formula: string };

const formula = (source: string): Input => ({ formula: source });

/** One check sheet as it is built: its cells by position and its parts. */
class CheckSheet {
  readonly cells = new Map<string, SnapshotCell>();
  readonly widths = new Map<number, number>();
  tables: WorkbookTable[] = [];
  pivots: PivotDefinition[] = [];
  charts: ChartDefinition[] = [];
  result: ResultBlock | null = null;
  /** Rows hidden by hand when the file opens. */
  readonly hidden_rows: number[] = [];
  /** Row heights in CSS pixels that differ from the default. */
  readonly heights = new Map<number, number>();
  readonly hyperlinks: CellHyperlink[] = [];
  readonly validation: DataValidationRule[] = [];

  constructor(
    readonly id: string,
    readonly name: string,
  ) {}

  put(row: number, col: number, value: string | number | boolean, style?: Style): void {
    this.cells.set(`${row},${col}`, {
      rowOffset: row,
      colOffset: col,
      value: { kind: "literal", value },
      ...(style ? { style } : {}),
    });
  }

  formula(row: number, col: number, source: string, style?: Style): void {
    this.cells.set(`${row},${col}`, {
      rowOffset: row,
      colOffset: col,
      value: { kind: "formula", src: source },
      ...(style ? { style } : {}),
    });
  }

  /** Title, purpose and the numbered steps, or a line saying there are none. */
  intro(title: string, purpose: string, steps: readonly string[]): void {
    if (steps.length > MAX_STEPS) throw new Error(`${this.name} has more than ${MAX_STEPS} steps`);
    this.put(TITLE_ROW, 0, title, BOLD);
    this.put(PURPOSE_ROW, 0, purpose);
    if (steps.length === 0) {
      this.put(FIRST_STEP_ROW, 0, "No steps: Excel computes this sheet when the file opens.");
    }
    steps.forEach((step, index) => this.put(FIRST_STEP_ROW + index, 0, `${index + 1}. ${step}`));
  }

  /** A table of inputs from (`row`, `col`); with `header`, its first row is bold. */
  grid(row: number, col: number, rows: readonly (readonly Input[])[], header = true): void {
    rows.forEach((values, row_index) =>
      values.forEach((value, col_index) => {
        if (value === null) return;
        if (typeof value === "object") {
          this.formula(row + row_index, col + col_index, value.formula);
        } else {
          this.put(
            row + row_index,
            col + col_index,
            value,
            header && row_index === 0 ? BOLD : undefined,
          );
        }
      }),
    );
  }

  /** The results block; Sheetwrite's column is filled once Sheetwrite has its answers. */
  results(row: number, col: number, rows: readonly ResultRow[]): void {
    RESULT_HEADERS.forEach((header, offset) => this.put(row, col + offset, header, BOLD));
    rows.forEach((entry, index) => {
      const at = row + 1 + index;
      this.put(at, col, entry.what);
      this.formula(at, col + EXCEL_OFFSET, entry.excel);
      this.formula(
        at,
        col + SAME_OFFSET,
        `=EXACT(${a1(at, col + SHEETWRITE_OFFSET)},${a1(at, col + EXCEL_OFFSET)})`,
      );
    });
    this.widths.set(col, WIDE);
    this.widths.set(col + SHEETWRITE_OFFSET, WIDE);
    this.widths.set(col + EXCEL_OFFSET, WIDE);
    this.result = { row, col, count: rows.length };
  }

  snapshot(order: number): SheetSnapshot {
    const cells = [...this.cells.values()];
    const row_count = Math.max(...cells.map((cell) => cell.rowOffset)) + 1;
    const col_count = Math.max(...cells.map((cell) => cell.colOffset), ...this.widths.keys()) + 1;
    return {
      id: this.id,
      name: this.name,
      order,
      rowCount: Math.max(row_count, MIN_ROWS),
      columns: Array.from({ length: Math.max(col_count, MIN_COLUMNS) }, (_, col) => ({
        key: `c${col}`,
        header: columnName(col),
        width: this.widths.get(col) ?? DEFAULT_WIDTH,
      })),
      cells: [{ startRow: 0, startCol: 0, rowCount: row_count, colCount: col_count, cells }],
      ...(this.tables.length > 0 ? { tables: this.tables } : {}),
      ...(this.pivots.length > 0 ? { pivots: this.pivots } : {}),
      ...(this.charts.length > 0 ? { charts: this.charts } : {}),
      ...(this.hyperlinks.length > 0 ? { hyperlinks: this.hyperlinks } : {}),
      ...(this.validation.length > 0 ? { validationRules: this.validation } : {}),
      ...(this.hidden_rows.length > 0 || this.heights.size > 0 ? { rowMeta: this.row_meta() } : {}),
    };
  }

  private row_meta(): [number, RowMetadata][] {
    const meta = new Map<number, RowMetadata>();
    for (const [row, height] of this.heights) meta.set(row, { height });
    for (const row of this.hidden_rows) meta.set(row, { ...meta.get(row), hidden: true });
    return [...meta];
  }
}

/** One check: its sheet, the issues it settles, and the user's time for it. */
export interface CheckInfo {
  readonly sheet: string;
  readonly check: string;
  readonly issues: string;
  readonly seconds: number;
}

/** The steps the user does in Excel, done the same way in Sheetwrite. */
type SheetwriteSteps = (grid: Grid) => Promise<void> | void;

interface BuiltCheck {
  readonly info: CheckInfo;
  /** The check's worksheet; a dashboard check has none. */
  readonly sheet?: CheckSheet;
  /** Dashboard sheets, placed after the worksheet. */
  readonly dashboards?: readonly SheetSnapshot[];
  readonly steps?: SheetwriteSteps;
  /** Done by hand: the sheet holds the check's text and a cell for the answer. */
  readonly manual?: true;
  /** A check done by hand that starts from data: the sheet holding it, placed after the check's. */
  readonly data?: CheckSheet;
}

const content_rows = (refs: readonly [what: string, row: number, col: number][]) =>
  refs.map(([what, row, col]) => ({ what, excel: content(a1(row, col)) }));

/** Each cell of rows `from_row`..`to_row` and columns `from_col`..`to_col`, row by row. */
function cells_of(from_row: number, to_row: number, from_col: number, to_col: number) {
  const refs: [string, number, number][] = [];
  for (let row = from_row; row <= to_row; row++) {
    for (let col = from_col; col <= to_col; col++) refs.push([a1(row, col), row, col]);
  }
  return refs;
}

// ---------------------------------------------------------------- Sorting

/** Check sort-order: the sort-order cases, stacked by case, sorted with two levels at once. */
async function sort_order_check(sheetwrite: Sheetwrite): Promise<BuiltCheck> {
  const sheet = new CheckSheet("c01", "sort-order");
  const fixture = await sheetwrite.core.fromXlsxWorkbook(
    readFileSync(resolve(ROOT, "packages/xlsx/test/fixtures/excel-sort-order-input.xlsx")),
  );
  const ascending = fixture.sheets.find((candidate) => candidate.name === "Ascending");
  if (!ascending) throw new Error("excel-sort-order-input.xlsx has no Ascending sheet");
  const cases = new Map<number, Map<number, SnapshotCell["value"]>>();
  for (const block of ascending.cells) {
    for (const cell of block.cells) {
      const col = block.startCol + cell.colOffset;
      const column = cases.get(col) ?? new Map<number, SnapshotCell["value"]>();
      column.set(block.startRow + cell.rowOffset, cell.value);
      cases.set(col, column);
    }
  }
  const stacked: Input[][] = [];
  for (const [col, column] of [...cases].sort(([left], [right]) => left - right)) {
    const length = Math.max(...column.keys()) + 1;
    for (let place = 0; place < length; place++) {
      const value = column.get(place);
      const input =
        value?.kind === "formula"
          ? formula(value.src)
          : value?.kind === "literal"
            ? value.value
            : null;
      stacked.push([col + 1, input, place + 1]);
    }
  }
  const last = INPUT_ROW + stacked.length;
  const header = ["Case", "Value", "Place"];
  sheet.grid(INPUT_ROW, 0, [header, ...stacked]);
  sheet.grid(INPUT_ROW, 4, [header, ...stacked]);
  const rows: ResultRow[] = [];
  for (const [block, col] of [
    ["A to Z", 1],
    ["Z to A", 5],
  ] as const) {
    stacked.forEach((_, index) => {
      const row = INPUT_ROW + 1 + index;
      rows.push({ what: `${block}, ${a1(row, col)}`, excel: content(a1(row, col)) });
    });
  }
  sheet.results(INPUT_ROW, 8, rows);
  sheet.intro(
    "sort-order (#353): Excel's sort order",
    "Each case of crates/engine/src/tests/sort_order.rs is one Case number. Sorting by Case, then Value, sorts each case on its own.",
    [
      `Select A9:C${last + 1}. Select Data › Sort. Keep "My data has headers" checked.`,
      "Sort by Case, Smallest to Largest. Select Add Level: then by Value, A to Z (or Smallest to Largest). Select OK.",
      `Select E9:G${last + 1}, Data › Sort: by Case, Smallest to Largest, then by Value, Z to A (or Largest to Smallest). OK.`,
    ],
  );
  return {
    info: { sheet: sheet.name, check: "1. Sort order", issues: "#353", seconds: 60 },
    sheet,
    steps: (grid) => {
      grid.sortRange(
        range(sheet.id, INPUT_ROW, 0, last, 2),
        [
          { col: 0, ascending: true },
          { col: 1, ascending: true },
        ],
        { hasHeader: true },
      );
      grid.sortRange(
        range(sheet.id, INPUT_ROW, 4, last, 6),
        [
          { col: 4, ascending: true },
          { col: 5, ascending: false },
        ],
        { hasHeader: true },
      );
    },
  };
}

/** Check sort-formulas: formulas that move with the rows a sort moves. */
function sort_formulas_check(): BuiltCheck {
  const sheet = new CheckSheet("c02", "sort-formulas");
  const self = `'${sheet.name}'`;
  sheet.grid(
    INPUT_ROW,
    0,
    [
      [3, formula("=A9*10")],
      [1, formula(`=$A$9+${self}!A11`)],
      [2, formula("=A10+1")],
      [5, formula("=A12*A$9")],
      [4, formula("=SUM(A13:A13)")],
    ],
    false,
  );
  sheet.formula(INPUT_ROW, 3, "=A9*2");
  sheet.results(INPUT_ROW, 5, [
    ...content_rows(cells_of(INPUT_ROW, INPUT_ROW + 4, 0, 1)),
    ...content_rows([["D9", INPUT_ROW, 3]]),
    { what: "D9 value", excel: shown("D9") },
  ]);
  sheet.intro(
    "sort-formulas (#353): formulas move with a sort",
    "References to the sorted rows follow them; absolute and other-sheet references stay.",
    [
      'Select A9:B13. Select Data › Sort. If Excel asks, choose "Continue with the current selection".',
      'Clear "My data has headers". Sort by Column A, Cell Values, Smallest to Largest. Select OK.',
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "2. Formulas that move with a sort",
      issues: "#353",
      seconds: 20,
    },
    sheet,
    steps: (grid) => {
      grid.sortRange(
        range(sheet.id, INPUT_ROW, 0, INPUT_ROW + 4, 1),
        [{ col: 0, ascending: true }],
        {
          hasHeader: false,
        },
      );
    },
  };
}

/** Check sort-quick-header: quick sort guesses whether the region's first row is a header. */
function quick_sort_check(): BuiltCheck {
  const sheet = new CheckSheet("c03", "sort-quick-header");
  // No bold: Excel's header guess would follow the formatting instead of the values.
  sheet.grid(
    INPUT_ROW,
    0,
    [
      ["Name", "Qty"],
      ["pear", 3],
      ["apple", 1],
      ["fig", 2],
    ],
    false,
  );
  sheet.grid(
    INPUT_ROW,
    3,
    [
      ["Town", "Country"],
      ["Paris", "France"],
      ["Lima", "Peru"],
      ["Oslo", "Norway"],
    ],
    false,
  );
  sheet.results(INPUT_ROW, 6, [
    ...content_rows(cells_of(INPUT_ROW, INPUT_ROW + 3, 0, 1)),
    ...content_rows(cells_of(INPUT_ROW, INPUT_ROW + 3, 3, 4)),
  ]);
  sheet.intro(
    "sort-quick-header (#353): quick sort and the header row",
    "A text row over numbers is a header; a text row over text is not.",
    ["Select A11. Select Data › Sort A to Z.", "Select D11. Select Data › Sort A to Z."],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "3. Quick sort and the header row",
      issues: "#353",
      seconds: 15,
    },
    sheet,
    steps: (grid) => {
      grid.setActiveSheet(sheet.id);
      for (const col of [0, 3]) {
        grid.setSelection({ kind: "cell", addr: { sheet: sheet.id, row: INPUT_ROW + 2, col } });
        grid.sortBy(col, true);
      }
    },
  };
}

/** Check sort-table: a table Sheetwrite sorted keeps its order and its sort state in Excel. */
function sorted_table_check(): BuiltCheck {
  const sheet = new CheckSheet("c04", "sort-table");
  const rows: [string, number][] = [
    ["kiwi", 5],
    ["pear", 3],
    ["fig", 2],
    ["apple", 1],
  ];
  sheet.grid(INPUT_ROW, 0, [["Name", "Qty"], ...rows]);
  const body = `${a1(INPUT_ROW + 1, 0)}:${a1(INPUT_ROW + rows.length, 1)}`;
  const qty = `${a1(INPUT_ROW + 1, 1)}:${a1(INPUT_ROW + rows.length, 1)}`;
  sheet.tables = [
    {
      id: "fruit",
      name: "Fruit",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + rows.length, 1),
      columns: [
        { id: "name", name: "Name" },
        { id: "qty", name: "Qty" },
      ],
      headerRow: true,
      totalsRow: false,
      sortState: {
        name: "sortState",
        attributes: { ref: body },
        text: "",
        children: [
          {
            name: "sortCondition",
            attributes: { ref: qty, descending: "1" },
            text: "",
            children: [],
          },
        ],
      },
    },
  ];
  sheet.results(INPUT_ROW, 3, content_rows(cells_of(INPUT_ROW + 1, INPUT_ROW + rows.length, 0, 1)));
  sheet.intro(
    "sort-table (#353): a table sorted in Sheetwrite",
    "Sheetwrite sorted table Fruit by Qty, largest first. The script reads the sort state Excel saves.",
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "4. A table sorted in Sheetwrite",
      issues: "#353",
      seconds: 0,
    },
    sheet,
  };
}

/** Check sort-range: a range sorted in Excel with a header row. */
function sort_range_check(): BuiltCheck {
  const sheet = new CheckSheet("c05", "sort-range");
  sheet.grid(INPUT_ROW, 0, [
    ["Name", "Qty"],
    ["pear", 3],
    ["apple", 1],
    ["fig", 2],
    ["kiwi", 5],
  ]);
  sheet.results(INPUT_ROW, 3, content_rows(cells_of(INPUT_ROW + 1, INPUT_ROW + 4, 0, 1)));
  sheet.intro(
    "sort-range (#353): a range sorted in Excel",
    "Sheetwrite keeps Excel's order on import and applies no view sort; the script reads the file back.",
    [
      'Select A9:B13. Select Data › Sort. Keep "My data has headers" checked.',
      "Sort by Name, Cell Values, A to Z. Select OK.",
    ],
  );
  return {
    info: { sheet: sheet.name, check: "5. A range sorted in Excel", issues: "#353", seconds: 15 },
    sheet,
    steps: (grid) => {
      grid.sortRange(
        range(sheet.id, INPUT_ROW, 0, INPUT_ROW + 4, 1),
        [{ col: 0, ascending: true }],
        {
          hasHeader: true,
        },
      );
    },
  };
}

// ------------------------------------------------- Data model and measures

const CUSTOMER_ORDERS: [string, number][] = [
  ["c1", 10],
  ["c2", 20],
  ["c1", 5],
  ["c3", 7],
];
const CUSTOMERS: [string, string][] = [
  ["c1", "North"],
  ["c2", "South"],
  ["c3", "West"],
];

/** Orders and customers tables named after their check, on `sheet` from row 9. */
function customer_tables(sheet: CheckSheet, suffix: string): void {
  sheet.grid(INPUT_ROW, 0, [["Customer", "Amount"], ...CUSTOMER_ORDERS]);
  sheet.grid(INPUT_ROW, 3, [["ID", "Region"], ...CUSTOMERS]);
  sheet.tables = [
    {
      id: `orders${suffix}`,
      name: `Orders${suffix}`,
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + CUSTOMER_ORDERS.length, 1),
      columns: [
        { id: "customer", name: "Customer" },
        { id: "amount", name: "Amount" },
      ],
      headerRow: true,
      totalsRow: false,
    },
    {
      id: `customers${suffix}`,
      name: `Customers${suffix}`,
      range: range(sheet.id, INPUT_ROW, 3, INPUT_ROW + CUSTOMERS.length, 4),
      columns: [
        { id: "id", name: "ID" },
        { id: "region", name: "Region" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
}

/** Check model-relationships: a relationship made in Excel's data model. */
function excel_relationship_check(): BuiltCheck {
  const sheet = new CheckSheet("c06", "model-relationships");
  customer_tables(sheet, "6");
  sheet.intro(
    "model-relationships (#229): a relationship from Excel's data model",
    "Excel for Windows only; on a Mac, skip it. The script reads the relationship Excel saves, and Sheetwrite's import of it.",
    [
      "Select Data › Relationships › New.",
      "Table: Orders6, Column: Customer. Related Table: Customers6, Related Column: ID. Select OK, then Close.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "6. Relationships from Excel's data model",
      issues: "#229",
      seconds: 30,
    },
    sheet,
  };
}

const MODEL_PIVOT_ROW = INPUT_ROW + 7;

/** Check model-pivot: a model pivot over related tables, written as cells. */
function model_pivot_check(): BuiltCheck {
  const sheet = new CheckSheet("c07", "model-pivot");
  customer_tables(sheet, "7");
  sheet.pivots = [
    {
      id: "by-region-7",
      name: "By region",
      source: {
        model: {
          table: "orders7",
          fields: [
            { table: "customers7", column: "region" },
            { table: "orders7", column: "amount" },
          ],
        },
      },
      anchor: { row: MODEL_PIVOT_ROW, col: 0 },
      rows: [0],
      columns: [],
      values: [{ field: 1, aggregation: "SUM" }],
    },
  ];
  sheet.results(INPUT_ROW, 6, content_rows(cells_of(MODEL_PIVOT_ROW, MODEL_PIVOT_ROW + 4, 0, 1)));
  sheet.intro(
    "model-pivot (#229): a Sheetwrite model pivot in Excel",
    "Sheetwrite cannot write Excel's data model, so the pivot at A16 is written as plain values.",
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "7. A Sheetwrite workbook with a model pivot",
      issues: "#229",
      seconds: 0,
    },
    sheet,
  };
}

/** Orders with a region and an amount, as in excel-check-fixtures.ts. */
const ORDERS: [string, number][] = [
  ["East", 120],
  ["West", 80],
  ["North", 150],
  ["East", 60],
  ["South", 95],
  ["West", 110],
  ["North", 40],
];

const MEASURES = [
  { id: "revenue", name: "Revenue", table: "orders", formula: "=SUM(Orders[Amount])" },
  {
    id: "share",
    name: "Share",
    table: "orders",
    formula: "=[Revenue]/CALCULATE([Revenue], ALL(Orders[Region]))",
  },
];

const model_pivot = (id: string, anchor_row: number, anchor_col: number): PivotDefinition => ({
  id,
  name: "Revenue by region",
  source: {
    model: {
      table: "orders",
      fields: [
        { table: "orders", column: "region" },
        { table: "orders", column: "amount" },
      ],
    },
  },
  anchor: { row: anchor_row, col: anchor_col },
  rows: [0],
  columns: [],
  values: [
    { field: 1, aggregation: "SUM" },
    { measure: "revenue" },
    { measure: "share", numberFormat: "0%" },
  ],
});

const MEASURES_PIVOT_ROWS = 6;
const MEASURES_PIVOT_COLS = 4;

/** Check measures-pivot: a model pivot with measures, written as cells. */
function measures_pivot_check(): BuiltCheck {
  const sheet = new CheckSheet("c12", "measures-pivot");
  sheet.pivots = [model_pivot("by-region-12", INPUT_ROW, 0)];
  sheet.results(
    INPUT_ROW,
    MEASURES_PIVOT_COLS + 1,
    content_rows(
      cells_of(INPUT_ROW, INPUT_ROW + MEASURES_PIVOT_ROWS - 1, 0, MEASURES_PIVOT_COLS - 1),
    ),
  );
  sheet.intro(
    "measures-pivot (#230): a model pivot with measures",
    "The pivot of the measures Revenue and Share over table Orders (sheet measures-model) is written as plain values.",
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "12. A model pivot with measures",
      issues: "#230",
      seconds: 0,
    },
    sheet,
  };
}

/** Orders for the DAX check: customer, quantity, price and note; `c9` matches no customer. */
const DAX_ORDERS: Input[][] = [
  ["c1", 2, 10, "a"],
  ["c2", 1, 20, null],
  ["c1", 3, 5, "b"],
  ["c3", 4, 7, "c"],
  ["c9", 5, 1, null],
];
const DAX_CUSTOMERS: Input[][] = [
  ["c1", "North"],
  ["c2", "South"],
  ["c3", "North"],
  ["c4", "West"],
];

/** The DAX check's measures, as Excel's Add Measure dialog takes them. */
const DAX_MEASURES = [
  { id: "dax-units", name: "DAX Units", formula: "=SUM(Orders1446[Qty])" },
  {
    id: "dax-revenue",
    name: "DAX Revenue",
    formula: "=SUMX(Orders1446, Orders1446[Qty]*Orders1446[Price])",
  },
  {
    id: "dax-share",
    name: "DAX Share",
    formula: "=DIVIDE([DAX Units], CALCULATE([DAX Units], ALL(Customers1446[Region])))",
  },
  {
    id: "dax-weighted",
    name: "DAX Weighted",
    formula:
      '=SUMX(Orders1446, Orders1446[Qty] * IF(RELATED(Customers1446[Region]) = "North", 2, 1))',
  },
  {
    id: "dax-per-region",
    name: "DAX Per Region",
    formula: "=SUMX(VALUES(Customers1446[Region]), [DAX Units])",
  },
  { id: "dax-buyers", name: "DAX Buyers", formula: "=DISTINCTCOUNT(Orders1446[Customer])" },
].map((measure) => ({ ...measure, table: "orders1446" }));

const DAX_PIVOT_ROW = INPUT_ROW + 9;
/** The pivot's label rows: its header, the regions, a blank region and the grand total. */
const DAX_PIVOT_ROWS = 6;
const DAX_MEASURES_COL = 8;
const DAX_RESULTS_COL = 11;
/** Where the steps put Excel's own PivotTable from the data model. */
const DAX_EXCEL_PIVOT = "$Q$9";

/**
 * Check dax-measures: DAX measures that Sheetwrite computes in a model pivot,
 * against Excel's own data model. Each "Excel shows" cell reads Excel's value
 * with GETPIVOTDATA from the PivotTable the steps build at Q9 over Excel's
 * model, and the plain value of Sheetwrite's pivot before that, which is also
 * what Sheetwrite reads. CUBEVALUE would be simpler, but an export
 * neutralizes external-data formulas.
 */
function dax_measures_check(): BuiltCheck {
  const sheet = new CheckSheet("c1446", "dax-measures");
  sheet.grid(INPUT_ROW, 0, [["Customer", "Qty", "Price", "Note"], ...DAX_ORDERS]);
  sheet.grid(INPUT_ROW, 5, [["ID", "Region"], ...DAX_CUSTOMERS]);
  sheet.grid(INPUT_ROW, DAX_MEASURES_COL, [
    ["Measure", "Formula"],
    ...DAX_MEASURES.map((measure) => [measure.name, measure.formula.slice(1)]),
  ]);
  sheet.tables = [
    {
      id: "orders1446",
      name: "Orders1446",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + DAX_ORDERS.length, 3),
      columns: ["Customer", "Qty", "Price", "Note"].map((name) => ({
        id: name.toLowerCase(),
        name,
      })),
      headerRow: true,
      totalsRow: false,
    },
    {
      id: "customers1446",
      name: "Customers1446",
      range: range(sheet.id, INPUT_ROW, 5, INPUT_ROW + DAX_CUSTOMERS.length, 6),
      columns: [
        { id: "id", name: "ID" },
        { id: "region", name: "Region" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.pivots = [
    {
      id: "dax-by-region",
      name: "DAX by region",
      source: {
        model: { table: "orders1446", fields: [{ table: "customers1446", column: "region" }] },
      },
      anchor: { row: DAX_PIVOT_ROW, col: 0 },
      rows: [0],
      columns: [],
      values: DAX_MEASURES.map((measure) => ({ measure: measure.id })),
    },
  ];
  sheet.results(
    INPUT_ROW,
    DAX_RESULTS_COL,
    model_result_rows({
      measures: DAX_MEASURES,
      pivotRow: DAX_PIVOT_ROW,
      pivotRows: DAX_PIVOT_ROWS,
      field: "[Customers1446].[Region]",
      items: [
        ["North", "North"],
        ["South", "South"],
        [null, "Grand Total"],
      ],
    }),
  );
  sheet.intro(
    "dax-measures (#1446): DAX measures against Excel's data model",
    `Excel for Windows only; on a Mac, skip it. Sheetwrite's pivot at A${DAX_PIVOT_ROW + 1} is written as plain values; the steps build the same model in Excel, so the Excel column shows Excel's own values.`,
    [
      "Select Data › Relationships › New. Table: Orders1446, Column: Customer. Related Table: Customers1446, Related Column: ID. Select OK, then Close.",
      "Select Insert › PivotTable › From Data Model. Choose Existing Worksheet, location dax-measures!$Q$9, then OK.",
      "In PivotTable Fields, right-click Orders1446 › Add Measure for each measure in I10:J15: its name, and its formula after the =.",
      "Tick Customers1446 › Region, which goes to Rows, and the six measures, which go to Values. Every Same cell should be TRUE.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "DAX measures against Excel's data model",
      issues: "#1446",
      seconds: 240,
    },
    sheet,
  };
}

/**
 * A Sheetwrite model pivot with one row field, compared measure by measure
 * with the PivotTable that a check's steps build at `DAX_EXCEL_PIVOT` over
 * Excel's own data model.
 */
interface ModelComparison {
  readonly measures: readonly { readonly name: string }[];
  /** The Sheetwrite pivot's header row, and how many rows follow it. */
  readonly pivotRow: number;
  readonly pivotRows: number;
  /** The row field as Excel's cube names it, such as `[Customers1446].[Region]`. */
  readonly field: string;
  /** For a hierarchy `field`, the level its compared items are members of, such as `Year`. */
  readonly level?: string;
  /** Each compared item: its key in Excel's member name (`null` for the grand total) and Sheetwrite's label. */
  readonly items: readonly (readonly [string | null, string | number])[];
}

/** One result row per measure and item of a {@link ModelComparison}. */
function model_result_rows(comparison: ModelComparison): ResultRow[] {
  const { pivotRow: top, pivotRows: count, field, level } = comparison;
  const members = level === undefined ? field : `${field}.[${level}]`;
  const labels = `${a1(top, 0)}:${a1(top + count, 0)}`;
  const rows: ResultRow[] = [];
  comparison.measures.forEach((measure, index) => {
    const column = `${a1(top, index + 1)}:${a1(top + count, index + 1)}`;
    for (const [key, label] of comparison.items) {
      const member = key === null ? "" : `,"${field}","${members}.&[${key}]"`;
      const excel = `GETPIVOTDATA("[Measures].[${measure.name}]",${DAX_EXCEL_PIVOT}${member})`;
      const wanted = typeof label === "number" ? String(label) : `"${label}"`;
      const sheetwrite = `INDEX(${column},MATCH(${wanted},${labels},0))`;
      rows.push({
        what: `${measure.name}, ${label}`,
        excel: `=IFERROR(ROUND(${excel},6)&"",ROUND(${sheetwrite},6)&"")`,
      });
    }
  });
  return rows;
}

/** Orders for the USERELATIONSHIP check: order day, ship day and amount; day 9 is not a day. */
const SHIP_ORDERS: Input[][] = [
  [1, 2, 10],
  [1, 3, 20],
  [2, 2, 5],
  [3, 5, 7],
  [4, 4, 1],
  [5, 9, 100],
];
/** Days and their weeks; day 6 has no orders. */
const SHIP_DAYS: Input[][] = [
  [1, 1],
  [2, 1],
  [3, 1],
  [4, 2],
  [5, 2],
  [6, 2],
];

/** The USERELATIONSHIP check's measures; Excel's values are in its steps file. */
const SHIP_MEASURES = [
  { id: "ship-ordered", name: "DAX Ordered", formula: "=SUM(Orders1446u[Amount])" },
  {
    id: "ship-shipped",
    name: "DAX Shipped",
    formula:
      "=CALCULATE(SUM(Orders1446u[Amount]), USERELATIONSHIP(Orders1446u[ShipDay], Days1446u[Day]))",
  },
  {
    id: "ship-count",
    name: "DAX Shipped Count",
    formula:
      "=CALCULATE(COUNTROWS(Orders1446u), USERELATIONSHIP(Days1446u[Day], Orders1446u[ShipDay]))",
  },
].map((measure) => ({ ...measure, table: "orders1446u" }));

/** The USERELATIONSHIP check's relationships: by order day, and inactive by ship day. */
const SHIP_RELATIONSHIPS: TableRelationship[] = [
  {
    id: "orders1446u-order-day",
    from: { table: "orders1446u", column: "orderday" },
    to: { table: "days1446u", column: "day" },
  },
  {
    id: "orders1446u-ship-day",
    from: { table: "orders1446u", column: "shipday" },
    to: { table: "days1446u", column: "day" },
    active: false,
  },
];

/** The pivot's label rows: its header, the two weeks and the grand total. */
const SHIP_PIVOT_ROWS = 3;

/**
 * Check dax-userelationship: a measure that turns on an inactive relationship
 * with `USERELATIONSHIP`, in a Sheetwrite model pivot, against Excel's data
 * model, as `dax-measures` compares its measures.
 */
function dax_userelationship_check(): BuiltCheck {
  const sheet = new CheckSheet("c1446u", "dax-userelationship");
  sheet.grid(INPUT_ROW, 0, [["OrderDay", "ShipDay", "Amount"], ...SHIP_ORDERS]);
  sheet.grid(INPUT_ROW, 4, [["Day", "Week"], ...SHIP_DAYS]);
  sheet.grid(INPUT_ROW, DAX_MEASURES_COL, [
    ["Measure", "Formula"],
    ...SHIP_MEASURES.map((measure) => [measure.name, measure.formula.slice(1)]),
  ]);
  sheet.tables = [
    {
      id: "orders1446u",
      name: "Orders1446u",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + SHIP_ORDERS.length, 2),
      columns: ["OrderDay", "ShipDay", "Amount"].map((name) => ({ id: name.toLowerCase(), name })),
      headerRow: true,
      totalsRow: false,
    },
    {
      id: "days1446u",
      name: "Days1446u",
      range: range(sheet.id, INPUT_ROW, 4, INPUT_ROW + SHIP_DAYS.length, 5),
      columns: ["Day", "Week"].map((name) => ({ id: name.toLowerCase(), name })),
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.pivots = [
    {
      id: "shipped-by-week",
      name: "Shipped by week",
      source: {
        model: { table: "orders1446u", fields: [{ table: "days1446u", column: "week" }] },
      },
      anchor: { row: DAX_PIVOT_ROW, col: 0 },
      rows: [0],
      columns: [],
      values: SHIP_MEASURES.map((measure) => ({ measure: measure.id })),
    },
  ];
  sheet.results(
    INPUT_ROW,
    DAX_RESULTS_COL,
    model_result_rows({
      measures: SHIP_MEASURES,
      pivotRow: DAX_PIVOT_ROW,
      pivotRows: SHIP_PIVOT_ROWS,
      field: "[Days1446u].[Week]",
      items: [
        ["1", 1],
        ["2", 2],
        [null, "Grand Total"],
      ],
    }),
  );
  sheet.intro(
    "dax-userelationship (#1446): USERELATIONSHIP against Excel's data model",
    `Excel for Windows only; on a Mac, skip it. Sheetwrite's pivot at A${DAX_PIVOT_ROW + 1} is written as plain values; the steps build the same model in Excel, so the Excel column shows Excel's own values.`,
    [
      "Select Data › Relationships › New. Table: Orders1446u, Column: OrderDay. Related Table: Days1446u, Related Column: Day. Select OK.",
      "Select New again. Table: Orders1446u, Column: ShipDay. Related Table: Days1446u, Related Column: Day. Select OK. The list shows it as not active; if it shows Active, select it and Deactivate. Select Close.",
      "Select Insert › PivotTable › From Data Model. Choose Existing Worksheet, location dax-userelationship!$Q$9, then OK.",
      "In PivotTable Fields, right-click Orders1446u › Add Measure for each measure in I10:J12: its name, and its formula after the =.",
      "Tick Days1446u › Week, which goes to Rows, and the three measures, which go to Values. Every Same cell should be TRUE.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "USERELATIONSHIP against Excel's data model",
      issues: "#1446",
      seconds: 240,
    },
    sheet,
  };
}

const MILLISECONDS_PER_DAY = 86_400_000;
/** Day 0 of the worksheet date system. */
const SERIAL_ORIGIN = Date.UTC(1899, 11, 30);

/** The worksheet serial of a date. */
function date_serial(year: number, month: number, day: number): number {
  return Math.round((Date.UTC(year, month - 1, day) - SERIAL_ORIGIN) / MILLISECONDS_PER_DAY);
}

/** Sales for the time-intelligence check: year, month, day and amount. */
const TIME_SALES: readonly (readonly [number, number, number, number])[] = [
  [2025, 1, 5, 10],
  [2025, 1, 20, 5],
  [2025, 2, 3, 7],
  [2025, 3, 31, 2],
  [2025, 4, 1, 9],
  [2025, 7, 15, 4],
  [2025, 12, 31, 1],
  [2026, 1, 5, 20],
  [2026, 2, 10, 3],
  [2026, 3, 1, 6],
  [2026, 7, 1, 8],
];
const TIME_FIRST_DAY = date_serial(2025, 1, 1);
const TIME_LAST_DAY = date_serial(2026, 12, 31);
/** The dates table sits right of Excel's PivotTable at Q9, clear of both pivots. */
const TIME_DATES_COL = 23;
/** Sheetwrite's pivot sits below the eleven sales. */
const TIME_PIVOT_ROW = INPUT_ROW + TIME_SALES.length + 3;
/** The pivot's label rows: its header, the two years and the grand total. */
const TIME_PIVOT_ROWS = 3;

/** The time-intelligence check's measures; Excel's values are in its steps file. */
const TIME_MEASURES = [
  { id: "time-sales", name: "DAX Sales", formula: "=SUM(Sales1446t[Amount])" },
  { id: "time-ytd", name: "DAX YTD", formula: "=TOTALYTD([DAX Sales], Dates1446t[Date])" },
  {
    id: "time-last-year",
    name: "DAX LY",
    formula: "=CALCULATE([DAX Sales], SAMEPERIODLASTYEAR(Dates1446t[Date]))",
  },
  {
    id: "time-fiscal-ytd",
    name: "DAX Fiscal YTD",
    formula: '=TOTALYTD([DAX Sales], Dates1446t[Date], "6/30")',
  },
  {
    id: "time-month-ago",
    name: "DAX Month Ago",
    formula: "=CALCULATE([DAX Sales], DATEADD(Dates1446t[Date], -1, MONTH))",
  },
].map((measure) => ({ ...measure, table: "sales1446t" }));

/** The time-intelligence check's relationship: sales by date to every day of 2025 and 2026. */
const TIME_RELATIONSHIPS: TableRelationship[] = [
  {
    id: "sales1446t-date",
    from: { table: "sales1446t", column: "date" },
    to: { table: "dates1446t", column: "date" },
  },
];

/**
 * Check dax-time-intelligence: time-intelligence measures over a table of
 * dates, in a Sheetwrite model pivot by year, against Excel's data model, as
 * `dax-measures` compares its measures.
 */
function dax_time_intelligence_check(): BuiltCheck {
  const sheet = new CheckSheet("c1446t", "dax-time-intelligence");
  const date_style = { numberFormat: { code: DATE_FORMAT } };
  sheet.grid(INPUT_ROW, 0, [["Date", "Amount"]]);
  TIME_SALES.forEach(([year, month, day, amount], index) => {
    sheet.put(INPUT_ROW + 1 + index, 0, date_serial(year, month, day), date_style);
    sheet.put(INPUT_ROW + 1 + index, 1, amount);
  });
  sheet.grid(INPUT_ROW, TIME_DATES_COL, [["Date", "Year"]]);
  for (let day = TIME_FIRST_DAY; day <= TIME_LAST_DAY; day++) {
    const row = INPUT_ROW + 1 + day - TIME_FIRST_DAY;
    sheet.put(row, TIME_DATES_COL, day, date_style);
    sheet.put(
      row,
      TIME_DATES_COL + 1,
      new Date(SERIAL_ORIGIN + day * MILLISECONDS_PER_DAY).getUTCFullYear(),
    );
  }
  sheet.grid(INPUT_ROW, DAX_MEASURES_COL, [
    ["Measure", "Formula"],
    ...TIME_MEASURES.map((measure) => [measure.name, measure.formula.slice(1)]),
  ]);
  sheet.tables = [
    {
      id: "sales1446t",
      name: "Sales1446t",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + TIME_SALES.length, 1),
      columns: [
        { id: "date", name: "Date" },
        { id: "amount", name: "Amount" },
      ],
      headerRow: true,
      totalsRow: false,
    },
    {
      id: "dates1446t",
      name: "Dates1446t",
      range: range(
        sheet.id,
        INPUT_ROW,
        TIME_DATES_COL,
        INPUT_ROW + 1 + TIME_LAST_DAY - TIME_FIRST_DAY,
        TIME_DATES_COL + 1,
      ),
      columns: [
        { id: "date", name: "Date" },
        { id: "year", name: "Year" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.pivots = [
    {
      id: "time-by-year",
      name: "Time intelligence by year",
      source: { model: { table: "sales1446t", fields: [{ table: "dates1446t", column: "year" }] } },
      anchor: { row: TIME_PIVOT_ROW, col: 0 },
      rows: [0],
      columns: [],
      values: TIME_MEASURES.map((measure) => ({ measure: measure.id })),
    },
  ];
  sheet.results(
    INPUT_ROW,
    DAX_RESULTS_COL,
    model_result_rows({
      measures: TIME_MEASURES,
      pivotRow: TIME_PIVOT_ROW,
      pivotRows: TIME_PIVOT_ROWS,
      field: "[Dates1446t].[Year]",
      items: [
        ["2025", 2025],
        ["2026", 2026],
        [null, "Grand Total"],
      ],
    }),
  );
  sheet.intro(
    "dax-time-intelligence (#1446): time intelligence against Excel's data model",
    `Excel for Windows only; on a Mac, skip it. Sheetwrite's pivot at A${TIME_PIVOT_ROW + 1} is written as plain values; the steps build the same model in Excel, so the Excel column shows Excel's own values.`,
    [
      "Select Data › Relationships › New. Table: Sales1446t, Column: Date. Related Table: Dates1446t, Related Column: Date. Select OK, then Close.",
      "Select Insert › PivotTable › From Data Model. Choose Existing Worksheet, location dax-time-intelligence!$Q$9, then OK.",
      "In PivotTable Fields, right-click Sales1446t › Add Measure for each measure in I10:J14, in order: its name, and its formula after the =.",
      "Tick Dates1446t › Year, which goes to Rows, and the five measures, which go to Values. Every Same cell should be TRUE.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "Time intelligence against Excel's data model",
      issues: "#1446",
      seconds: 240,
    },
    sheet,
  };
}

/** Sales for the model-axis check: customer and quantity; `c9` is not a customer. */
const AXIS_SALES: Input[][] = [
  ["c1", 2],
  ["c2", 1],
  ["c1", 3],
  ["c3", 4],
  ["c9", 5],
];
/** Customers and their regions; `c4` (West) has no sales. */
const AXIS_CUSTOMERS: Input[][] = [
  ["c1", "North"],
  ["c2", "South"],
  ["c3", "North"],
  ["c4", "West"],
];
/** The pivot's label rows: its header, three regions, the blank region and the grand total. */
const AXIS_PIVOT_ROWS = 5;

/** The model-axis check's measures; Excel's values are in its steps file. */
const AXIS_MEASURES = [
  { id: "axis-units", name: "Axis Units", formula: "=SUM(Sales1446a[Qty])" },
  { id: "axis-clients", name: "Axis Clients", formula: "=COUNTROWS(Customers1446a)" },
].map((measure) => ({ ...measure, table: "sales1446a" }));

const AXIS_RELATIONSHIPS: TableRelationship[] = [
  {
    id: "sales1446a-customer",
    from: { table: "sales1446a", column: "customer" },
    to: { table: "customers1446a", column: "id" },
  },
];

/**
 * Check dax-model-axis: the items a Sheetwrite model pivot lists, against
 * Excel's PivotTable over its data model. West has no sales but a customer,
 * so `DAX Clients` keeps it; the unmatched sale makes a "(blank)" region.
 */
function dax_model_axis_check(): BuiltCheck {
  const sheet = new CheckSheet("c1446a", "dax-model-axis");
  sheet.grid(INPUT_ROW, 0, [["Customer", "Qty"], ...AXIS_SALES]);
  sheet.grid(INPUT_ROW, 3, [["ID", "Region"], ...AXIS_CUSTOMERS]);
  sheet.grid(INPUT_ROW, DAX_MEASURES_COL, [
    ["Measure", "Formula"],
    ...AXIS_MEASURES.map((measure) => [measure.name, measure.formula.slice(1)]),
  ]);
  sheet.tables = [
    {
      id: "sales1446a",
      name: "Sales1446a",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + AXIS_SALES.length, 1),
      columns: [
        { id: "customer", name: "Customer" },
        { id: "qty", name: "Qty" },
      ],
      headerRow: true,
      totalsRow: false,
    },
    {
      id: "customers1446a",
      name: "Customers1446a",
      range: range(sheet.id, INPUT_ROW, 3, INPUT_ROW + AXIS_CUSTOMERS.length, 4),
      columns: [
        { id: "id", name: "ID" },
        { id: "region", name: "Region" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.pivots = [
    {
      id: "axis-by-region",
      name: "Items by region",
      source: {
        model: { table: "sales1446a", fields: [{ table: "customers1446a", column: "region" }] },
      },
      anchor: { row: DAX_PIVOT_ROW, col: 0 },
      rows: [0],
      columns: [],
      values: AXIS_MEASURES.map((measure) => ({ measure: measure.id })),
    },
  ];
  sheet.results(
    INPUT_ROW,
    DAX_RESULTS_COL,
    model_result_rows({
      measures: AXIS_MEASURES,
      pivotRow: DAX_PIVOT_ROW,
      pivotRows: AXIS_PIVOT_ROWS,
      field: "[Customers1446a].[Region]",
      items: [
        ["North", "North"],
        ["South", "South"],
        ["West", "West"],
        [null, "Grand Total"],
      ],
    }),
  );
  sheet.intro(
    "dax-model-axis (#1446): the items of a model pivot against Excel's data model",
    `Excel for Windows only; on a Mac, skip it. Sheetwrite's pivot at A${DAX_PIVOT_ROW + 1} is written as plain values; the steps build the same model in Excel, so the Excel column shows Excel's own values.`,
    [
      "Select Data › Relationships › New. Table: Sales1446a, Column: Customer. Related Table: Customers1446a, Related Column: ID. Select OK, then Close.",
      "Select Insert › PivotTable › From Data Model. Choose Existing Worksheet, location dax-model-axis!$Q$9, then OK.",
      "In PivotTable Fields, right-click Sales1446a › Add Measure for each measure in I10:J11: its name, and its formula after the =.",
      "Tick Customers1446a › Region, which goes to Rows, and the two measures, which go to Values. Compare the rows of the two pivots too: both list North, South, West and (blank). Every Same cell should be TRUE.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "Model pivot items against Excel's data model",
      issues: "#1446",
      seconds: 180,
    },
    sheet,
  };
}

/** Orders for the calculated-column check: customer, quantity and price. */
const CALC_ORDERS: Input[][] = [
  ["c1", 2, 10],
  ["c2", 1, 20],
  ["c1", 3, 5],
  ["c3", 4, 7],
  ["c9", 5, 1],
];
/** The calculated columns of `Orders1446c`; Excel's rows are in the steps file. */
const CALC_COLUMNS = [
  { id: "revenue", name: "Revenue", formula: "=Orders1446c[Qty] * [Price]" },
  { id: "size", name: "Size", formula: '=IF([Qty] > 2, "big", "small")' },
].map((column) => ({ ...column, table: "orders1446c" }));
/** The calculated-column check's measures; Excel's values are in its steps file. */
const CALC_MEASURES = [
  { id: "calc-units", name: "Calc Units", formula: "=SUM(Orders1446c[Qty])" },
  { id: "calc-takings", name: "Calc Takings", formula: "=SUM(Orders1446c[Revenue])" },
].map((measure) => ({ ...measure, table: "orders1446c" }));
/** The pivot's label rows: its header, the two sizes and the grand total. */
const CALC_PIVOT_ROWS = 3;

/** Sales for the hierarchy check: year, quarter, month and amount. */
const HIERARCHY_SALES: Input[][] = [
  [2023, "Q1", "Jan", 10],
  [2023, "Q1", "Feb", 20],
  [2023, "Q2", "Apr", 5],
  [2024, "Q1", "Jan", 7],
  [2024, "Q3", "Jul", 3],
  [2024, "Q3", "Aug", 4],
];
/** The hierarchy check's measure; Excel's values are in its steps file. */
const HIERARCHY_MEASURES = [
  {
    id: "hier-total",
    name: "Hier Total",
    formula: "=SUM(Sales1446h[Amount])",
    table: "sales1446h",
  },
];
/** `Sales1446h[Period]`: Year, Quarter, Month. */
const HIERARCHIES = [
  { id: "period", name: "Period", table: "sales1446h", levels: ["year", "quarter", "month"] },
];
/** The pivot's label rows: its header, every member of the three levels and the grand total. */
const HIERARCHY_PIVOT_ROWS = 13;

/**
 * Check dax-hierarchies: a model pivot over the levels of a hierarchy, with
 * a measure, against Excel's PivotTable over the same hierarchy of its data
 * model.
 */
function dax_hierarchies_check(): BuiltCheck {
  const sheet = new CheckSheet("c1446h", "dax-hierarchies");
  sheet.grid(INPUT_ROW, 0, [["Year", "Quarter", "Month", "Amount"], ...HIERARCHY_SALES]);
  sheet.grid(INPUT_ROW, 5, [
    ["Hierarchy", "Levels"],
    ["Period", "Year, Quarter, Month"],
  ]);
  sheet.grid(INPUT_ROW, DAX_MEASURES_COL, [
    ["Measure", "Formula"],
    ...HIERARCHY_MEASURES.map((measure) => [measure.name, measure.formula.slice(1)]),
  ]);
  sheet.tables = [
    {
      id: "sales1446h",
      name: "Sales1446h",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + HIERARCHY_SALES.length, 3),
      columns: ["Year", "Quarter", "Month", "Amount"].map((name) => ({
        id: name.toLowerCase(),
        name,
      })),
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.pivots = [
    {
      id: "hier-by-period",
      name: "Sales by period",
      source: {
        model: {
          table: "sales1446h",
          fields: ["year", "quarter", "month"].map((column) => ({ table: "sales1446h", column })),
        },
      },
      anchor: { row: DAX_PIVOT_ROW, col: 0 },
      rows: [0, 1, 2],
      columns: [],
      values: HIERARCHY_MEASURES.map((measure) => ({ measure: measure.id })),
    },
  ];
  sheet.results(
    INPUT_ROW,
    DAX_RESULTS_COL,
    model_result_rows({
      measures: HIERARCHY_MEASURES,
      pivotRow: DAX_PIVOT_ROW,
      pivotRows: HIERARCHY_PIVOT_ROWS,
      field: "[Sales1446h].[Period]",
      level: "Year",
      items: [
        ["2023", 2023],
        ["2024", 2024],
        [null, "Grand Total"],
      ],
    }),
  );
  sheet.intro(
    "dax-hierarchies (#1446): a hierarchy against Excel's data model",
    `Excel for Windows only; on a Mac, skip it. Sheetwrite's pivot at A${DAX_PIVOT_ROW + 1} is written as plain values; the steps build the same hierarchy in Excel, so the Excel column shows Excel's own values.`,
    [
      "Select Sales1446h, then Power Pivot › Add to Data Model. In the Power Pivot window, select Home › Diagram View. In the Sales1446h table, select Year, Quarter and Month with Ctrl, right-click › Create Hierarchy, and name it Period.",
      "Close the Power Pivot window. Select Insert › PivotTable › From Data Model. Choose Existing Worksheet, location dax-hierarchies!$Q$9, then OK.",
      "In PivotTable Fields, right-click Sales1446h › Add Measure: name Hier Total, formula SUM(Sales1446h[Amount]).",
      "Tick Sales1446h › Period, which goes to Rows, and Hier Total, which goes to Values. Every Same cell should be TRUE.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "Hierarchies against Excel's data model",
      issues: "#1446",
      seconds: 240,
    },
    sheet,
  };
}

/**
 * Check dax-calculated-columns: a model pivot grouped by a calculated column,
 * with a measure over another, against Excel's PivotTable over its data
 * model with the same calculated columns.
 */
function dax_calculated_columns_check(): BuiltCheck {
  const sheet = new CheckSheet("c1446c", "dax-calculated-columns");
  sheet.grid(INPUT_ROW, 0, [["Customer", "Qty", "Price"], ...CALC_ORDERS]);
  sheet.grid(INPUT_ROW, 4, [
    ["Column", "Formula"],
    ...CALC_COLUMNS.map((column) => [column.name, column.formula.slice(1)]),
  ]);
  sheet.grid(INPUT_ROW, DAX_MEASURES_COL, [
    ["Measure", "Formula"],
    ...CALC_MEASURES.map((measure) => [measure.name, measure.formula.slice(1)]),
  ]);
  sheet.tables = [
    {
      id: "orders1446c",
      name: "Orders1446c",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + CALC_ORDERS.length, 2),
      columns: [
        { id: "customer", name: "Customer" },
        { id: "qty", name: "Qty" },
        { id: "price", name: "Price" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.pivots = [
    {
      id: "calc-by-size",
      name: "Orders by size",
      source: {
        model: { table: "orders1446c", fields: [{ table: "orders1446c", column: "size" }] },
      },
      anchor: { row: DAX_PIVOT_ROW, col: 0 },
      rows: [0],
      columns: [],
      values: CALC_MEASURES.map((measure) => ({ measure: measure.id })),
    },
  ];
  sheet.results(
    INPUT_ROW,
    DAX_RESULTS_COL,
    model_result_rows({
      measures: CALC_MEASURES,
      pivotRow: DAX_PIVOT_ROW,
      pivotRows: CALC_PIVOT_ROWS,
      field: "[Orders1446c].[Size]",
      items: [
        ["big", "big"],
        ["small", "small"],
        [null, "Grand Total"],
      ],
    }),
  );
  sheet.intro(
    "dax-calculated-columns (#1446): calculated columns against Excel's data model",
    `Excel for Windows only; on a Mac, skip it. Sheetwrite's pivot at A${DAX_PIVOT_ROW + 1} is written as plain values; the steps build the same model in Excel, so the Excel column shows Excel's own values.`,
    [
      "Select Orders1446c, then Power Pivot › Add to Data Model. In the Power Pivot window, on the Orders1446c tab, double-click Add Column for each column in E10:F11: type its name, then its formula, with the =, in the formula bar.",
      "Close the Power Pivot window. Select Insert › PivotTable › From Data Model. Choose Existing Worksheet, location dax-calculated-columns!$Q$9, then OK.",
      "In PivotTable Fields, right-click Orders1446c › Add Measure for each measure in I10:J11: its name, and its formula after the =.",
      "Tick Orders1446c › Size, which goes to Rows, and the two measures, which go to Values. Every Same cell should be TRUE.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "Calculated columns against Excel's data model",
      issues: "#1446",
      seconds: 240,
    },
    sheet,
  };
}

const ORDERS_EDIT_ROW = INPUT_ROW + 1;
const ORDERS_EDITED_AMOUNT = 125;

/** Check measures-model: the measures stay in Sheetwrite's metadata through an Excel save. */
function measures_model_check(): BuiltCheck {
  const sheet = new CheckSheet("c13", "measures-model");
  sheet.grid(INPUT_ROW, 0, [["Region", "Amount"], ...ORDERS]);
  sheet.tables = [
    {
      id: "orders",
      name: "Orders",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + ORDERS.length, 1),
      columns: [
        { id: "region", name: "Region" },
        { id: "amount", name: "Amount" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.results(INPUT_ROW, 3, content_rows([[a1(ORDERS_EDIT_ROW, 1), ORDERS_EDIT_ROW, 1]]));
  sheet.intro(
    "measures-model (#230): measures kept through Excel",
    "The measures Revenue and Share live in Sheetwrite's hidden metadata sheet. The script imports the saved file.",
    [`Change B${ORDERS_EDIT_ROW + 1} from 120 to ${ORDERS_EDITED_AMOUNT}.`],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "13. Measures with no relationships through Excel",
      issues: "#230",
      seconds: 5,
    },
    sheet,
    steps: (grid) => {
      grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: sheet.id, row: ORDERS_EDIT_ROW, col: 1 },
            value: { kind: "literal", value: ORDERS_EDITED_AMOUNT },
          },
        ],
      });
    },
  };
}

/** Check dashboard: a dashboard, written as a worksheet of values and a chart. */
function dashboard_check(): BuiltCheck {
  const name = "dashboard";
  return {
    info: {
      sheet: name,
      check: "dashboard (#231): a dashboard in Excel",
      issues: "#231",
      seconds: 0,
    },
    dashboards: [dashboard_sheet(name)],
  };
}

function dashboard_sheet(name: string): SheetSnapshot {
  return {
    id: "c14",
    name,
    order: 0,
    kind: "dashboard",
    rowCount: 0,
    columns: [],
    cells: [],
    dashboard: {
      items: [
        { id: "sales", box: { x: 0, y: 0, w: 5, h: 7 }, kind: "pivot", pivot: "by-region-14" },
        {
          id: "region",
          box: { x: 5, y: 0, w: 2, h: 7 },
          kind: "slicer",
          field: { table: "orders", column: "region" },
          selected: ["East", "North", "West"],
        },
        { id: "kpi", box: { x: 7, y: 0, w: 3, h: 2 }, kind: "kpi", measure: "revenue" },
        {
          id: "chart-item",
          box: { x: 0, y: 7, w: 7, h: 9 },
          kind: "chart",
          chart: "revenue-chart",
        },
      ],
    },
    pivots: [model_pivot("by-region-14", 0, 0)],
    charts: [
      {
        id: "revenue-chart",
        kind: "column",
        title: "Revenue by region",
        anchor: { row: 0, col: 0, offsetX: 0, offsetY: 0, width: 480, height: 288 },
        series: [],
        pivot: "by-region-14",
        pivotValues: [1],
      },
    ],
  };
}

// ---------------------------------------------------------------- Queries and links

/** Check query-refresh: a saved query refreshes in Excel. Its output starts out stale. */
function query_check(): { check: BuiltCheck; query: SavedQuery } {
  const sheet = new CheckSheet("c08", "query-refresh");
  const csv = readFileSync(resolve(ROOT, "test/fixtures/excel-checks/people.csv"), "utf8")
    .trim()
    .split("\n");
  const people = csv.slice(1).map((line) => line.split(","));
  sheet.grid(INPUT_ROW, 0, [["Name", "Age"], ...people.map(([name]) => [name ?? "", 0])]);
  sheet.tables = [
    {
      id: "people",
      name: "People",
      range: range(sheet.id, INPUT_ROW, 0, INPUT_ROW + people.length, 1),
      columns: [
        { id: "Name", name: "Name" },
        { id: "Age", name: "Age" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  sheet.results(
    INPUT_ROW,
    3,
    people.flatMap((_, index) =>
      content_rows(cells_of(INPUT_ROW + 1 + index, INPUT_ROW + 1 + index, 0, 1)),
    ),
  );
  sheet.intro(
    "query-refresh (#227): a saved query refreshes in Excel",
    "Query People reads test/fixtures/excel-checks/people.csv on GitHub. Its table starts with ages of 0; a refresh loads the file.",
    [
      'If a yellow Security Warning bar shows, select Enable Content. If Excel asks to update links, select "Don\'t Update".',
      "Select Data › Refresh All.",
      "If Excel asks how to connect, choose Anonymous and Connect. If it asks for a privacy level, choose Public and Save.",
    ],
  );
  const query: SavedQuery = {
    id: "People",
    name: "People",
    output: {
      anchor: { sheet: sheet.id, row: INPUT_ROW, col: 0 },
      table: "people",
      tableName: "People",
    },
    source: {
      kind: "csv",
      sourceId: "people-csv",
      locator:
        "https://raw.githubusercontent.com/chh-ay/sheetwrite/develop/test/fixtures/excel-checks/people.csv",
      delimiter: 44,
      headers: true,
      emptyIsNull: true,
      columns: [
        { id: "Name", name: "Name", type: "text" },
        { id: "Age", name: "Age", type: "number" },
      ],
    },
    steps: [],
  };
  return {
    check: {
      info: {
        sheet: sheet.name,
        check: "8. A saved query refreshes in Excel",
        issues: "#227",
        seconds: 45,
      },
      sheet,
      steps: (grid) => {
        // A refresh loads people.csv; write its rows as the query would.
        grid.applyTransaction({
          patches: people.flatMap(([name, age], index) => [
            {
              op: "set" as const,
              addr: { sheet: sheet.id, row: INPUT_ROW + 1 + index, col: 0 },
              value: { kind: "literal" as const, value: name ?? "" },
            },
            {
              op: "set" as const,
              addr: { sheet: sheet.id, row: INPUT_ROW + 1 + index, col: 1 },
              value: { kind: "literal" as const, value: Number(age) },
            },
          ]),
        });
      },
    },
    query,
  };
}

/** Check external-links: links with saved values; external-link-added: a link Sheetwrite added for a formula. */
function link_checks(): BuiltCheck[] {
  const saved = new CheckSheet("c10", "external-links");
  const saved_formulas: [string, Input][] = [
    ["Budget C10", formula("=[Budget.xlsx]Annual!C10")],
    ["Budget C10 + C11", formula("=SUM([Budget.xlsx]Annual!C10:C11)")],
    ["Twice C10", formula("=[Budget.xlsx]Annual!C10*2")],
  ];
  saved.grid(INPUT_ROW, 0, [["Reads", "Formula"], ...saved_formulas]);
  saved.results(
    INPUT_ROW,
    3,
    saved_formulas.flatMap((_, index) => {
      const ref = a1(INPUT_ROW + 1 + index, 1);
      return [
        { what: `${ref} value`, excel: shown(ref) },
        { what: `${ref} formula`, excel: link_content(ref) },
      ];
    }),
  );
  saved.intro(
    "external-links (#226): external links from a Sheetwrite workbook",
    "Budget.xlsx is not next to this file, so Excel shows the values Sheetwrite saved with the link. Edit Links is read by the script. The formulas are compared without the folder Excel shows for a closed book.",
    [],
  );
  const added = new CheckSheet("c11", "external-link-added");
  added.grid(INPUT_ROW, 0, [
    ["Reads", "Formula"],
    ["Prices B2", formula("=[Prices.xlsx]List!B2")],
  ]);
  const ref = a1(INPUT_ROW + 1, 1);
  added.results(INPUT_ROW, 3, [
    { what: `${ref} value`, excel: shown(ref) },
    { what: `${ref} formula`, excel: link_content(ref) },
  ]);
  added.intro(
    "external-link-added (#226): a link Sheetwrite added for a book a formula names",
    "The workbook had no link for Prices.xlsx, so the export added one without values, as Excel does.",
    [],
  );
  return [
    {
      info: {
        sheet: saved.name,
        check: "10. External links from a Sheetwrite workbook",
        issues: "#226",
        seconds: 0,
      },
      sheet: saved,
    },
    {
      info: { sheet: added.name, check: "11. A link Sheetwrite added", issues: "#226", seconds: 0 },
      sheet: added,
    },
  ];
}

// ---------------------------------------------------------------- Charts

const SALES: readonly (readonly [string | null, string, number])[] = [
  ["East", "Retail", 10],
  [null, "Online", 7],
  ["West", "Retail", 4],
  [null, "Online", 11],
];
const SEGMENT_ORDERS: readonly (readonly [string, string, number])[] = [
  ["East", "Retail", 10],
  ["East", "Online", 7],
  ["West", "Retail", 4],
  ["West", "Online", 11],
  ["North", "Retail", 6],
];
const CHART_SIZE = { offsetX: 0, offsetY: 0, width: 480, height: 288 };
const SEGMENT_TABLE_ROW = INPUT_ROW + 8;
const SEGMENT_PIVOT_ROW = SEGMENT_TABLE_ROW + SEGMENT_ORDERS.length + 3;
/** Row of `West` in the Sales range, which the user renames. */
export const RENAMED_REGION_ROW = INPUT_ROW + 3;

/** Check chart-levels: two levels of category labels, from cells and from a pivot. */
function chart_levels_check(after_steps: boolean): BuiltCheck {
  const sheet = new CheckSheet("c15", "chart-levels");
  const sales = SALES.map(([region, segment, amount], index) =>
    after_steps && INPUT_ROW + 1 + index === RENAMED_REGION_ROW
      ? ["North", segment, amount]
      : [region, segment, amount],
  );
  sheet.grid(INPUT_ROW, 0, [["Region", "Segment", "Amount"], ...sales]);
  sheet.grid(SEGMENT_TABLE_ROW, 0, [["Region", "Segment", "Amount"], ...SEGMENT_ORDERS]);
  sheet.tables = [
    {
      id: "segment-orders",
      name: "SegmentOrders",
      range: range(sheet.id, SEGMENT_TABLE_ROW, 0, SEGMENT_TABLE_ROW + SEGMENT_ORDERS.length, 2),
      columns: [
        { id: "region", name: "Region" },
        { id: "segment", name: "Segment" },
        { id: "amount", name: "Amount" },
      ],
      headerRow: true,
      totalsRow: false,
    },
  ];
  const segment_pivot = (id: string, name: string, anchor_row: number): PivotDefinition => ({
    id,
    name,
    source: { table: "segment-orders" },
    anchor: { row: anchor_row, col: 0 },
    rows: [0, 1],
    columns: [],
    values: [{ field: 2, aggregation: "SUM" }],
  });
  sheet.pivots = [segment_pivot("by-segment", "Sales by segment", SEGMENT_PIVOT_ROW)];
  const sales_chart = (
    id: string,
    kind: "column" | "bar",
    row: number,
    title: string,
  ): ChartDefinition => ({
    id,
    kind,
    title,
    anchor: { row, col: 4, ...CHART_SIZE },
    series: [
      {
        nameRange: range(sheet.id, INPUT_ROW, 2, INPUT_ROW, 2),
        values: range(sheet.id, INPUT_ROW + 1, 2, INPUT_ROW + SALES.length, 2),
        categories: range(sheet.id, INPUT_ROW + 1, 0, INPUT_ROW + SALES.length, 1),
      },
    ],
  });
  sheet.charts = [
    sales_chart("levels", "column", INPUT_ROW, "Amount by region and segment"),
    {
      ...sales_chart("one-row", "bar", INPUT_ROW + 16, "One row of labels"),
      axes: { multiLevelLabels: false },
    },
    {
      id: "pivot-chart",
      kind: "column",
      title: "Sales by segment",
      anchor: { row: INPUT_ROW + 32, col: 4, ...CHART_SIZE },
      series: [],
      pivot: "by-segment",
    },
  ];
  sheet.intro(
    "chart-levels (#501): multi-level category labels",
    "Charts over A10:B13, a PivotChart over the pivot at A" +
      `${SEGMENT_PIVOT_ROW + 1}, and a dashboard chart on sheet chart-levels-board. The script reads the charts Excel saves.`,
    [`Change A${RENAMED_REGION_ROW + 1} from West to North.`],
  );
  const board: SheetSnapshot = {
    id: "c15b",
    name: "chart-levels-board",
    order: 0,
    kind: "dashboard",
    rowCount: 0,
    columns: [],
    cells: [],
    dashboard: {
      items: [
        { id: "chart-item", box: { x: 0, y: 0, w: 6, h: 12 }, kind: "chart", chart: "board-chart" },
      ],
    },
    pivots: [segment_pivot("board-pivot", "Board sales", 0)],
    charts: [
      {
        id: "board-chart",
        kind: "column",
        title: "Board sales",
        anchor: { row: 0, col: 0, ...CHART_SIZE },
        series: [],
        pivot: "board-pivot",
      },
    ],
  };
  return {
    info: {
      sheet: sheet.name,
      check: "15. Multi-level category labels",
      issues: "#501",
      seconds: 5,
    },
    sheet,
    dashboards: [board],
  };
}

/** 2026-01-01 as an Excel date serial: the first day of chart-from-range's dates. */
const FIRST_DAY = 46_023;
const DAYS = 11;
const FIRST_YEAR = 2022;
const YEARS = 4;
const UNIT_PRICE = 12;
const UNIT_COST = 7;
/** First column of chart-from-range's last block, whose Date, Units and Revenue are selected as three ranges. */
const PICKED_COL = 22;
/** Region and store of each row of chart-from-range's second range: two levels of categories. */
const STORES = [
  ["East", "North"],
  ["East", "South"],
  ["West", "North"],
  ["West", "South"],
] as const;

/**
 * Check chart-from-range: the categories, series names and values Insert › Chart takes from
 * a selection. Excel's charts are compared with the charts Sheetwrite inserts
 * over the same cells, which the written file holds only after the steps.
 */
function chart_split_check(after_steps: boolean): BuiltCheck {
  const sheet = new CheckSheet("c20", "chart-from-range");
  const sales = (label: (index: number) => Input, count: number): Input[][] =>
    Array.from({ length: count }, (_, index) => [
      label(index),
      index + 1,
      (index + 1) * UNIT_PRICE,
    ]);
  // `pick` selects those columns of the block as separate ranges, as Ctrl-drag does.
  const blocks: {
    readonly col: number;
    readonly rows: readonly (readonly Input[])[];
    readonly pick?: readonly [number, ...number[]];
  }[] = [
    { col: 0, rows: [["Date", "Units", "Revenue"], ...sales(() => null, DAYS)] },
    {
      col: 4,
      rows: [
        ["Region", "Store", "Units", "Revenue"],
        ...STORES.map(([region, store], index) => [
          region,
          store,
          index + 1,
          (index + 1) * UNIT_PRICE,
        ]),
      ],
    },
    {
      col: 9,
      rows: [["Year", "Units", "Revenue"], ...sales((index) => FIRST_YEAR + index, YEARS)],
    },
    {
      col: 13,
      rows: [
        [null, "Units"],
        ...sales((index) => FIRST_YEAR + index, YEARS).map((row) => row.slice(0, 2)),
      ],
    },
    {
      col: 16,
      rows: [
        ["Region", "Q1", "Q2", "Q3", "Q4"],
        ["North", 1, 2, 3, 4],
        ["South", 5, 6, 7, 8],
      ],
    },
    {
      col: PICKED_COL,
      rows: [
        ["Date", "Store", "Units", "Cost", "Revenue"],
        ...sales(() => null, DAYS).map(([date, units, revenue], index) => [
          date ?? null,
          `Store ${index + 1}`,
          units ?? null,
          (index + 1) * UNIT_COST,
          revenue ?? null,
        ]),
      ],
      pick: [0, 2, 4],
    },
  ];
  for (const { col, rows } of blocks) sheet.grid(INPUT_ROW, col, rows);
  for (const col of [0, PICKED_COL]) {
    for (let day = 0; day < DAYS; day++) {
      sheet.put(INPUT_ROW + 1 + day, col, FIRST_DAY + day, { numberFormat: { code: DATE_FORMAT } });
    }
  }

  const selections = blocks.map(({ col, rows, pick }): ChartSource => {
    const last_row = INPUT_ROW + rows.length - 1;
    if (pick === undefined) {
      return [range(sheet.id, INPUT_ROW, col, last_row, col + (rows[0]?.length ?? 1) - 1)];
    }
    const column = (offset: number) =>
      range(sheet.id, INPUT_ROW, col + offset, last_row, col + offset);
    const [first, ...rest] = pick;
    return [column(first), ...rest.map(column)];
  });
  const refs = (selection: ChartSource) =>
    selection.map(({ start, end }) => `${a1(start.row, start.col)}:${a1(end.row, end.col)}`);
  const insert = "choose Insert › Charts › Column › Clustered Column";
  const singles = selections.filter((selection) => selection.length === 1).flatMap(refs);
  sheet.intro(
    "chart-from-range (#1420): categories and series of an inserted chart",
    "Excel splits each selection into categories, series names and values. The script compares the charts Excel saves with the charts Sheetwrite inserts over the same cells.",
    [
      `Select each of these in turn and ${insert}: ${singles.join("; ")}.`,
      ...selections
        .filter((selection) => selection.length > 1)
        .map((selection) => {
          const [first, ...rest] = refs(selection);
          return `Select ${first}, then hold Ctrl and select ${rest.join(" and ")}. Then ${insert}.`;
        }),
    ],
  );

  const steps: SheetwriteSteps = (grid) => {
    const source = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet.id);
    if (!source) throw new Error(`${sheet.name} is missing from the workbook`);
    sheet.charts = selections.map((selection, index) =>
      chartFromRange(
        selection,
        chartSourceReader(grid.store, source, selection),
        `split-${index + 1}`,
        source.columns.length,
      ),
    );
  };
  return {
    info: {
      sheet: sheet.name,
      check: "20. Categories and series of an inserted chart",
      issues: "#1420",
      seconds: 60,
    },
    sheet,
    ...(after_steps ? { steps } : {}),
  };
}

// ---------------------------------------------------------------- Formulas

/** Check text-percent-overflow: TEXT with a percent code past the largest number. */
function text_overflow_check(): BuiltCheck {
  const sheet = new CheckSheet("c09", "text-percent-overflow");
  const formulas = [
    'TEXT(9.99999999999999E+307,"0%")',
    'TEXT(-9.99999999999999E+307,"0.0%;(0.0%)")',
    'TEXT(1E+305,"0%%")',
  ];
  sheet.results(
    INPUT_ROW,
    0,
    formulas.map((formula) => ({ what: `=${formula}`, excel: shown(formula) })),
  );
  sheet.intro(
    "text-percent-overflow (#433): TEXT with a percent code past the largest number",
    "A percent sign multiplies by 100 first; near 9.99999999999999E+307 the product no longer fits.",
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "9. TEXT with a percent code past the largest number",
      issues: "#433",
      seconds: 0,
    },
    sheet,
  };
}

/** Check coercion: what Sheetwrite gives where Microsoft's function pages say nothing. */
function coercion_check(): BuiltCheck {
  const sheet = new CheckSheet("c25", "coercion");
  const empty = a1(INPUT_ROW, 6);
  const text = a1(INPUT_ROW, 7);
  const numbers = `${a1(INPUT_ROW, 8)}:${a1(INPUT_ROW + 1, 8)}`;
  sheet.put(INPUT_ROW, 7, "2");
  sheet.put(INPUT_ROW, 8, 1);
  sheet.put(INPUT_ROW + 1, 8, 2);
  const formulas = [
    `VALUE(${empty})`,
    `TEXT(${empty},"0.00")`,
    `WEEKNUM(${empty})`,
    "WEEKNUM(0)",
    "WEEKNUM(0,2)",
    `LARGE(${text},1)`,
    `PERCENTILE.INC(${text},0.5)`,
    `LOOKUP(${text},{-100;60;60},{1;2;3})`,
    'LOOKUP(2,1/({1;0;1}=1),{"a";"b";"c"})',
    "MATCH(1,{1,1,1},1)",
    `N(${numbers})`,
    `T(${numbers})`,
    `SUM(SEQUENCE(${numbers},2))`,
    `ROWS(HYPERLINK(${numbers},"Docs"))`,
  ];
  sheet.results(
    INPUT_ROW,
    0,
    formulas.map((source) => ({ what: `=${source}`, excel: shown(source) })),
  );
  sheet.intro(
    "coercion: coercion that Microsoft's function pages don't state",
    `${empty} is empty, ${text} holds the text 2, and ${numbers} hold 1 and 2.`,
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "25. Coercion the function pages don't state",
      issues: "none",
      seconds: 0,
    },
    sheet,
  };
}

/**
 * Check fraction-text-formats: the number format cases only Excel settles,
 * those no Excel capture has confirmed and those Excel 365 confirmed.
 */
function number_format_check(): BuiltCheck {
  const sheet = new CheckSheet("c16", "fraction-text-formats");
  const fixture: unknown = JSON.parse(
    readFileSync(resolve(ROOT, "test/fixtures/number-format-cases.json"), "utf8"),
  );
  if (
    !fixture ||
    typeof fixture !== "object" ||
    !("cases" in fixture) ||
    !Array.isArray(fixture.cases)
  ) {
    throw new Error("number-format-cases.json has no cases list");
  }
  const cases = fixture.cases.filter(
    (entry): entry is [number, string, string, string] =>
      Array.isArray(entry) &&
      typeof entry[0] === "number" &&
      typeof entry[1] === "string" &&
      /^(unsure|Excel 365): /.test(String(entry[3])),
  );
  sheet.put(INPUT_ROW, 0, "Value", BOLD);
  sheet.put(INPUT_ROW, 1, "Format code", BOLD);
  sheet.put(INPUT_ROW, 2, "Note", BOLD);
  cases.forEach(([value, code, , note], index) => {
    const row = INPUT_ROW + 1 + index;
    sheet.put(row, 0, value, { numberFormat: { code } });
    sheet.put(row, 1, code);
    sheet.put(row, 2, note);
  });
  sheet.widths.set(1, WIDE);
  sheet.widths.set(2, WIDE);
  sheet.results(
    INPUT_ROW,
    4,
    cases.map(([value, code], index) => {
      const row = INPUT_ROW + 2 + index;
      return { what: `${value} as ${code}`, excel: shown(`"["&TEXT(A${row},B${row})&"]"`) };
    }),
  );
  sheet.intro(
    "fraction-text-formats (#799, #809): Fraction and Text formats",
    "The cases of test/fixtures/number-format-cases.json noted as unsure or as confirmed in Excel 365. Brackets show leading and trailing spaces.",
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "16. Fraction and Text formats",
      issues: "#799, #809",
      seconds: 0,
    },
    sheet,
  };
}

const GROUPBY_RESULT_ROWS = 9;
const GROUPBY_COLUMNS = 3;

/** #605: where GROUPBY puts a blank key next to 0 and FALSE under one parent. */
function group_by_blank_key_check(): BuiltCheck {
  const sheet = new CheckSheet("c605", "groupby-blank-keys");
  const first = ["x", "x", "x", "y", "y", "y", "x", "y"];
  const second: (number | boolean | null)[] = [null, 0, false, null, 0, false, null, 0];
  sheet.grid(INPUT_ROW, 0, [
    ["Key 1", "Key 2", "Amount"],
    ...first.map((key, index) => [key, second[index] ?? null, index + 1]),
  ]);
  const last = INPUT_ROW + first.length + 1;
  const group_by = `GROUPBY(A${INPUT_ROW + 2}:B${last},C${INPUT_ROW + 2}:C${last},SUM)`;
  const rows: ResultRow[] = [];
  for (let row = 1; row <= GROUPBY_RESULT_ROWS; row++) {
    const parts = Array.from(
      { length: GROUPBY_COLUMNS },
      (_, col) => `INDEX(${group_by},${row},${col + 1})`,
    );
    rows.push({
      what: `Result row ${row}`,
      excel: shown(`TEXTJOIN(" | ",FALSE,${parts.join(",")})`),
    });
  }
  sheet.results(INPUT_ROW, 4, rows);
  sheet.intro(
    "Check #605: GROUPBY with a blank key beside 0 and FALSE",
    `=${group_by}, row by row; B${INPUT_ROW + 2}, B${INPUT_ROW + 5} and B${INPUT_ROW + 8} are blank. "#REF!" means the result has fewer rows.`,
    [],
  );
  return {
    info: { sheet: sheet.name, check: "groupby-blank-keys (#605)", issues: "#605", seconds: 0 },
    sheet,
  };
}

const SPILL_LENGTH = 3;

/** A spilling formula from Sheetwrite's export still spills in Excel. */
function spill_export_check(): BuiltCheck {
  const sheet = new CheckSheet("c-spill", "spill-export");
  sheet.formula(INPUT_ROW, 0, `=SEQUENCE(${SPILL_LENGTH})`);
  sheet.results(
    INPUT_ROW,
    2,
    Array.from({ length: SPILL_LENGTH }, (_, index) => {
      const ref = a1(INPUT_ROW + index, 0);
      return { what: `${ref} value`, excel: shown(ref) };
    }),
  );
  sheet.intro(
    "spill-export: a dynamic array formula Sheetwrite wrote",
    `A9 holds =SEQUENCE(${SPILL_LENGTH}). If Excel shows only 1, or =@SEQUENCE, the export lost the spill.`,
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "spill-export",
      issues: "found while building this file",
      seconds: 0,
    },
    sheet,
  };
}

/** A formula that reads an empty cell holds 0, alone and as a spilled element. */
function empty_reference_check(): BuiltCheck {
  const sheet = new CheckSheet("c-empty-ref", "empty-reference");
  const single = a1(INPUT_ROW, 0);
  const empty = a1(INPUT_ROW, 2);
  const spill_anchor = INPUT_ROW + 2;
  const gap = a1(spill_anchor + 1, 0);
  const spilled = `${a1(INPUT_ROW, 4)}:${a1(INPUT_ROW + 2, 4)}`;
  sheet.formula(INPUT_ROW, 0, `=${empty}`);
  sheet.put(INPUT_ROW, 4, 1);
  sheet.put(INPUT_ROW + 2, 4, 3);
  sheet.formula(spill_anchor, 0, `=${spilled}`);
  sheet.results(INPUT_ROW, 6, [
    { what: `${single} value`, excel: shown(single) },
    { what: `${gap} value (spilled gap)`, excel: shown(gap) },
    { what: `COUNT(${single})`, excel: shown(`COUNT(${single})`) },
    { what: `ISBLANK(${single})`, excel: shown(`ISBLANK(${single})`) },
    { what: `COUNTBLANK(${single})`, excel: shown(`COUNTBLANK(${single})`) },
    { what: `ISBLANK(${empty})`, excel: shown(`ISBLANK(${empty})`) },
  ]);
  sheet.intro(
    "empty-reference: a formula that reads an empty cell",
    `${single} holds =${empty}, an empty cell; ${a1(spill_anchor, 0)} spills ${spilled}, whose ${a1(INPUT_ROW + 1, 4)} is empty.`,
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "empty-reference",
      issues: "a formula cell that reads an empty cell",
      seconds: 0,
    },
    sheet,
  };
}

/** The defined name of the lambda-subtotal check, in the workbook's names. */
const LAMBDA_SUBTOTAL_NAME = { name: "VisibleTotal", formula: "=LAMBDA(r,SUBTOTAL(109,r))" };
const LAMBDA_SUBTOTAL_AMOUNTS = [10, 20, 40, 80];

/** SUBTOTAL and AGGREGATE of a LAMBDA's range parameter skip hidden rows, as they do for the range. */
function lambda_subtotal_check(): BuiltCheck {
  const sheet = new CheckSheet("c-lambda-subtotal", "lambda-subtotal");
  sheet.grid(INPUT_ROW, 0, [["Amount"], ...LAMBDA_SUBTOTAL_AMOUNTS.map((amount) => [amount])]);
  const first_row = INPUT_ROW + 1;
  const amounts = `A${first_row + 1}:A${first_row + LAMBDA_SUBTOTAL_AMOUNTS.length}`;
  // The second amount, 20, is hidden: every row should total 130.
  sheet.hidden_rows.push(first_row + 1);
  sheet.results(INPUT_ROW, 2, [
    { what: "SUBTOTAL of the range", excel: shown(`SUBTOTAL(109,${amounts})`) },
    {
      what: "LAMBDA called in place",
      excel: shown(`LAMBDA(r,SUBTOTAL(109,r))(${amounts})`),
    },
    {
      what: `Defined name ${LAMBDA_SUBTOTAL_NAME.name}`,
      excel: shown(`${LAMBDA_SUBTOTAL_NAME.name}(${amounts})`),
    },
    {
      what: "AGGREGATE in a LAMBDA",
      excel: shown(`LAMBDA(r,AGGREGATE(9,5,r))(${amounts})`),
    },
  ]);
  sheet.intro(
    "SUBTOTAL and AGGREGATE of a LAMBDA's range parameter",
    `${amounts} holds ${LAMBDA_SUBTOTAL_AMOUNTS.join(", ")}; row ${first_row + 2} (20) is hidden, so each result should be 130.`,
    [],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "lambda-subtotal: SUBTOTAL over hidden rows",
      issues: "#625",
      seconds: 0,
    },
    sheet,
  };
}

// ---------------------------------------------------------------- Clipboard and AutoFill

/** Check paste-special: Paste Special's operations on formulas and text. */
function paste_special_check(): BuiltCheck {
  const sheet = new CheckSheet("c17", "paste-special");
  const source: Input[] = [10, formula("=A9*2"), "abc", null];
  const zero_source: Input[] = [0, formula("=I9*2"), "abc", null];
  const target: Input[] = [1, formula("=5"), 7, "xyz"];
  const blocks: [col: number, label: string, values: Input[]][] = [
    [0, "Copy", source],
    [2, "Values, Add", target],
    [4, "All, Add", target],
    [8, "Copy", zero_source],
    [10, "All, Divide", target],
  ];
  for (const [col, label, values] of blocks) {
    sheet.put(INPUT_ROW - 1, col, label, BOLD);
    sheet.grid(
      INPUT_ROW,
      col,
      values.map((value) => [value]),
      false,
    );
  }
  sheet.results(INPUT_ROW - 1, 12, [
    ...content_rows(cells_of(INPUT_ROW, INPUT_ROW + 3, 2, 2)),
    ...content_rows(cells_of(INPUT_ROW, INPUT_ROW + 3, 4, 4)),
    ...content_rows(cells_of(INPUT_ROW, INPUT_ROW + 3, 10, 10)),
  ]);
  sheet.intro(
    "paste-special (#821): Paste Special's operations on formulas and text",
    "Excel's Paste options page does not say what an operation does with formulas and text.",
    [
      "Select A9:A12, copy (Ctrl+C). Select C9, Home › Paste › Paste Special…, choose Values and Add, OK.",
      "Select E9, Paste Special…, choose All and Add, OK.",
      "Select I9:I12, copy. Select K9, Paste Special…, choose All and Divide, OK. Press Esc.",
    ],
  );
  const select = (grid: Grid, from_row: number, col: number, to_row = from_row) =>
    grid.setSelection({ kind: "range", range: range(sheet.id, from_row, col, to_row, col) });
  return {
    info: {
      sheet: sheet.name,
      check: "17. Paste Special's operations on formulas and text",
      issues: "#821",
      seconds: 75,
    },
    sheet,
    steps: async (grid) => {
      grid.setActiveSheet(sheet.id);
      select(grid, INPUT_ROW, 0, INPUT_ROW + 3);
      await grid.actions.copy();
      select(grid, INPUT_ROW, 2);
      await grid.actions.pasteSpecial({ paste: "values", operation: "add" });
      select(grid, INPUT_ROW, 0, INPUT_ROW + 3);
      await grid.actions.copy();
      select(grid, INPUT_ROW, 4);
      await grid.actions.pasteSpecial({ paste: "all", operation: "add" });
      select(grid, INPUT_ROW, 8, INPUT_ROW + 3);
      await grid.actions.copy();
      select(grid, INPUT_ROW, 10);
      await grid.actions.pasteSpecial({ paste: "all", operation: "divide" });
    },
  };
}

/** 2026-01-03, a Saturday, as an Excel date serial. */
const SATURDAY_SERIAL = 46025;

interface FillCase {
  readonly col: number;
  readonly source: readonly (string | number)[];
  readonly length: number;
  readonly options?: FillOptions;
}

/** Check autofill-series: AutoFill series that Excel's AutoFill table does not list. */
function auto_fill_check(): BuiltCheck {
  const sheet = new CheckSheet("c18", "autofill-series");
  const cases: FillCase[] = [
    { col: 0, source: ["A1", "B1"], length: 6 },
    { col: 2, source: ["Quarter 4"], length: 5 },
    { col: 3, source: ["1 Apple"], length: 5 },
    { col: 4, source: ["Q4 2024"], length: 5 },
    { col: 6, source: [SATURDAY_SERIAL], length: 6, options: { unit: "weekday" } },
  ];
  const filled: { row: number; col: number; value: string | number }[] = [];
  const rows: ResultRow[] = [];
  for (const fill of cases) {
    const is_date = fill.options?.unit === "weekday";
    fill.source.forEach((value, index) =>
      sheet.put(
        INPUT_ROW + index,
        fill.col,
        value,
        is_date ? { numberFormat: { code: DATE_FORMAT } } : undefined,
      ),
    );
    const plan = detectFillSeries(
      fill.source.map((value) => ({
        value,
        isFormula: false,
        ...(is_date ? { isDate: is_date } : {}),
      })),
      fill.options,
    );
    for (let place = fill.source.length; place < fill.length; place++) {
      const ref = a1(INPUT_ROW + place, fill.col);
      rows.push({ what: ref, excel: is_date ? date_content(ref) : content(ref) });
      const step = plan.stepAt(place);
      const value = step.kind === "value" ? step.value : fill.source[step.sourceIndex];
      if (typeof value !== "string" && typeof value !== "number") {
        throw new Error(`AutoFill of ${ref} planned a ${typeof value}`);
      }
      filled.push({ row: INPUT_ROW + place, col: fill.col, value });
    }
  }
  sheet.results(INPUT_ROW, 8, rows);
  sheet.intro(
    "autofill-series (#827, #824): AutoFill series that Excel's table does not list",
    "Drag each fill handle down with the mouse; Sheetwrite generalises Qtr3, 1st Period and text1, textA.",
    [
      "Select A9:A10 and drag the fill handle down to A14.",
      "Drag the fill handle of C9 down to C13.",
      "Drag the fill handle of D9 down to D13, then of E9 down to E13.",
      "Drag the fill handle of G9 down to G14. Select Auto Fill Options › Fill Weekdays.",
    ],
  );
  return {
    info: {
      sheet: sheet.name,
      check: "18. AutoFill series beyond Excel's table",
      issues: "#827, #824",
      seconds: 60,
    },
    sheet,
    // The fill handle has no API; its series planner gives the values a drag writes.
    steps: (grid) => {
      grid.applyTransaction({
        patches: filled.map(({ row, col, value }) => ({
          op: "set" as const,
          addr: { sheet: sheet.id, row, col },
          value: { kind: "literal" as const, value },
        })),
      });
    },
  };
}

// ---------------------------------------------------------------- The workbook

const start_sheet_id = "start";
/** Row of the Start sheet's repair question; the answer goes in column B. */
export const REPAIR_ROW = 3;
const START_TABLE_ROW = 6;
const START_COLUMNS = ["Sheet", "Check", "Issues", "Your time (s)", "Differences"] as const;

function start_sheet(checks: readonly BuiltCheck[]): CheckSheet {
  const sheet = new CheckSheet(start_sheet_id, "Start");
  sheet.put(0, 0, `Sheetwrite ${RELEASE}: the open Excel checks in one file`, BOLD);
  sheet.put(
    1,
    0,
    "Use Microsoft 365 Excel, en-US. Open this file, do the steps at the top of each sheet that has steps, in order.",
  );
  sheet.put(
    2,
    0,
    `Then save it as ${SAVED_NAME} and attach it to the ${RELEASE} release tracker. Differences counts FALSE in each sheet's Same? column; a check done by hand shows its answer.`,
  );
  sheet.put(
    REPAIR_ROW,
    0,
    "Did Excel show a repair message when the file opened? Type yes or no in B4:",
    BOLD,
  );
  sheet.put(REPAIR_ROW + 1, 0, "If yes, paste the repair log's text in B5.");
  START_COLUMNS.forEach((header, col) => sheet.put(START_TABLE_ROW - 1, col, header, BOLD));
  checks.forEach((check, index) => {
    const row = START_TABLE_ROW + index;
    sheet.put(row, 0, check.info.sheet);
    sheet.put(row, 1, check.info.check);
    sheet.put(row, 2, check.info.issues);
    sheet.put(row, 3, check.info.seconds);
    const block = check.sheet?.result;
    if (block) {
      const same = columnName(block.col + SAME_OFFSET);
      sheet.formula(
        row,
        4,
        `=COUNTIF('${check.info.sheet}'!${same}${block.row + 2}:${same}${block.row + 1 + block.count},FALSE)`,
      );
    } else if (check.manual) {
      sheet.formula(row, 4, `='${check.info.sheet}'!B${MANUAL_ANSWER_ROW + 1}&""`);
    } else {
      sheet.put(row, 4, "read by the script");
    }
  });
  const total_row = START_TABLE_ROW + checks.length;
  sheet.put(total_row, 1, "Total", BOLD);
  sheet.formula(total_row, 3, `=SUM(D${START_TABLE_ROW + 1}:D${total_row})`, BOLD);
  sheet.widths.set(0, WIDE);
  sheet.widths.set(1, WIDE);
  return sheet;
}

/** What the check sheets are, in order, with the query they share. */
interface Layout {
  readonly checks: BuiltCheck[];
  readonly query: SavedQuery;
}

async function layout(sheetwrite: Sheetwrite, after_steps: boolean): Promise<Layout> {
  const query = query_check();
  const built = [
    await sort_order_check(sheetwrite),
    sort_formulas_check(),
    quick_sort_check(),
    sorted_table_check(),
    sort_range_check(),
    excel_relationship_check(),
    model_pivot_check(),
    query.check,
    text_overflow_check(),
    ...link_checks(),
    measures_pivot_check(),
    measures_model_check(),
    dax_measures_check(),
    dax_userelationship_check(),
    dax_time_intelligence_check(),
    dax_model_axis_check(),
    dax_calculated_columns_check(),
    dax_hierarchies_check(),
    dashboard_check(),
    chart_levels_check(after_steps),
    chart_split_check(after_steps),
    number_format_check(),
    paste_special_check(),
    auto_fill_check(),
    coercion_check(),
    group_by_blank_key_check(),
    spill_export_check(),
    empty_reference_check(),
    lambda_subtotal_check(),
  ];
  // Every check in docs/contributing/excel-checks gets a sheet: one this file can set up and
  // compare, or its steps and a place for the answer.
  const { checks: catalog, issues } = await readExcelChecks(ROOT);
  if (issues.length > 0) throw new Error(`Excel checks catalog: ${issues.join("; ")}`);
  const covered = new Set(built.map((check) => check.info.sheet));
  const manual = catalog.filter((check) => !covered.has(check.id)).map(manual_check);
  return { checks: [...built, ...manual], query: query.query };
}

/** Row of a check done by hand where the answer goes, in column B. */
export const MANUAL_ANSWER_ROW = 4;
/** Row of a check done by hand where notes go, in column B. */
export const MANUAL_NOTES_ROW = 5;
const MANUAL_STEPS_ROW = 7;
const FRONT_MATTER = /^---\n[\s\S]*?\n---\n/u;

const MAX_SHEET_NAME = 31;
/** The data sheet of check `slug`: right after the check's own sheet in the tab order, within Excel's 31 characters. */
const data_sheet_name = (slug: string) => `${slug.slice(0, MAX_SHEET_NAME - 1)}~`;

/** Zero-based row and column of an A1 cell reference. */
function cell_at(reference: string): { row: number; col: number } {
  const match = /^([A-Z]+)(\d+)$/u.exec(reference);
  if (!match?.[1] || !match[2]) throw new Error(`not a cell reference: ${reference}`);
  let col = 0;
  for (const letter of match[1]) col = col * 26 + letter.charCodeAt(0) - 64;
  return { row: Number(match[2]) - 1, col: col - 1 };
}

/** The sheet holding `data` at the cells the check's steps name. */
function data_sheet(check: ExcelCheck, data: CheckData): CheckSheet {
  const sheet = new CheckSheet(`d-${check.id}`, data_sheet_name(check.id));
  for (const block of data.blocks) {
    const { row, col } = cell_at(block.at);
    block.rows.forEach((values, row_index) =>
      values.forEach((value, col_index) => {
        if (typeof value === "object") {
          sheet.formula(row + row_index, col + col_index, value.formula, block.style);
        } else {
          sheet.put(row + row_index, col + col_index, value, block.style);
        }
      }),
    );
  }
  data.validation?.forEach(({ range: reference, condition }, index) => {
    const [first = "", last = first] = reference.split(":");
    const start = cell_at(first);
    const end = cell_at(last);
    sheet.validation.push({
      id: `rule-${index + 1}`,
      range: range(sheet.id, start.row, start.col, end.row, end.col),
      condition,
      policy: "reject",
    });
  });
  for (const [col, width] of data.widths ?? []) sheet.widths.set(col, width);
  for (const [row, height] of data.heights ?? []) sheet.heights.set(row, height);
  return sheet;
}

/** How to start from the data sheet, which replaces the check's "type the values" start. */
function data_start(data: CheckData, name: string): string {
  const start = data.newBook
    ? `Start from sheet ${name}: right-click its tab › Move or Copy… › To book: (new book), check Create a copy, and do the steps in the new workbook. ${data.newBook}`
    : `Start from sheet ${name} (click here), and do the steps on it.`;
  const typed = "It already holds what the steps type at the start, at the cells they name.";
  return [start, typed, data.note].filter(Boolean).join(" ");
}

/**
 * A check the workbook cannot set up or compare: its issue, input and result from the check's
 * front matter, its text, and cells for what Excel did. A check that starts by typing values
 * gets a data sheet with them instead; one that starts from a Sheetwrite export names the file
 * this script wrote under `inputs/`.
 */
function manual_check(check: ExcelCheck): BuiltCheck {
  const sheet = new CheckSheet(`m-${check.id}`, check.id);
  const text = readFileSync(resolve(ROOT, EXCEL_CHECKS_DIRECTORY, `${check.id}.md`), "utf8");
  const lines = text
    .replace(FRONT_MATTER, "")
    .split("\n")
    .filter((line) => line.trim() !== "" && !line.startsWith("# "));
  const data = CHECK_DATA[check.id];
  const data_sheet_of_check = data && data_sheet(check, data);
  const exported = EXPORTED_INPUTS[check.id];

  sheet.put(0, 0, check.title, BOLD);
  sheet.put(1, 0, `Issue: ${check.issue}`);
  if (data && data_sheet_of_check) {
    sheet.put(2, 0, data_start(data, data_sheet_of_check.name));
    sheet.hyperlinks.push({
      id: "data-sheet",
      ranges: [range(sheet.id, 2, 0, 2, 0)],
      target: { kind: "internal", range: range(data_sheet_of_check.id, 0, 0, 0, 0) },
    });
  } else if (exported) {
    sheet.put(2, 0, `Open ${INPUTS_DIRECTORY}/${exported.file}: ${exported.start}`);
  } else {
    sheet.put(2, 0, `Open or start with: ${check.input}`);
  }
  sheet.put(3, 0, `Attach or record: ${check.result}`);
  sheet.put(MANUAL_ANSWER_ROW, 0, "Same as the check expects? Type yes, no or skipped:", BOLD);
  sheet.put(MANUAL_NOTES_ROW, 0, "Notes (what differed):", BOLD);
  sheet.put(MANUAL_STEPS_ROW, 0, `The check, from ${EXCEL_CHECKS_DIRECTORY}/${check.id}.md:`, BOLD);
  lines.forEach((line, index) => sheet.put(MANUAL_STEPS_ROW + 1 + index, 0, line));
  sheet.widths.set(0, WIDE);
  sheet.widths.set(1, WIDE);
  return {
    info: { sheet: check.id, check: check.title, issues: check.issue, seconds: MANUAL_SECONDS },
    sheet,
    manual: true,
    ...(data_sheet_of_check ? { data: data_sheet_of_check } : {}),
  };
}

function sheet_order({ checks }: Layout, start: CheckSheet): SheetSnapshot[] {
  const sheets: SheetSnapshot[] = [start.snapshot(0)];
  for (const check of checks) {
    if (check.sheet) sheets.push(check.sheet.snapshot(0));
    if (check.data) sheets.push(check.data.snapshot(0));
    sheets.push(...(check.dashboards ?? []));
  }
  return sheets.map((sheet, order) => ({ ...sheet, order }));
}

function workbook_snapshot(built: Layout, start: CheckSheet): WorkbookSnapshot {
  return {
    schemaVersion: 2,
    workbook: {
      activeSheet: start_sheet_id,
      dataModel: {
        relationships: [
          {
            id: "orders7-customers7",
            from: { table: "orders7", column: "customer" },
            to: { table: "customers7", column: "id" },
          },
          {
            id: "orders1446-customers1446",
            from: { table: "orders1446", column: "customer" },
            to: { table: "customers1446", column: "id" },
          },
          ...SHIP_RELATIONSHIPS,
          ...TIME_RELATIONSHIPS,
          ...AXIS_RELATIONSHIPS,
        ],
        measures: [
          ...MEASURES,
          ...DAX_MEASURES,
          ...SHIP_MEASURES,
          ...TIME_MEASURES,
          ...AXIS_MEASURES,
          ...CALC_MEASURES,
          ...HIERARCHY_MEASURES,
        ],
        calculatedColumns: CALC_COLUMNS,
        hierarchies: HIERARCHIES,
      },
      queries: [built.query],
      namedRanges: [LAMBDA_SUBTOTAL_NAME],
      externalLinks: [
        {
          book: "Budget.xlsx",
          target: "Budget.xlsx",
          sheets: [
            {
              name: "Annual",
              cells: [
                { row: 9, col: 2, value: 1200 },
                { row: 10, col: 2, value: 300 },
              ],
            },
          ],
        },
      ],
    },
    sheets: sheet_order(built, start),
  };
}

/** A grid over `snapshot` in the DOM, as a user's page has one; `dispose` removes it. */
export async function createCheckGrid(
  sheetwrite: Sheetwrite,
  snapshot: WorkbookSnapshot,
): Promise<{ grid: Grid; dispose(): void }> {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = await sheetwrite.core.createGrid(host, { snapshot });
  return {
    grid,
    dispose() {
      grid.destroy();
      host.remove();
    },
  };
}

/**
 * Read each "Excel shows" cell in Sheetwrite: that text is Sheetwrite's
 * answer. Checks without steps are read first, so another check's steps (13
 * edits the orders that 12's pivot reads) do not change them; Excel keeps
 * those pivots as plain values.
 */
async function sheetwrite_answers(
  sheetwrite: Sheetwrite,
  built: Layout,
  start: CheckSheet,
): Promise<void> {
  const scratch = await createCheckGrid(sheetwrite, workbook_snapshot(built, start));
  const read_answers = (checks: readonly BuiltCheck[]) => {
    for (const { sheet } of checks) {
      const block = sheet?.result;
      if (!sheet || !block) continue;
      for (let index = 0; index < block.count; index++) {
        const row = block.row + 1 + index;
        const answer = scratch.grid.getCellText({
          sheet: sheet.id,
          row,
          col: block.col + EXCEL_OFFSET,
        });
        sheet.put(row, block.col + SHEETWRITE_OFFSET, answer);
      }
    }
  };
  try {
    read_answers(built.checks.filter((check) => !check.steps));
    for (const check of built.checks) await check.steps?.(scratch.grid);
    read_answers(built.checks.filter((check) => check.steps));
  } finally {
    scratch.dispose();
  }
}

/** The export's warnings, and the bytes of the workbook. */
export interface ExcelChecksWorkbook {
  readonly bytes: Uint8Array;
  readonly warnings: readonly string[];
  readonly checks: readonly CheckInfo[];
  /** Results blocks by sheet name. */
  readonly results: ReadonlyMap<string, ResultBlock>;
}

/**
 * Build the workbook. With `afterSteps`, chart-levels' rename is already made
 * and chart-from-range holds the charts Sheetwrite inserts, so the script can compare
 * the charts Excel saves with the charts Sheetwrite writes for the same cells.
 * measures-model's edit stays out: the pivots of measures-pivot and dashboard are plain values
 * in Excel and do not follow it.
 */
export async function excelChecksWorkbook(
  sheetwrite: Sheetwrite,
  options: { afterSteps?: boolean } = {},
): Promise<ExcelChecksWorkbook> {
  const built = await layout(sheetwrite, options.afterSteps === true);
  const start = start_sheet(built.checks);
  await sheetwrite_answers(sheetwrite, built, start);
  const final = await createCheckGrid(sheetwrite, workbook_snapshot(built, start));
  try {
    const warnings: string[] = [];
    const bytes = await sheetwrite.core.toXlsxWorkbook(final.grid, {
      powerQuery: sheetwrite.powerQuery,
      onWarning: (warning) => warnings.push(warning.message),
    });
    const results = new Map<string, ResultBlock>();
    for (const { sheet } of built.checks) if (sheet?.result) results.set(sheet.name, sheet.result);
    return { bytes, warnings, checks: built.checks.map((check) => check.info), results };
  } finally {
    final.dispose();
  }
}
