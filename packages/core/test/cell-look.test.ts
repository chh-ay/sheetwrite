import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { filterColumnKind } from "../src/autofilter-actions.js";
import type { FillController } from "../src/fill-controller.js";
import { createGridFromSnapshot, exportCsv, type Grid, initSheetwrite } from "../src/index.js";
import { formatNumber } from "../src/number-texts.js";
import { chartSourceReader } from "../src/panels/chart-model.js";
import { openRecommendedPivots } from "../src/panels/pivot-dialogs.js";
import type { CellWrite } from "../src/pasted-cells.js";
import { pivotFieldIsDate } from "../src/pivot-labels.js";
import { scanCells } from "../src/scan-cells.js";
import { SheetwriteStore } from "../src/store.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, SheetSnapshot, WorkbookSnapshot } from "../src/types/document.js";
import type { PivotDefinition } from "../src/types/pivot.js";
import type { Style } from "../src/types/style.js";
import { withNumberTexts } from "../src/window-numbers.js";
import { elementAdded, mountHost } from "./fixtures.js";

const SHEET = "s";
const VALUE = 45_351.5;
const HEADER_ROWS = 1;
const pivot: PivotDefinition = {
  id: "p",
  name: "Pivot",
  source: { range: { sheet: SHEET, start: { row: 0, col: 0 }, end: { row: 1, col: 1 } } },
  anchor: { row: 0, col: 4 },
  rows: [0],
  columns: [],
  values: [{ field: 0, aggregation: "SUM" }],
};

let restore: () => void;
let grid: Grid | undefined;

beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  grid?.destroy();
  document.body.replaceChildren();
  restore();
});

/** What a column of a saved document says about its number format. */
interface SavedFormats {
  readonly numberFormat?: string;
  /** Up to 0.8 a number format could be here too. */
  readonly cellStyle?: Style;
}

/** A grid with a header and one number below it. */
function open(column: SavedFormats, style?: Style, row_count = 2): Grid {
  const cells = [
    { rowOffset: 0, colOffset: 0, value: { kind: "literal", value: "Header" } },
    { rowOffset: 1, colOffset: 0, value: { kind: "literal", value: VALUE }, style },
  ].map(({ style: own, ...cell }) => (own ? { ...cell, style: own } : cell));
  const sheet = {
    id: SHEET,
    name: "Sheet",
    order: 0,
    rowCount: row_count,
    columns: ["a", "b"].map((key) => ({
      key,
      header: key,
      width: 200,
      ...(key === "a" ? column : {}),
    })),
    cells: [{ startRow: 0, startCol: 0, rowCount: 2, colCount: 1, cells }],
  } as unknown as SheetSnapshot;
  const saved: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: SHEET },
    sheets: [sheet],
  };

  grid = createGridFromSnapshot(mountHost(), saved);
  return grid;
}

it.each([
  ["the column", { numberFormat: "yyyy-mm-dd" }, undefined],
  ["the cell", {}, { numberFormat: "yyyy-mm-dd" }],
])("dragging a date down counts the days when %s has the date format", (_what, column, style) => {
  const { interactions, store } = open(column, style, 4) as unknown as {
    interactions: { fills: FillController };
    store: Grid["store"];
  };

  interactions.fills.fill({ r0: 1, c0: 0, r1: 1, c1: 0 }, { r0: 1, c0: 0, r1: 3, c1: 0 });

  const dates = [1, 2, 3].map((row) => store.getCell({ sheet: SHEET, row, col: 0 }).resolved);
  expect(dates).toEqual([VALUE, VALUE + 1, VALUE + 2]);
});

const sheet_of = ({ store }: Grid) => store.getWorkbook().sheets[0]!;

function painted(from: Grid): string | undefined {
  const view = from.store.getVisibleWindow(SHEET, { start: 0, end: 2 }, [0]);
  return withNumberTexts(view, sheet_of(from).columns, 1, 12).numbers.texts[HEADER_ROWS];
}

/** Everything that shows the number, or looks for the text it shows. */
const READERS: readonly [name: string, read: (from: Grid, shown: string) => unknown][] = [
  ["getCellText", (from) => from.getCellText({ sheet: SHEET, row: 1, col: 0 })],
  [
    "the CSV export",
    async ({ store }) =>
      (await exportCsv(store, { content: "displayText" }).readAllText())
        .split("\r\n")
        [HEADER_ROWS]?.split(",")[0],
  ],
  [
    "Find in the engine",
    ({ store }, shown) => {
      const engine = storeEngine(store)!;
      engine.findTextsFormats(SHEET, "values");
      const found = engine.searchCellsFlat(SHEET, shown, { lookIn: "values", wholeCell: true });
      return found.length > 0 ? shown : "nothing";
    },
  ],
  [
    "Find in JavaScript",
    (from, shown) => {
      const options = { lookIn: "values", wholeCell: true } as const;
      const found = scanCells(from.store, sheet_of(from), shown, options, true);
      return found.length > 0 ? shown : "nothing";
    },
  ],
  [
    "a filter list",
    ({ store }) => {
      const { formats } = storeEngine(store)!.distinctEntries(SHEET, 0, 10, { start: 1, end: 2 });
      return formatNumber(VALUE, formats[0], undefined);
    },
  ],
  [
    "a pivot label",
    ({ store }) =>
      formatNumber(VALUE, storeEngine(store)!.pivotAxisFormats(pivot)?.rows[0], undefined),
  ],
  [
    "the look of the active cell",
    (from) => {
      from.setSelection({ kind: "cell", addr: { sheet: SHEET, row: 1, col: 0 } });
      return formatNumber(VALUE, from.getFocusCellStyle().numberFormat, undefined);
    },
  ],
];

describe("a number shows the same everywhere", () => {
  const COLUMNS: readonly [name: string, column: SavedFormats, text: string][] = [
    ["the column's format", { numberFormat: "0.0%" }, "4535150.0%"],
    ["a format saved in cellStyle", { cellStyle: { numberFormat: { code: "0.0%" } } }, "4535150.0%"],
    [
      "both, where cellStyle won",
      { numberFormat: "0.000", cellStyle: { numberFormat: { code: "0.0%" }, font: { bold: true } } },
      "4535150.0%",
    ],
  ];
  const STYLES: readonly [name: string, style: Style | undefined, own_text?: string][] = [
    ["no style", undefined],
    ["its own format", { numberFormat: { code: "0.00" } }, "45351.50"],
    ["a format of its own without a number format", { font: { bold: true } }, "45351.5"],
  ];
  const cases = COLUMNS.flatMap(([column_name, column, text]) =>
    STYLES.map(
      ([style_name, style, own_text = text]) =>
        [`${column_name}, a cell with ${style_name}`, column, style, own_text] as const,
    ),
  );

  it.each(cases)("%s", async (_name, column, style, text) => {
    const opened = open(column, style);
    const shown = await Promise.all(
      READERS.map(async ([name, read]) => [name, await read(opened, text)]),
    );

    expect(painted(opened)).toBe(text);
    expect(Object.fromEntries(shown)).toEqual(
      Object.fromEntries(READERS.map(([name]) => [name, text])),
    );
  });
});

it.each([
  ["the column's format", { numberFormat: "yyyy-mm-dd" }],
  ["a format saved in cellStyle", { cellStyle: { numberFormat: "yyyy-mm-dd" } }],
])("a number that shows as a date by %s is a date everywhere", (_name, column) => {
  const { store } = open(column);
  const engine = storeEngine(store)!;
  const sheet = store.getWorkbook().sheets[0]!;
  const { values, formats } = engine.distinctEntries(SHEET, 0, 10, { start: 1, end: 2 });
  const chart = chartSourceReader(store, sheet, [
    { sheet: SHEET, start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
  ]);
  const axis_format = engine.pivotAxisFormats(pivot)?.rows[0];

  expect(filterColumnKind(values, formats)).toBe("date");
  expect(chart(1, 0)).toBe("label");
  expect(pivotFieldIsDate(pivot, 0, [sheet], () => axis_format)).toBe(true);
});

const CELL_OF_KIND: Record<string, (row: number) => CellWrite> = {
  n: (row) => ({ value: { kind: "literal", value: row } }),
  7: () => ({ value: { kind: "literal", value: 7 } }),
  t: (row) => ({ value: { kind: "literal", value: `text ${row}` } }),
  b: (row) => ({ value: { kind: "literal", value: row % 2 === 0 } }),
  e: () => ({ value: { kind: "error", error: "#N/A" } }),
  d: (row) => ({
    value: { kind: "literal", value: 46_000 + row },
    style: { numberFormat: { code: "m/d/yyyy" } },
  }),
};

// Recorded in Excel 16.0: n a number, d a date, t a text, b a truth value, e an error, and 7 the
// same number each time.
it.each([
  ["", "text"],
  ["eeee", "text"],
  ["bbbb", "number"],
  ["nnnttt", "text"],
  ["nnnddd", "number"],
  ["dddttt", "text"],
  ["dddnntt", "date"],
  ["ddnnttt", "text"],
  ["bbbbtt", "number"],
  ["bbtttt", "text"],
  ["bbnddd", "number"],
  ["bbdddd", "date"],
  ["eeeed", "date"],
  ["eeeetnn", "number"],
  ["7777ttt", "number"],
] as const)("a column of the cells %p gets Excel's filter menu for a %s", (cells, kind) => {
  using store = new SheetwriteStore({
    activeSheet: SHEET,
    sheets: [
      { id: SHEET, name: "S", rowCount: 9, columns: [{ key: "a", header: "A", width: 80 }] },
    ],
  });
  const patches = [...cells].map((cell, row): DocumentOp => ({
    op: "set",
    addr: { sheet: SHEET, row, col: 0 },
    ...CELL_OF_KIND[cell]!(row),
  }));
  if (patches.length > 0) store.applyTransaction({ patches });

  const { values, formats, counts } = storeEngine(store)!.distinctEntries(SHEET, 0, 100, {
    start: 0,
    end: 9,
  });

  expect(filterColumnKind(values, formats, counts)).toBe(kind);
});

it("recommends pivots by a column that shows dates only by its format", async () => {
  const numbers = [
    [45_351, 5],
    [45_351, 6],
    [45_352, 7],
  ];
  const rows = [["Day", "Amount"], ...numbers];
  grid = createGridFromSnapshot(mountHost(), {
    schemaVersion: 1,
    workbook: { activeSheet: SHEET },
    sheets: [
      {
        id: SHEET,
        name: "Sheet",
        order: 0,
        rowCount: rows.length,
        columns: [
          { key: "day", header: "Day", width: 80, numberFormat: "yyyy-mm-dd" },
          { key: "amount", header: "Amount", width: 80 },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: rows.length,
            colCount: 2,
            cells: rows.flatMap((row, row_offset) =>
              row.map((value, col_offset) => ({
                rowOffset: row_offset,
                colOffset: col_offset,
                value: { kind: "literal" as const, value },
              })),
            ),
          },
        ],
      },
    ],
  });
  const range = {
    sheet: SHEET,
    start: { row: 0, col: 0 },
    end: { row: rows.length - 1, col: 1 },
  };

  void openRecommendedPivots(grid, { range }, async () => null);
  const dialog = await elementAdded(document.body, "dialog", HTMLDialogElement);

  expect(dialog.textContent).toContain("Sum of Amount by Day");
});
