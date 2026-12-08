import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type {
  CellScalar,
  CellStyle,
  Renderer,
  WorkbookSnapshot,
  WorkbookTable,
} from "../src/types.js";
import { answerDialog, elementAdded } from "./fixtures.js";

let restore_stubs: () => void;
const disposers: (() => void)[] = [];

beforeAll(async () => {
  await initSheetwrite();
  // Load the ribbon chunk once, so the grid's own import resolves at once.
  await import("../src/ribbon/ribbon.js");
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(() => {
  for (const dispose of disposers.splice(0).reverse()) dispose();
  restore_stubs();
  document.body.replaceChildren();
});

const ROWS: (readonly CellScalar[])[] = [
  ["Region", "Sales"],
  ["North", 10],
  ["South", 20],
];

/** Table1 over A1:B3 in Excel's default style, as XLSX import keeps it. */
const SALES_TABLE: WorkbookTable = {
  id: "sales",
  name: "Sales",
  range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } },
  columns: [
    { id: "1", name: "Region" },
    { id: "2", name: "Sales" },
  ],
  headerRow: true,
  totalsRow: false,
  style: { name: "TableStyleMedium2", showRowStripes: true },
};

/** A grid with a header row and two data rows in A1:B3, `tables`, and the ribbon. */
function mount(tables: WorkbookTable[] = []): {
  grid: GridImpl;
  host: HTMLElement;
  store: SheetwriteStore;
} {
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Sales",
        order: 0,
        rowCount: 10,
        columns: ["a", "b", "c"].map((key) => ({ key, header: key, width: 100, type: "text" })),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: ROWS.length,
            colCount: 2,
            cells: ROWS.flatMap((row, row_offset) =>
              row.map((value, col_offset) => ({
                rowOffset: row_offset,
                colOffset: col_offset,
                value: { kind: "literal" as const, value },
              })),
            ),
          },
        ],
        tables,
      },
    ],
  };
  const store = SheetwriteStore.fromSnapshot(snapshot);
  const host = document.createElement("div");
  Object.defineProperties(host, { clientWidth: { value: 900 }, clientHeight: { value: 500 } });
  document.body.appendChild(host);
  const grid = new GridImpl(
    host,
    { workbook: store.getWorkbook(), config: { ribbon: true } },
    store,
  );
  disposers.push(
    () => store.dispose(),
    () => grid.destroy(),
  );
  grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
  return { grid, host, store };
}

async function create_table_dialog(host: HTMLElement): Promise<HTMLDialogElement> {
  const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
  expect(dialog.querySelector(".sheetwrite-dialog-title")?.textContent).toBe("Create Table");
  return dialog;
}

/** The style the grid paints at data `row`, `col` in its last frame. */
function record_paint(grid: GridImpl): (row: number, col: number) => CellStyle | undefined {
  let last: Parameters<Renderer["paint"]>[0] | null = null;
  const recorder: Renderer = {
    mount() {},
    setLayout() {},
    setViewport() {},
    paint(view) {
      last = view;
    },
    setTheme() {},
    setRenderers() {},
    destroy() {},
  };
  expect(Reflect.set(grid, "renderer", recorder)).toBe(true);
  const windows: unknown = Reflect.get(grid, "read_windows");
  if (typeof windows !== "object" || windows === null || !("invalidateData" in windows)) {
    throw new Error("expected the grid's read windows");
  }
  const invalidate = windows.invalidateData as () => void;
  return (row, col) => {
    // A frame repaints only what changed; the recorder needs this one in full.
    invalidate.call(windows);
    grid.refresh();
    const view = last;
    if (view === null) return undefined;
    const index = (row - view.rows.start) * view.cols.length + view.cols.indexOf(col);
    return view.styles[view.styleIds[index] ?? 0];
  };
}

/** Open the ribbon tab named `name`. */
function open_tab(host: HTMLElement, name: string): HTMLElement {
  const tab = [...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')].find(
    (candidate) => candidate.textContent === name,
  );
  if (tab === undefined) throw new Error(`no ${name} tab`);
  tab.click();
  return tab;
}

/** The ribbon control labelled `label`. */
function control<T extends HTMLElement>(host: HTMLElement, label: string): T {
  const found = host.querySelector<T>(`.sheetwrite-ribbon [aria-label="${label}"]`);
  if (found === null) throw new Error(`no ribbon control "${label}"`);
  return found;
}

/** Pick `style` in the open gallery of Format as Table or Quick Styles. */
function pick_style(trigger: HTMLElement, style: string): void {
  trigger.click();
  const item = document.querySelector<HTMLButtonElement>(
    `.sheetwrite-ribbon-gallery [aria-label="${style}"]`,
  );
  if (item === null) throw new Error(`no gallery item "${style}"`);
  item.click();
}

/** Table Design's Table Style Options checkbox labelled `label`. */
function option_box(host: HTMLElement, label: string): HTMLInputElement {
  const box = [...host.querySelectorAll<HTMLLabelElement>(".sheetwrite-ribbon-check")].find(
    (candidate) => candidate.textContent === label,
  );
  const input = box?.querySelector("input");
  if (!input) throw new Error(`no ${label} box`);
  return input;
}

/** Excel's table filter buttons, as XLSX import keeps them. */
const FILTER = { name: "autoFilter", attributes: {}, text: "", children: [] };

/** Let the ribbon read the state after a change. */
async function settle(): Promise<void> {
  for (let turn = 0; turn < 3; turn++) await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("Create Table", () => {
  it.each([
    ["Insert › Tables › Table", null],
    // Ctrl+L reaches the page in Chrome, Edge and Firefox; Ctrl+T in Excel for Mac's place.
    ["Ctrl+L", { key: "l", ctrlKey: true }],
    ["Ctrl+T", { key: "t", ctrlKey: true }],
  ] as const)("opens from %s", async (_name, keys) => {
    const { host } = mount();
    if (keys === null) {
      await import("../src/ribbon/ribbon.js");
      const tab = [...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')].find(
        (candidate) => candidate.textContent === "Insert",
      );
      tab?.click();
      host.querySelector<HTMLButtonElement>('.sheetwrite-ribbon [aria-label="Table"]')?.click();
    } else {
      const grid_root = host.querySelector<HTMLElement>(".sheetwrite-scroller") ?? host;
      const event = new KeyboardEvent("keydown", { ...keys, bubbles: true, cancelable: true });
      grid_root.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(true);
    }
    await create_table_dialog(host);
  });

  it("makes the current region a table with headers in place of the sheet's AutoFilter, and refuses one that overlaps it", async () => {
    const { grid, host, store } = mount();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } });
    const sales_filter = { kind: "compare", op: "gt", value: 0 } as const;
    grid.setColumnFilter(1, sales_filter);
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
    grid.actions.createTable();
    const dialog = await create_table_dialog(host);
    expect(dialog.querySelector<HTMLInputElement>("input.sheetwrite-input")?.value).toBe(
      "=$A$1:$B$3",
    );
    expect(dialog.querySelector<HTMLInputElement>('input[type="checkbox"]')?.checked).toBe(true);
    await answerDialog(host, "OK");

    const [table] = store.getWorkbook().sheets[0]?.tables ?? [];
    expect(table).toMatchObject({
      name: "Table1",
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } },
      headerRow: true,
      totalsRow: false,
      columns: [
        { id: "1", name: "Region" },
        { id: "2", name: "Sales" },
      ],
      style: { name: "TableStyleMedium2", showRowStripes: true },
    });
    // The table's own AutoFilter takes the place of the sheet's over it, and
    // keeps its filters (verified in Excel 16.0.20625).
    expect(table?.autoFilter).toBeDefined();
    expect(table?.columns[1]?.filter).toEqual(sales_filter);
    expect(grid.getAutoFilter()).toBeNull();
    // One step: Undo removes the table and brings the sheet's AutoFilter back.
    grid.undo();
    expect(store.getWorkbook().sheets[0]?.tables ?? []).toEqual([]);
    expect(grid.getAutoFilter()).not.toBeNull();
    grid.redo();

    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 2, col: 1 }, end: { row: 4, col: 2 } },
    });
    grid.actions.createTable();
    await answerDialog(host, "OK");
    const alert = await elementAdded(
      host,
      '.sheetwrite-dialog[role="alertdialog"]',
      HTMLDialogElement,
    );
    expect(alert.textContent).toContain("A table can't overlap another table.");
    expect(store.getWorkbook().sheets[0]?.tables).toHaveLength(1);
  });
});

describe("table styles", () => {
  it("draws an imported table in its style under the cells' own formats, and redraws a new style", async () => {
    const { grid } = mount([SALES_TABLE]);
    const painted = record_paint(grid);
    // The first frame of a sheet with a table loads the table styles; the next draws them.
    painted(0, 0);
    await import("../src/table-styles.js");
    await settle();
    // TableStyleMedium2: Excel's blue header with white bold text, then banded rows.
    expect(painted(0, 0)).toMatchObject({
      backgroundColor: "#4472c4",
      color: "#ffffff",
      bold: true,
    });
    const band = painted(1, 0)?.backgroundColor;
    expect(band).toBeDefined();
    expect(band).not.toBe("#4472c4");
    expect(painted(2, 0)?.backgroundColor).toBeUndefined();
    expect(painted(0, 2)?.backgroundColor).toBeUndefined();

    // A fill the user sets wins over the band.
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
    grid.actions.setFillColor("#ff0000");
    expect(painted(1, 1)?.backgroundColor).toBe("#ff0000");

    grid.applyTransaction({
      patches: [
        {
          op: "updateTable",
          sheet: "s1",
          tableId: "sales",
          patch: { style: { name: "TableStyleLight1", showRowStripes: true } },
        },
      ],
    });
    // Light 1 has no header fill, only bold text over a line.
    expect(painted(0, 0)?.backgroundColor).toBeUndefined();
    expect(painted(0, 0)?.bold).toBe(true);
  });

  it("Format as Table makes a table in the picked style, and restyles the table at the active cell", async () => {
    const { host, store } = mount();
    // The grid imports the ribbon lazily; awaiting the same module mounts it.
    await import("../src/ribbon/ribbon.js");
    open_tab(host, "Home");
    pick_style(control(host, "Format as Table"), "Table Style Light 9");
    await create_table_dialog(host);
    await answerDialog(host, "OK");
    const style = () => store.getWorkbook().sheets[0]?.tables?.[0]?.style;
    expect(style()).toMatchObject({ name: "TableStyleLight9", showRowStripes: true });

    pick_style(control(host, "Format as Table"), "Table Style Dark 2");
    expect(style()).toMatchObject({ name: "TableStyleDark2", showRowStripes: true });
  });
});

describe("Table Design", () => {
  it("shows only while the active cell is in a table, and its options change the table", async () => {
    const { grid, host, store } = mount([SALES_TABLE]);
    const table = () => store.getWorkbook().sheets[0]?.tables?.[0];
    const design = () =>
      [...host.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')].find(
        (candidate) => candidate.textContent === "Table Design",
      );
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 5, col: 3 } });
    await settle();
    expect(design()?.hidden).toBe(true);
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    await settle();
    expect(design()?.hidden).toBe(false);
    open_tab(host, "Table Design");

    expect(option_box(host, "Banded Rows").checked).toBe(true);
    option_box(host, "Banded Columns").click();
    expect(table()?.style).toMatchObject({ name: "TableStyleMedium2", showColumnStripes: true });

    // Total Row: Excel's "Total" and a SUBTOTAL of the last column, in a new row under the data.
    option_box(host, "Total Row").click();
    await settle();
    expect(table()).toMatchObject({ totalsRow: true, range: { end: { row: 3, col: 1 } } });
    expect(store.getFormula({ sheet: "s1", row: 3, col: 1 })).toBe("=SUBTOTAL(109,Sales[Sales])");
    expect(store.getCell({ sheet: "s1", row: 3, col: 1 }).resolved).toBe(30);
    expect(store.getCell({ sheet: "s1", row: 3, col: 0 }).resolved).toBe("Total");

    const name = host.querySelector<HTMLInputElement>(".sheetwrite-ribbon-field input");
    if (name === null) throw new Error("no Table Name box");
    name.focus();
    name.value = "Regions";
    name.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(table()?.name).toBe("Regions");
  });

  it("Header Row: off leaves the names with the table; on puts them in the free row above, and is refused over a value there", async () => {
    const { grid, host, store } = mount([{ ...SALES_TABLE, autoFilter: FILTER }]);
    const table = () => store.getWorkbook().sheets[0]?.tables?.[0];
    const cell = (row: number, col: number) => store.getCell({ sheet: "s1", row, col }).resolved;
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    await import("../src/ribbon/ribbon.js");
    await settle();
    open_tab(host, "Table Design");

    // Off: the header cells empty, the range starts at the data, and AutoFilter goes, as in Excel.
    option_box(host, "Header Row").click();
    await settle();
    expect(table()).toMatchObject({ headerRow: false, range: { start: { row: 1 } } });
    expect(table()?.autoFilter).toBeUndefined();
    expect(cell(0, 0)).toBeNull();

    // On, with A1:B1 free: the names come back there.
    option_box(host, "Header Row").click();
    await settle();
    expect(table()).toMatchObject({
      headerRow: true,
      range: { start: { row: 0 }, end: { row: 2 } },
    });
    expect([cell(0, 0), cell(0, 1), cell(1, 0)]).toEqual(["Region", "Sales", "North"]);

    // On, with a value above the data: a table's cells never shift in part, so Excel's message refuses it.
    option_box(host, "Header Row").click();
    await settle();
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: "Q1" },
        },
      ],
    });
    option_box(host, "Header Row").click();
    const alert = await elementAdded(
      host,
      '.sheetwrite-dialog[role="alertdialog"]',
      HTMLDialogElement,
    );
    expect(alert.textContent).toContain("attempting to shift cells in a table");
    expect(table()).toMatchObject({
      headerRow: false,
      range: { start: { row: 1 }, end: { row: 2 } },
    });
    expect([cell(0, 0), cell(1, 0)]).toEqual(["Q1", "North"]);
  });
});
