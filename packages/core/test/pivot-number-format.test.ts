import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import { cellDisplayText } from "../src/cell-input.js";
import {
  createGridFromSnapshot,
  type DashboardExport,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "../src/index.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { pivotsAddon } from "../src/pivots.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellStyle, Renderer } from "../src/types.js";
import { setXlsxWorkbookBackend } from "../src/xlsx-slots.js";
import { snapshotLiteral } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [pivotsAddon()] });
});

let restore: () => void;
const grids: Grid[] = [];
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

/** Region and Amount in A1:B4; the pivot sums and counts Amount by region at D1. */
const pivot: PivotDefinition = {
  id: "by-region",
  name: "By region",
  source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } } },
  anchor: { row: 0, col: 3 },
  rows: [0],
  columns: [],
  values: [
    { field: 1, aggregation: "SUM", numberFormat: "$#,##0" },
    { field: 1, aggregation: "COUNT" },
  ],
};

function snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "data" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 10,
        columns: ["a", "b", "c", "d", "e", "f"].map((key) => ({
          key,
          header: key,
          width: 80,
          type: "text" as const,
        })),
        pivots: [pivot],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 2,
            cells: [
              snapshotLiteral(0, 0, "Region"),
              snapshotLiteral(0, 1, "Amount"),
              snapshotLiteral(1, 0, "East"),
              snapshotLiteral(1, 1, 1200),
              snapshotLiteral(2, 0, "West"),
              snapshotLiteral(2, 1, 300),
              snapshotLiteral(3, 0, "East"),
              snapshotLiteral(3, 1, 50),
            ],
          },
        ],
      },
    ],
  };
}

function mount(): Grid {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot());
  grids.push(grid);
  return grid;
}

/** The number format the grid paints in each cell of D1:F4, row by row. */
function formats(grid: Grid): (string | undefined)[][] {
  const window = grid.store.getVisibleWindow("data", { start: 0, end: 4 }, [3, 4, 5]);
  return [0, 1, 2, 3].map((row) =>
    [0, 1, 2].map((col) => window.styles[window.styleIds[row * 3 + col] ?? 0]?.numberFormat),
  );
}

it("paints a value field's number format on its value cells only, as Excel does, and sets it through Value Field Settings › Number Format in one undo step with the widths it fits", async () => {
  const grid = mount();
  // Header row and labels keep General; the COUNT column has no format.
  expect(formats(grid)).toEqual([
    [undefined, undefined, undefined],
    [undefined, "$#,##0", undefined],
    [undefined, "$#,##0", undefined],
    [undefined, "$#,##0", undefined],
  ]);
  const widths = () => grid.store.getWorkbook().sheets[0]!.columns.map((column) => column.width);
  const widths_before = widths();

  const press = (target: Element | null | undefined) => {
    if (target == null) throw new Error("missing control");
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 0 }));
  };
  (await loadPanels(grid)).openPivotPanel(grid, "data", "by-region");
  const panel = () => document.querySelector(".sheetwrite-panel");
  // Excel heads a Count Numbers field "Count of Amount", as it does a Count.
  const actions = () => panel()?.querySelector('[aria-label="Count of Amount in Values actions"]');
  const open_settings = () => {
    press(actions());
    press(
      [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find(
        (item) => item.textContent === "Value Field Settings…",
      ),
    );
  };

  /** The open dialog titled `title`, once its chunk has loaded. */
  const dialog = async (title: string): Promise<HTMLElement> => {
    for (let attempt = 0; attempt < 200; attempt++) {
      const found = [...document.querySelectorAll<HTMLElement>("dialog")].find(
        (candidate) => candidate.querySelector("h2")?.textContent === title,
      );
      if (found !== undefined) return found;
      await Bun.sleep(5);
    }
    throw new Error(`no ${title} dialog`);
  };
  const button_in = (element: HTMLElement, label: string) =>
    [...element.querySelectorAll("button")].find((button) => button.textContent === label);

  // Cancel changes nothing.
  open_settings();
  press(button_in(await dialog("Value Field Settings"), "Cancel"));
  expect(grid.getPivots("data")[0]?.values[1]).toEqual({ field: 1, aggregation: "COUNT" });

  // Number Format opens Format Cells on its Number tab; OK there returns to
  // Value Field Settings, whose OK commits.
  open_settings();
  press(button_in(await dialog("Value Field Settings"), "Number Format"));
  const format_cells = await dialog("Format Cells");
  press(format_cells.querySelector('[role="option"][data-value="Percentage"]'));
  press(button_in(format_cells, "OK"));
  press(button_in(await dialog("Value Field Settings"), "OK"));
  // The dialog resolves its result before it commits.
  await Bun.sleep(0);

  expect(grid.getPivots("data")[0]?.values[1]).toEqual({
    field: 1,
    aggregation: "COUNT",
    numberFormat: "0.00%",
  });
  expect(formats(grid)[1]).toEqual([undefined, "$#,##0", "0.00%"]);

  expect(widths()).not.toEqual(widths_before);

  grid.undo();
  expect(grid.getPivots("data")[0]?.values[1]).toEqual({ field: 1, aggregation: "COUNT" });
  expect(widths()).toEqual(widths_before);
});

/**
 * Date (each cell formatted `yyyy-mm-dd`), Region, Price (a `$#,##0.00`
 * column) and Units in A1:D4, with pivots anchored from column G.
 */
function sales_snapshot(pivots: PivotDefinition[]): WorkbookSnapshot {
  const dated = (row: number, serial: number) => ({
    ...snapshotLiteral(row, 0, serial),
    style: { numberFormat: "yyyy-mm-dd" },
  });
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "sales" },
    sheets: [
      {
        id: "sales",
        name: "Sales",
        order: 0,
        rowCount: 20,
        columns: Array.from({ length: 12 }, (_, col) => ({
          key: `c${col}`,
          header: `c${col}`,
          width: 80,
          type: "general" as const,
          ...(col === 2 ? { numberFormat: "$#,##0.00" } : {}),
        })),
        pivots,
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 4,
            cells: [
              snapshotLiteral(0, 0, "Date"),
              snapshotLiteral(0, 1, "Region"),
              snapshotLiteral(0, 2, "Price"),
              snapshotLiteral(0, 3, "Units"),
              dated(1, 45658),
              snapshotLiteral(1, 1, "East"),
              snapshotLiteral(1, 2, 9.5),
              snapshotLiteral(1, 3, 1),
              dated(2, 45658),
              snapshotLiteral(2, 1, "West"),
              snapshotLiteral(2, 2, 12),
              snapshotLiteral(2, 3, 2),
              dated(3, 45689),
              snapshotLiteral(3, 1, "East"),
              snapshotLiteral(3, 2, 9.5),
              snapshotLiteral(3, 3, 3),
            ],
          },
        ],
      },
    ],
  };
}

const sales_pivot = (id: string, fields: Pick<PivotDefinition, "rows" | "columns">) => ({
  id,
  name: id,
  source: { range: { sheet: "sales", start: { row: 0, col: 0 }, end: { row: 3, col: 3 } } },
  anchor: { row: 0, col: 6 },
  ...fields,
  values: [{ field: 3, aggregation: "SUM" as const }],
});

/** The text the grid paints in each cell of `rows` × `cols` of the sales sheet, row by row. */
function painted(grid: Grid, rows: number, cols: readonly number[]): string[][] {
  const window = grid.store.getVisibleWindow("sales", { start: 0, end: rows }, cols);
  return Array.from({ length: rows }, (_, row) =>
    cols.map((_, col) => {
      const at = row * cols.length + col;
      const format = window.styles[window.styleIds[at] ?? 0]?.numberFormat;
      return cellDisplayText(window.values[at] ?? null, format);
    }),
  );
}

it("paints compact row labels in each row field's source number format, as Excel does", () => {
  const grid = createGridFromSnapshot(
    document.body.appendChild(document.createElement("div")),
    sales_snapshot([sales_pivot("by-date", { rows: [0, 1], columns: [] })]),
  );
  grids.push(grid);

  // One label column holds the dates and, under each, its regions.
  expect(painted(grid, 7, [6, 7]).map(([label = ""]) => label)).toEqual([
    "Row Labels",
    "2025-01-01",
    "East",
    "West",
    "2025-02-01",
    "East",
    "Grand Total",
  ]);
});

it("paints column labels in the column field's source number format, as Excel does", () => {
  const grid = createGridFromSnapshot(
    document.body.appendChild(document.createElement("div")),
    sales_snapshot([sales_pivot("by-price", { rows: [1], columns: [2] })]),
  );
  grids.push(grid);

  // Excel's header: the value caption and "Column Labels", then the column items.
  expect(painted(grid, 2, [6, 7, 8])[1]).toEqual(["Row Labels", "$9.50", "$12.00"]);
});

it("passes each label's source number format with the pivot's output to the XLSX export", async () => {
  const grid = createGridFromSnapshot(
    document.body.appendChild(document.createElement("div")),
    sales_snapshot([sales_pivot("by-date", { rows: [0, 1], columns: [2] })]),
  );
  grids.push(grid);
  let passed: readonly DashboardExport[] | undefined;
  setXlsxWorkbookBackend({
    name: "capture",
    async toXlsxWorkbook(_snapshot, _options, context) {
      passed = context?.pivotOutputs;
      return new Uint8Array();
    },
    async fromXlsxWorkbook() {
      throw new Error("not used");
    },
  });
  try {
    await toXlsxWorkbook(grid);
  } finally {
    setXlsxWorkbookBackend(null);
  }

  // Prices label the columns; dates and their regions share the label column.
  const formats = passed?.[0]?.items[0]?.numberFormats;
  expect(formats?.[1]?.slice(0, 3)).toEqual([null, "$#,##0.00", "$#,##0.00"]);
  expect(formats?.slice(2).map(([label]) => label)).toEqual([
    "yyyy-mm-dd",
    null,
    null,
    "yyyy-mm-dd",
    null,
    null,
  ]);
});

/** The styles the renderer receives for `rows` × `cols` of the sales sheet, row by row. */
function painted_styles(
  grid: Grid,
  rows: readonly number[],
  cols: readonly number[],
): (CellStyle | undefined)[][] {
  let painted: (CellStyle | undefined)[][] = [];
  const recorder: Renderer = {
    mount() {},
    setLayout() {},
    setViewport() {},
    paint(view) {
      painted = rows.map((row) =>
        cols.map((col) => {
          const at = (row - view.rows.start) * view.cols.length + view.cols.indexOf(col);
          return view.styles[view.styleIds[at] ?? 0];
        }),
      );
    },
    setTheme() {},
    setRenderers() {},
    destroy() {},
  };
  expect(Reflect.set(grid, "renderer", recorder)).toBe(true);
  // An edit away from the pivot makes the next frame read the window again.
  const edit = {
    op: "set" as const,
    addr: { sheet: "sales", row: 9, col: 0 },
    value: { kind: "literal" as const, value: 1 },
  };
  expect(grid.store.applyTransaction({ patches: [edit] }).status).toBe("applied");
  grid.refresh();
  return painted;
}

it("paints Excel's default PivotTable style: an accent header row, bold subtotals and Grand Total, indented compact levels", () => {
  const grid = createGridFromSnapshot(
    document.body.appendChild(document.createElement("div")),
    sales_snapshot([sales_pivot("by-date", { rows: [0, 1], columns: [] })]),
  );
  grids.push(grid);
  // The styles the grid paints in G1:H7, row by row.
  const painted = painted_styles(grid, [0, 1, 2, 3, 4, 5, 6], [6, 7]);

  // Accent 1 at Lighter 80 % fills and Lighter 40 % lines, on the white sheet.
  const fill = "#dae3f3";
  const line = { color: "#8faadc" };
  const look = (style: CellStyle | undefined) => ({
    bold: style?.bold,
    fill: style?.backgroundColor,
    top: style?.border?.top,
    bottom: style?.border?.bottom,
    indent: style?.indent,
  });
  const plain = {
    bold: undefined,
    fill: undefined,
    top: undefined,
    bottom: undefined,
    indent: undefined,
  };
  expect(painted.map((row) => row.map(look))).toEqual([
    // Header row.
    [
      { ...plain, bold: true, fill, bottom: line },
      { ...plain, bold: true, fill, bottom: line },
    ],
    // A date and its subtotal after its +/- button, then its regions one
    // level in, where the date's label starts.
    [
      { ...plain, bold: true, indent: 1 },
      { ...plain, bold: true },
    ],
    [{ ...plain, indent: 1 }, plain],
    [{ ...plain, indent: 1 }, plain],
    [
      { ...plain, bold: true, indent: 1 },
      { ...plain, bold: true },
    ],
    [{ ...plain, indent: 1 }, plain],
    // Grand Total.
    [
      { ...plain, bold: true, fill, top: line },
      { ...plain, bold: true, fill, top: line },
    ],
  ]);
});

it("left-aligns compact row labels, dates and numbers too, and leaves outline labels and column labels to their type, as Excel does", () => {
  const grid = createGridFromSnapshot(
    document.body.appendChild(document.createElement("div")),
    sales_snapshot([
      sales_pivot("compact", { rows: [0, 1], columns: [] }),
      {
        ...sales_pivot("outline", { rows: [0, 1], columns: [] }),
        anchor: { row: 0, col: 9 },
        layout: "outline" as const,
      },
      {
        ...sales_pivot("by-price", { rows: [1], columns: [2] }),
        anchor: { row: 10, col: 6 },
      },
    ]),
  );
  grids.push(grid);
  const align = (rows: readonly number[], cols: readonly number[]) =>
    painted_styles(grid, rows, cols).map((row) => row.map((style) => style?.align));

  // Excel 16 reads xlLeft on every row label cell of a compact pivot, the
  // Grand Total's included, and xlGeneral on its "Row Labels" header.
  expect(align([0, 1, 2, 3, 4, 5, 6], [6, 7])).toEqual([
    [undefined, undefined],
    ...Array.from({ length: 6 }, () => ["left" as const, undefined]),
  ]);
  // Outline and tabular labels stay general, so a date or a number sits right.
  expect(align([1, 2, 3, 4, 5, 6, 7, 8], [9, 10])).toEqual(
    Array.from({ length: 8 }, () => [undefined, undefined]),
  );
  // Column items stay general too; the compact row labels under them are left.
  expect(align([11, 12, 13], [6, 7, 8])).toEqual([
    [undefined, undefined, undefined],
    ["left", undefined, undefined],
    ["left", undefined, undefined],
  ]);
});
