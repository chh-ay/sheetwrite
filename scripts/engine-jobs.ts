// What people do with a sheet, each as one job. The first engine file holds the functions these
// jobs run (`record-engine-functions.ts`). No job uses the time or random numbers, so the same
// engine gives the same recording.
import type { Page } from "@playwright/test";

import type * as Core from "../packages/core/src/index.js";
import type { ColumnCellStyle, DataColumnType, Grid, Sheet } from "../packages/core/src/index.js";
import type * as Engine from "../packages/wasm/loader.js";

type Job = (page: Page) => Promise<void>;
type Cell = string | number | { kind: "formula"; src: string };

/** A sheet to open: the cells of each column, and the formulas an app writes into it at once. */
interface SheetToOpen {
  sheet?: Partial<Sheet>;
  columns: Cell[][];
  /** How the texts of a column are read, by its number. */
  types?: Record<number, DataColumnType>;
  formulas?: [row: number, column: number, formula: string][];
}

/** The packages as the page's import map names them. */
const CORE = "@sheetwrite/core";
const ENGINE = "@sheetwrite/wasm";
const ROWS = 2_000;
const SETTLE_MS = 400;
const NAMES = ["Notebook", "Pen", "Folder", "Café table", "Lamp", "Desk, large", "Chair"];

const rows = <Value>(cell: (row: number) => Value, count = ROWS): Value[] =>
  Array.from({ length: count }, (_, row) => cell(row));
const formula = (src: string): Cell => ({ kind: "formula", src });
const PRODUCTS: Cell[][] = [
  rows((row) => `${NAMES[row % NAMES.length]} ${row}`),
  rows((row) => (row % 7) * 1.25 - 2),
  rows((row) => row * 1_000.5),
  rows((row) => 45_000 + row),
];
const WITH_FORMULA_COLUMN = [...PRODUCTS, rows(() => 0)];

const EVERYDAY_FORMULAS = [
  "=SUM(B1:B100)",
  "=AVERAGE(C1:C100)",
  '=IF(B2>0,"yes","no")',
  "=B2*C2+1",
  "=ROUND(C3/3,2)",
  "=MAX(B:B)-MIN(B:B)",
  "=COUNT(A1:C50)+COUNTA(A1:A50)",
  '=COUNTIF(B1:B500,">0")',
  '=SUMIF(B1:B500,">0",C1:C500)',
  '=SUMIFS(C1:C500,B1:B500,">0",C1:C500,"<100000")',
  '=VLOOKUP("Pen 1",A1:C500,3,FALSE)',
  '=XLOOKUP("Folder 2",A1:A500,C1:C500)',
  "=INDEX(C1:C500,MATCH(5002.5,C1:C500,0))",
  '=A1&" - "&TEXT(C2,"#,##0.00")',
  '=IFERROR(1/0,"none")',
  "=LEFT(A1,3)&LEN(A2)&UPPER(A3)",
  "=YEAR(D1)+MONTH(D1)",
  "=AND(B1>0,OR(B2>0,NOT(B3>0)))",
  "=B1%",
  "=SUMPRODUCT(B1:B50,C1:C50)",
].map((src, row): [number, number, string] => [row, 4, src]);

const FORMULAS_OVER_RANGES = [
  '=SUMPRODUCT((LEFT(A2:A100,3)="Pen")*B2:B100)',
  '=SUMPRODUCT((A2:A100="Pen 1")*1,C2:C100)',
  "=SUM((B2:B100>0)*C2:C100)",
  "=SUMPRODUCT(--(B2:B100=3),C2:C100)",
  "=SUMPRODUCT(B2:B100*C2:C100)",
  '=LOOKUP(2,1/(A2:A100<>""),C2:C100)',
  "=SUM(LARGE(C2:C100,{1,2,3}))",
  "=OR(B2={1,2,3})",
  "=SUM(ROUND(C2:C100,1))",
  "=SUMPRODUCT((MOD(ROW(B2:B100),2)=0)*B2:B100)",
  "=SUM(INDEX(B2:C100,0,2))",
  "=INDEX(C2:C100,MATCH(1,(B2:B100>0)*(C2:C100>5000),0))",
  "=SUM(COUNTIF(B:B,{-2,0.5}))",
  "=SUM({1,2,3})",
  "=SUM(LEN(A2:A100))",
  "=MAX(ABS(B2:B100))",
  // Last, because its results fill the cells below it.
  "=B2:B9*C2:C9",
].map((src, row): [number, number, string] => [row, 4, src]);

/** What people give a column that they want to stand out. */
const LOOK: ColumnCellStyle = {
  font: { bold: true, color: "#1f4e79", size: 12 },
  fill: { solid: { theme: "accent1", tint: 0.8 } },
  borders: { bottom: { style: "thin", color: "#999999" }, right: { style: "medium" } },
  alignment: { horizontal: "center" },
};

/** Opens `content` in a grid that fills the page, and waits until it stands still. */
async function open_sheet(page: Page, content: SheetToOpen): Promise<void> {
  const input = { ...content, address: CORE };
  await page.evaluate(async ({ address, sheet, columns, types = {}, formulas }: typeof input) => {
    // Only the page can load the package: it's the one with the engine that records.
    const core: typeof Core = await import(address);
    const host = document.querySelector<HTMLElement>("#grid");
    if (host === null) throw new Error("the page has no place for the grid");

    await core.initSheetwrite();
    const row_count = Math.max(...columns.map((cells) => cells.length));
    const grid = await core.createGrid(host, {
      workbook: {
        activeSheet: "one",
        sheets: [
          {
            id: "one",
            name: "One",
            rowCount: row_count,
            columns: columns.map((_, column) => ({
              key: `c${column}`,
              header: `C${column}`,
              width: 110,
            })),
            ...sheet,
          },
        ],
      },
      data: {
        rowCount: row_count,
        columns: Object.fromEntries(columns.map((cells, column) => [`c${column}`, cells])),
        columnTypes: Object.fromEntries(
          Object.entries(types).map(([column, type]) => [`c${column}`, type]),
        ),
      },
    });
    Reflect.set(globalThis, "jobGrid", grid);
    if (formulas === undefined) return;

    const result = grid.applyTransaction({
      patches: formulas.map(([row, col, src]) => ({
        op: "set",
        addr: { sheet: "one", row, col },
        value: { kind: "formula", src },
      })),
    });
    if (result.status !== "applied") throw new Error(`the formulas: ${JSON.stringify(result)}`);
  }, input);
  await page.waitForTimeout(SETTLE_MS);
}

/** Runs `act` in the page, on the open grid. */
async function with_grid(page: Page, act: (grid: Grid) => unknown): Promise<void> {
  await page.evaluate(`(${act.toString()})(globalThis.jobGrid)`);
  await page.waitForTimeout(SETTLE_MS);
}

async function press(page: Page, ...keys: string[]): Promise<void> {
  for (const key of keys) await page.keyboard.press(key);
  await page.waitForTimeout(SETTLE_MS);
}

/** Scrolls both ways, clicks, moves and selects. */
async function look_around(page: Page): Promise<void> {
  await page.mouse.move(500, 300);
  for (const [right, down] of [
    [0, 1_500],
    [600, 20_000],
    [-600, -30_000],
  ] as const) {
    await page.mouse.wheel(right, down);
    await page.waitForTimeout(SETTLE_MS);
  }
  await page.mouse.click(300, 200);
  await press(page, "ArrowDown", "ArrowRight", "Shift+ArrowDown", "Shift+ArrowRight", "PageDown");
  await press(page, "ControlOrMeta+ArrowDown", "ControlOrMeta+Home", "ControlOrMeta+a");
}

export const ENGINE_JOBS: Readonly<Record<string, Job>> = {
  async numbers(page) {
    await open_sheet(page, { columns: PRODUCTS });
    await look_around(page);
  },

  async "a wide sheet"(page) {
    const columns = Array.from({ length: 200 }, (_, column) => rows((row) => row * column, 500));
    await open_sheet(page, { columns });
    await look_around(page);
  },

  async "formats, a table, a chart and rules"(page) {
    const formats = [undefined, "0%", '[Red]-0.0;"$"0.00', "yyyy-mm-dd"];
    const area = (column: number, end_row: number, end_column = column) => ({
      sheet: "one",
      start: { row: 0, col: column },
      end: { row: end_row, col: end_column },
    });
    await open_sheet(page, {
      columns: PRODUCTS,
      sheet: {
        frozenRows: 1,
        frozenCols: 1,
        columns: formats.map((format, column) => ({
          key: `c${column}`,
          header: `C${column}`,
          width: 110,
          ...(format === undefined ? {} : { numberFormat: format }),
          headerStyle: { font: { bold: true } },
          ...(column === 2 ? { cellStyle: LOOK } : {}),
        })),
        merges: [{ r0: 4, c0: 3, r1: 5, c1: 3 }],
        notes: [{ addr: { sheet: "one", row: 1, col: 1 }, text: "Check this" }],
        conditionalFormats: [
          {
            range: area(1, 500),
            when: { kind: "greaterThan", value: 3 },
            style: { font: { bold: true }, fill: { solid: "#fff2cc" } },
          },
          {
            range: area(2, 500),
            when: { kind: "formula", source: "=C1>B1" },
            style: { font: { bold: true }, fill: { solid: "#fff2cc" } },
          },
        ],
        tables: [
          {
            id: "products",
            name: "Products",
            range: area(0, 100, 2),
            columns: ["Product", "Share", "Amount"].map((name) => ({ id: name, name })),
            headerRow: true,
            totalsRow: false,
          },
        ],
        charts: [
          {
            id: "amounts",
            kind: "column",
            title: "Amounts",
            anchor: { row: 2, col: 3, offsetX: 4, offsetY: 2, width: 400, height: 300 },
            series: [{ values: area(2, 10), categories: area(0, 10) }],
          },
        ],
      },
    });
    await look_around(page);
  },

  async "texts read as dates and numbers"(page) {
    const days = rows(
      (row) =>
        `2026-${String((row % 12) + 1).padStart(2, "0")}-${String((row % 28) + 1).padStart(2, "0")}`,
    );
    const amounts = rows((row) => (row % 5 === 0 ? `1,${100 + (row % 900)}.50` : `${row}`));
    await open_sheet(page, {
      columns: [...PRODUCTS, days, amounts, rows((row) => 10 ** (row % 30))],
      types: { 4: "date", 5: "number" },
    });
    await look_around(page);
  },

  async "a saved document"(page) {
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas: EVERYDAY_FORMULAS });
    await page.evaluate(async (address) => {
      const core: typeof Core = await import(address);
      const before: Grid = Reflect.get(globalThis, "jobGrid");
      const snapshot = before.exportSnapshot();
      before.destroy();
      const host = document.querySelector<HTMLElement>("#grid");
      if (host === null) throw new Error("the page has no place for the grid");
      Reflect.set(globalThis, "jobGrid", await core.createGrid(host, { snapshot }));
    }, CORE);
    await page.waitForTimeout(SETTLE_MS);
    await look_around(page);
  },

  async "opened with formulas"(page) {
    const totals = rows((row) => formula(`=B${row + 1}*C${row + 1}`));
    const doubled = rows((row) => formula(`=SUM(E${row + 1}:E${row + 1})*2`));
    await open_sheet(page, { columns: [...PRODUCTS, totals, doubled] });
    await look_around(page);
  },

  async "everyday formulas"(page) {
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas: EVERYDAY_FORMULAS });
    await look_around(page);
  },

  async "formulas over ranges"(page) {
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas: FORMULAS_OVER_RANGES });
    await look_around(page);
  },

  async "a chain of formulas"(page) {
    const formulas = rows((row): [number, number, string] => [
      row,
      4,
      row === 0 ? "=B1" : `=B${row + 1}*C${row + 1}+E${row}`,
    ]);
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas });
    await look_around(page);
  },

  async "type, delete, undo"(page) {
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas: EVERYDAY_FORMULAS });
    await page.mouse.click(300, 200);
    await page.keyboard.type("12.5");
    await press(page, "Enter");
    await page.keyboard.type("some text");
    await press(page, "Tab");
    await page.keyboard.type("=B1+1");
    await press(page, "Enter", "Delete");
    await press(page, "ControlOrMeta+z", "ControlOrMeta+z", "ControlOrMeta+y");
  },

  async "copy, cut, fill, bold"(page) {
    await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas: EVERYDAY_FORMULAS });
    await page.mouse.click(300, 200);
    await press(page, "Shift+ArrowDown", "Shift+ArrowRight", "ControlOrMeta+c");
    await press(page, "ArrowDown", "ArrowDown", "ArrowDown", "ControlOrMeta+v", "ControlOrMeta+x");
    await press(page, "ArrowRight", "ControlOrMeta+v", "ControlOrMeta+z");
    await press(page, "Shift+ArrowDown", "Shift+ArrowDown", "ControlOrMeta+d", "ControlOrMeta+b");
  },

  async "rows and columns"(page) {
    await open_sheet(page, { columns: WITH_FORMULA_COLUMN, formulas: EVERYDAY_FORMULAS });
    await with_grid(page, (grid) => grid.insertRows(3, 2));
    await with_grid(page, (grid) => grid.removeRows(10, 1));
    await with_grid(page, (grid) => grid.undo());
    await with_grid(page, (grid) => grid.hideColumns([1]));
    await with_grid(page, (grid) => grid.showColumns([1]));
  },

  async "the engine without a grid"(page) {
    await page.evaluate(async (address) => {
      const wasm: typeof Engine = await import(address);
      const engine = await wasm.createEngine();
      const store = new engine.CellStore();
      const sheet = store.addSheet(3, 100);
      store.beginMutation();
      store.setNumber(sheet, 0, 0, 12.5, 0);
      store.setString(sheet, 0, 1, "Notebook", 0);
      store.setFormula(sheet, 0, 2, "=A1*2", 0);
      store.commitSources();
      store.getCell(sheet, 0, 2).free();
      store.free();
    }, ENGINE);
  },

  async "sort, filter, find"(page) {
    await open_sheet(page, { columns: PRODUCTS });
    await with_grid(page, (grid) => grid.sortBy(1, true));
    await with_grid(page, (grid) => grid.sortBy(0, false));
    await with_grid(page, (grid) => grid.filterBy(0, "Pen"));
    await with_grid(page, (grid) => grid.clearView());
    await with_grid(page, (grid) => grid.search("Lamp"));
    await with_grid(page, (grid) => grid.findNext());
  },
};
