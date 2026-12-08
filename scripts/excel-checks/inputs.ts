/**
 * The input files of the checks done by hand that start from a workbook Sheetwrite exports.
 * Each is built here as the check's Sheetwrite steps describe and written through the XLSX
 * export a user runs, so the person doing the checks opens it in Excel instead of making it.
 */
import type {
  CellStyle,
  SheetSlicer,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
} from "../../packages/core/dist/index.js";
import { createCheckGrid, type Sheetwrite } from "./workbook.js";

/** Where the input files go, beside the checks workbook. */
export const INPUTS_DIRECTORY = "inputs";

export interface ExportedInput {
  /** The file name under {@link INPUTS_DIRECTORY}. */
  readonly file: string;
  /** What the file holds and where the check's steps go on from. */
  readonly start: string;
  readonly snapshot: () => WorkbookSnapshot;
}

/** A cell's value; null leaves the cell empty, with only its style. */
type Value = string | number | null | { readonly formula: string };
type Cell = readonly [row: number, col: number, value: Value, style?: CellStyle];

const DEFAULT_COLUMNS = 12;
const DEFAULT_WIDTH = 64;
const MIN_ROWS = 40;

/** A sheet with `cells`, each at its zero-based row and column. */
function sheet(
  id: string,
  name: string,
  cells: readonly Cell[],
  extra: Partial<SheetSnapshot> = {},
): SheetSnapshot {
  const snapshot_cells: SnapshotCell[] = cells.map(([row, col, value, style]) => ({
    rowOffset: row,
    colOffset: col,
    value:
      typeof value === "object" && value !== null
        ? { kind: "formula", src: value.formula }
        : { kind: "literal", value },
    ...(style ? { style } : {}),
  }));
  const rows = Math.max(0, ...cells.map(([row]) => row + 1));
  const cols = Math.max(0, ...cells.map(([, col]) => col + 1));
  return {
    id,
    name,
    order: 0,
    rowCount: Math.max(rows, MIN_ROWS),
    columns: Array.from({ length: Math.max(cols, DEFAULT_COLUMNS) }, (_, col) => ({
      key: `c${col}`,
      header: String.fromCharCode(65 + col),
      width: DEFAULT_WIDTH,
      type: "text" as const,
    })),
    cells:
      snapshot_cells.length > 0
        ? [{ startRow: 0, startCol: 0, rowCount: rows, colCount: cols, cells: snapshot_cells }]
        : [],
    ...extra,
  };
}

function book(
  sheets: readonly SheetSnapshot[],
  workbook: Partial<WorkbookSnapshot["workbook"]> = {},
): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: sheets[0]?.id ?? "", ...workbook },
    sheets: sheets.map((entry, order) => ({ ...entry, order })),
  };
}

const range = (sheet_id: string, row0: number, col0: number, row1: number, col1: number) => ({
  sheet: sheet_id,
  start: { row: row0, col: col0 },
  end: { row: row1, col: col1 },
});

/** implicit-intersection's steps 1 and 2: 1 to 5 named Prices, and the formulas of column B. */
function implicit_intersection(): WorkbookSnapshot {
  const values = [1, 2, 3, 4, 5].map((value, row): Cell => [row, 0, value]);
  const formulas = ["=@A1:A5", "=@Prices", "=@{10,20,30}", "=@ROW(C1:C3)", "=SUM(A1:A3*A3:A5)"].map(
    (formula, index): Cell => [index + 1, 1, { formula }],
  );
  return book([sheet("s1", "Sheet1", [...values, ...formulas])], {
    namedRanges: [{ name: "Prices", formula: "=Sheet1!$A$1:$A$5" }],
  });
}

const ALIGNMENT_COLUMN_PX = 100;
/** Row 5, three times the default 20 px. */
const ALIGNMENT_TALL_ROW_PX = 60;
const QUICK_FOX = "The quick brown fox";

/** alignment-options' step 1: column A 100 px wide and each cell's value and alignment. */
function alignment_options(): WorkbookSnapshot {
  const across: CellStyle = { align: "centerAcrossSelection" };
  const rows: [string, CellStyle][] = [
    ["ab", { align: "fill" }],
    [`${QUICK_FOX} jumps over the lazy dog`, { align: "justify" }],
    ["Quarterly report", across],
    [`${QUICK_FOX} jumps`, { align: "distributed", indent: 1 }],
    [QUICK_FOX, { verticalAlign: "justify" }],
    ["A long label in a narrow cell", { shrinkToFit: true }],
    ["Turned", { textRotation: 45 }],
    ["Turned", { textRotation: -45 }],
    ["Stack", { textRotation: "vertical" }],
    ["Indented", { align: "right", indent: 2 }],
  ];
  const cells = rows.map(([value, style], row): Cell => [row, 0, value, style]);
  // Center Across Selection on A3:C3 sets B3 and C3 too, and they stay empty.
  const across_blanks: Cell[] = [
    [2, 1, null, across],
    [2, 2, null, across],
  ];
  const data = sheet("s1", "Sheet1", [...cells, ...across_blanks], {
    rowMeta: [[4, { height: ALIGNMENT_TALL_ROW_PX }]],
  });
  const [first, ...rest] = data.columns;
  return book([
    { ...data, columns: first ? [{ ...first, width: ALIGNMENT_COLUMN_PX }, ...rest] : rest },
  ]);
}

const ORDER_COLUMNS = ["Region", "Segment", "Order Date", "Amount"] as const;
const REGIONS = ["East", "West", "North", "South"] as const;
const SEGMENTS = ["Retail", "Online", "Wholesale"] as const;
/** 2024-01-15, the first order date. */
const FIRST_ORDER = 45_306;
const ORDER_COUNT = 24;
/** Days between orders, so 24 orders span two years. */
const ORDER_SPACING = 31;
const AMOUNT_BASE = 100;
const AMOUNT_STEP = 35;
const AMOUNT_CYCLE = 9;
const AMOUNT_FIELD = 3;
const SLICER_COL = 8;
const TIMELINE_ROW = 11;

/**
 * worksheet-slicers' steps 1 and 2: a table of orders over two years, two PivotTables of it,
 * Amount by Region and Amount by Segment, a Segment slicer connected to both and an Order Date
 * timeline on the first.
 */
function worksheet_slicers(): WorkbookSnapshot {
  const header = ORDER_COLUMNS.map((title, col): Cell => [0, col, title]);
  const orders = Array.from({ length: ORDER_COUNT }, (_, index): Cell[] => {
    const row = index + 1;
    return [
      [row, 0, REGIONS[index % REGIONS.length] ?? ""],
      [row, 1, SEGMENTS[index % SEGMENTS.length] ?? ""],
      [row, 2, FIRST_ORDER + index * ORDER_SPACING, { numberFormat: "yyyy-mm-dd" }],
      [row, AMOUNT_FIELD, AMOUNT_BASE + (index % AMOUNT_CYCLE) * AMOUNT_STEP],
    ];
  }).flat();
  const data = sheet("orders", "Orders", [...header, ...orders], {
    tables: [
      {
        id: "orders",
        name: "Orders",
        range: range("orders", 0, 0, ORDER_COUNT, ORDER_COLUMNS.length - 1),
        columns: ORDER_COLUMNS.map((name, index) => ({ id: `c${index}`, name })),
        headerRow: true,
        totalsRow: false,
      },
    ],
  });
  const pivot = (id: string, name: string, row_field: number, col: number) => ({
    id,
    name,
    source: { table: "orders" },
    anchor: { row: 0, col },
    rows: [row_field],
    columns: [],
    values: [{ field: AMOUNT_FIELD, aggregation: "SUM" as const }],
  });
  const slicers: SheetSlicer[] = [
    {
      kind: "slicer",
      id: "segment",
      name: "Segment",
      anchor: { row: 0, col: SLICER_COL, offsetX: 0, offsetY: 0, width: 144, height: 192 },
      pivots: ["by-region", "by-segment"],
      field: 1,
    },
    {
      kind: "timeline",
      id: "order-date",
      name: "Order Date",
      anchor: {
        row: TIMELINE_ROW,
        col: SLICER_COL,
        offsetX: 0,
        offsetY: 0,
        width: 336,
        height: 144,
      },
      pivots: ["by-region"],
      field: 2,
    },
  ];
  const report = sheet("report", "Report", [], {
    pivots: [
      pivot("by-region", "Amount by Region", 0, 0),
      pivot("by-segment", "Amount by Segment", 1, 4),
    ],
    slicers,
  });
  return book([report, data]);
}

/** The exported inputs, by the slug of the check that opens them. */
export const EXPORTED_INPUTS: Readonly<Record<string, ExportedInput>> = {
  "implicit-intersection": {
    file: "implicit-intersection-sheetwrite.xlsx",
    start: "Sheetwrite's export of steps 1 and 2. Open it in Excel and go on from step 3.",
    snapshot: implicit_intersection,
  },
  "alignment-options": {
    file: "alignment-options-sheetwrite.xlsx",
    start: "Sheetwrite's export of step 1. Open it in Excel and go on from step 2.",
    snapshot: alignment_options,
  },
  "worksheet-slicers": {
    file: "worksheet-slicers-sheetwrite.xlsx",
    start:
      "Sheetwrite's export of steps 1 and 2: the orders, the two PivotTables on sheet Report, the Segment slicer on both and the Order Date timeline on the first. Open it in Excel and go on from step 3.",
    snapshot: worksheet_slicers,
  },
};

/** One input file: its name, its bytes and the export's warnings. */
export interface InputFile {
  readonly file: string;
  readonly bytes: Uint8Array;
  readonly warnings: readonly string[];
}

/** Each input file, written through the XLSX export of a grid. */
export async function exportedInputs(sheetwrite: Sheetwrite): Promise<InputFile[]> {
  const files: InputFile[] = [];
  for (const input of Object.values(EXPORTED_INPUTS)) {
    const created = createCheckGrid(sheetwrite, input.snapshot());
    try {
      const warnings: string[] = [];
      const bytes = await sheetwrite.core.toXlsxWorkbook(created.grid, {
        onWarning: (warning) => warnings.push(warning.message),
      });
      files.push({ file: input.file, bytes, warnings });
    } finally {
      created.dispose();
    }
  }
  return files;
}
