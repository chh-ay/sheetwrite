import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  type ContextMenuItem,
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type SnapshotGridOptions,
  type WorkbookSnapshot,
} from "../src/index.js";
import {
  pivotCellDoubleClick,
  pivotMenu,
  togglePivotItemAt,
} from "../src/panels/panel-controller.js";
import { loadPanels } from "../src/panels/panel-loader.js";
import { editPivotCell, pivotDataFormula } from "../src/panels/pivot-actions.js";
import { showPivotDetails } from "../src/panels/pivot-drill.js";
import { pivotsAddon } from "../src/pivots.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { installCanvasTestStubs } from "../src/testing.js";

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

const REGION = 0;
const SEGMENT = 1;
const QUARTER = 2;
const AMOUNT = 3;
const HEADERS = ["Region", "Segment", "Quarter", "Amount"];
const ORDERS: readonly (readonly [string, string, string, number])[] = [
  ["East", "Retail", "Q1", 10],
  ["West", "Online", "Q2", 8],
  ["North", "Retail", "Q1", 6],
  ["East", "Online", "Q2", 5],
  ["East", "Retail", "Q1", 2],
];

/**
 * Sales by region down and quarter across, on Report at A1. Excel's compact
 * layout: "Sum of Amount" and "Column Labels" in row 1, "Row Labels" and the
 * quarters in row 2, then East, North, West and Grand Total.
 */
function sales_pivot(changes: Partial<PivotDefinition> = {}): PivotDefinition {
  return {
    id: "sales",
    name: "Sales",
    source: { table: "orders" },
    anchor: { row: 0, col: 0 },
    rows: [REGION],
    columns: [QUARTER],
    values: [{ field: AMOUNT, aggregation: "SUM" }],
    ...changes,
  };
}

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

function mount(pivot: PivotDefinition = sales_pivot(), options: SnapshotGridOptions = {}): Grid {
  const columns = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 100,
      type: "text" as const,
    }));
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 10,
        columns: columns(4),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: {
              sheet: "data",
              start: { row: 0, col: 0 },
              end: { row: ORDERS.length, col: 3 },
            },
            columns: HEADERS.map((name) => ({ id: name.toLowerCase(), name })),
            headerRow: true,
            totalsRow: false,
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: ORDERS.length + 1,
            colCount: 4,
            cells: [
              ...HEADERS.map((header, col) => literal(0, col, header)),
              ...ORDERS.flatMap((order, row) =>
                order.map((value, col) => literal(row + 1, col, value)),
              ),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 20,
        columns: columns(8),
        pivots: [pivot],
        cells: [],
      },
    ],
  };
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 900, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 400, configurable: true });
  document.body.appendChild(host);
  const grid = createGridFromSnapshot(host, snapshot, options);
  grids.push(grid);
  return grid;
}

const at = (row: number, col: number) => ({ sheet: "report", row, col });

/** The rows of the sheet Show Details added, as text, its header first. */
function details(grid: Grid): string[][] {
  const sheets = grid.store.getWorkbook().sheets;
  const sheet = sheets.find((candidate) => candidate.id !== "data" && candidate.id !== "report");
  const table = sheet?.tables?.[0];
  if (!sheet || !table) throw new Error("Show Details added no sheet with a table");
  const rows: string[][] = [];
  for (let row = table.range.start.row; row <= table.range.end.row; row++) {
    const cells: string[] = [];
    for (let col = table.range.start.col; col <= table.range.end.col; col++) {
      cells.push(grid.getCellText({ sheet: sheet.id, row, col }));
    }
    rows.push(cells);
  }
  return rows;
}

function labels(items: readonly ContextMenuItem[] | null): string[] {
  return (items ?? []).flatMap((item) => (item.label ? [item.label] : []));
}

describe("Show Details", () => {
  it("lists the source rows of a value on a new sheet left of the pivot, in one undo step", () => {
    const grid = mount();
    showPivotDetails(grid, at(2, 1));

    const sheets = grid.store.getWorkbook().sheets.map((sheet) => sheet.name);
    expect(sheets).toEqual(["Data", "Sheet3", "Report"]);
    expect(details(grid)).toEqual([
      HEADERS,
      ["East", "Retail", "Q1", "10"],
      ["East", "Retail", "Q1", "2"],
    ]);
    expect(grid.getActiveSheet()).not.toBe("report");
    grid.undo();
    expect(grid.store.getWorkbook().sheets).toHaveLength(2);
  });

  it("lists only the rows of shown items under a grand total, and nothing when the pivot turns details off", () => {
    const grid = mount(
      sales_pivot({ labelFilters: [{ field: REGION, op: "neq", value: "North" }] }),
    );
    showPivotDetails(grid, at(4, 3));
    expect(
      details(grid)
        .slice(1)
        .map((row) => row[0]),
    ).toEqual(["East", "West", "East", "East"]);

    const closed = mount(sales_pivot({ enableShowDetails: false }));
    showPivotDetails(closed, at(2, 1));
    expect(closed.store.getWorkbook().sheets).toHaveLength(2);
  });
});

describe("the PivotTable menu", () => {
  it("offers Excel's value commands on a value, and its field commands on a label, without the cell commands", () => {
    const grid = mount(sales_pivot({ rows: [REGION, SEGMENT] }));
    // A right-click selects its cell first.
    grid.setSelection({ kind: "cell", addr: at(2, 1) });
    const on_value = labels(pivotMenu(grid, at(2, 1)));
    expect(on_value).toContain('Remove "Sum of Amount"');
    expect(on_value).toContain("Summarize Values By");
    expect(on_value).toContain("Show Details");
    expect(on_value).toContain("Value Field Settings…");
    expect(on_value).not.toContain("Insert");
    expect(on_value).not.toContain("Delete");

    const on_label = labels(pivotMenu(grid, at(2, 0)));
    expect(on_label).toEqual(
      expect.arrayContaining(['Subtotal "Region"', 'Remove "Region"', "Field Settings…", "Move"]),
    );
  });

  it("on a phone opens the field list only from Show Field List, not when a pivot cell is selected", async () => {
    const real = globalThis.matchMedia;
    const phone = (query: string): MediaQueryList => ({
      matches: query.includes("max-width: 37.5em") || query.includes("pointer: coarse"),
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    });
    globalThis.matchMedia = phone;
    try {
      const grid = mount();
      await loadPanels(grid);
      const panel = (): HTMLElement | null => document.querySelector(".sheetwrite-panel-host");
      grid.setSelection({ kind: "cell", addr: at(2, 1) });
      expect(panel()?.hidden).toBe(true);

      const show = pivotMenu(grid, at(2, 1))?.find((item) => item.label === "Show Field List");
      show?.onClick?.(grid, at(2, 1));
      expect(panel()?.hidden).toBe(false);
    } finally {
      globalThis.matchMedia = real;
    }
  });
});

describe("the PivotTable Analyze tab", () => {
  it("shows Field List pressed only while the field list is open", async () => {
    const grid = mount(sales_pivot(), { config: { ribbon: true } });
    // The grid imports the ribbon lazily; awaiting the same module runs its mount first.
    await import("../src/ribbon/ribbon.js");
    await loadPanels(grid);
    const field_list = () =>
      document.querySelector<HTMLElement>('.sheetwrite-ribbon [aria-label="Field List"]');
    const panel = () => document.querySelector<HTMLElement>(".sheetwrite-panel-host");

    grid.setSelection({ kind: "cell", addr: at(2, 1) });
    // The ribbon refreshes its toggles in the microtask after a change.
    await Promise.resolve();
    [...document.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')]
      .find((tab) => tab.textContent === "PivotTable Analyze")
      ?.click();
    expect(panel()?.hidden).toBe(false);
    expect(field_list()?.getAttribute("aria-pressed")).toBe("true");

    field_list()?.click();
    await Promise.resolve();
    expect(panel()?.hidden).toBe(true);
    expect(field_list()?.getAttribute("aria-pressed")).toBe("false");
  });

  // Excel: https://support.microsoft.com/en-us/office/use-slicers-to-filter-data-249f966b-a9d5-4b0f-b31a-12651785d29d
  it("has Excel's Filter group, whose Filter Connections connects a slicer of the source in one undo step", async () => {
    const grid = mount(sales_pivot(), { config: { ribbon: true } });
    await import("../src/ribbon/ribbon.js");
    await loadPanels(grid);
    // A Region slicer of the same source that filters no PivotTable yet.
    grid.setSlicer({
      kind: "slicer",
      id: "region",
      name: "Region",
      anchor: { row: 12, col: 6, offsetX: 0, offsetY: 0, width: 180, height: 240 },
      pivots: [],
      field: REGION,
    });
    grid.setSelection({ kind: "cell", addr: at(2, 1) });
    await Promise.resolve();
    [...document.querySelectorAll<HTMLElement>('.sheetwrite-ribbon [role="tab"]')]
      .find((tab) => tab.textContent === "PivotTable Analyze")
      ?.click();
    const button = (label: string) =>
      document.querySelector<HTMLElement>(`.sheetwrite-ribbon [aria-label="${label}"]`);
    expect(["Insert Slicer", "Insert Timeline", "Filter Connections"].map(button)).not.toContain(
      null,
    );

    button("Filter Connections")?.click();
    await loadPanels(grid);
    await Promise.resolve();
    const panel = document.querySelector<HTMLElement>(".sheetwrite-panel-host");
    const box = [...(panel?.querySelectorAll<HTMLLabelElement>("label") ?? [])]
      .find((label) => label.textContent === "Region (Report)")
      ?.querySelector("input");
    if (!box) throw new Error("Filter Connections does not list the Region slicer");
    expect(box.checked).toBe(false);
    box.checked = true;
    panel?.querySelector("form")?.requestSubmit();
    const pivots = () => grid.getSlicers("report").find((slicer) => slicer.id === "region")?.pivots;
    expect(pivots()).toEqual(["sales"]);
    grid.undo();
    expect(pivots()).toEqual([]);
  });
});

describe("Sort and Group from the PivotTable menu", () => {
  /** Run the entry `path` of the menu at `row`, `col`: a submenu's label, then its row's. */
  const run = (grid: Grid, row: number, col: number, ...path: string[]): void => {
    let items: readonly ContextMenuItem[] = pivotMenu(grid, at(row, col)) ?? [];
    for (const [step, label] of path.entries()) {
      const item = items.find((candidate) => candidate.label === label);
      if (!item) throw new Error(`no ${label} in the menu`);
      if (step === path.length - 1) item.onClick?.(grid, at(row, col));
      else items = item.items ?? [];
    }
  };
  /** The row labels below the header, the grand total last. */
  const row_labels = (grid: Grid): unknown[] => {
    const result = grid.getPivotResult("report", "sales");
    if (result?.status !== "ok") throw new Error("no pivot output");
    return Array.from(
      { length: result.rows - result.headerRows },
      (_, index) => result.cells[(result.headerRows + index) * result.cols],
    );
  };

  // Excel: https://support.microsoft.com/en-us/office/sort-data-in-a-pivottable-or-pivotchart-e41f7107-b92d-44ef-861f-24430830450a
  it("sorts the row field by a value cell's column, largest first, in one undo step", () => {
    const grid = mount();
    expect(row_labels(grid)).toEqual(["East", "North", "West", "Grand Total"]);
    // Q2 holds East 5 and West 8: sorting by it puts West first.
    run(grid, 2, 2, "Sort", "Sort Largest to Smallest");
    expect(grid.getPivots("report")[0]?.sort).toEqual([
      { axis: "rows", field: REGION, descending: true, byValue: { value: 0, column: ["Q2"] } },
    ]);
    expect(row_labels(grid)[0]).toBe("West");
    grid.undo();
    expect(row_labels(grid)).toEqual(["East", "North", "West", "Grand Total"]);
  });

  // Excel: https://support.microsoft.com/en-us/office/group-or-ungroup-data-in-a-pivottable-c9d1ddd0-6580-47d1-82bc-c84a5a340725
  it("groups the selected text items into Group1 of Region2, and Ungroup takes it back", () => {
    const grid = mount(sales_pivot({ columns: [] }));
    // East and North, rows 1 and 2 of the output under its one header row.
    grid.setSelection({
      kind: "range",
      range: { sheet: "report", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
    });
    run(grid, 1, 0, "Group…");
    expect(grid.getPivots("report")[0]?.groups).toEqual([
      { field: REGION, name: "Region2", items: [{ name: "Group1", items: ["East", "North"] }] },
    ]);
    expect(row_labels(grid)).toEqual(["Group1", "East", "North", "West", "West", "Grand Total"]);

    run(grid, 1, 0, "Ungroup…");
    expect(grid.getPivots("report")[0]?.groups).toBeUndefined();
    expect(row_labels(grid)).toEqual(["East", "North", "West", "Grand Total"]);
  });
});

describe("typing over a pivot", () => {
  it("names a value field from its caption, and refuses a source field's name", () => {
    const grid = mount();
    editPivotCell(grid, at(0, 0), "Revenue");
    expect(grid.getPivots("report")[0]?.values[0]?.name).toBe("Revenue");
    editPivotCell(grid, at(0, 0), "amount");
    expect(grid.getPivots("report")[0]?.values[0]?.name).toBe("Revenue");
  });

  it("names an item from its label, and gives it its value back for empty text", () => {
    const grid = mount();
    editPivotCell(grid, at(2, 0), "Eastern");
    expect(grid.getPivots("report")[0]?.itemNames).toEqual([
      { field: REGION, item: "East", name: "Eastern" },
    ]);
    expect(grid.getCellText(at(2, 0))).toBe("Eastern");

    editPivotCell(grid, at(2, 0), "");
    expect(grid.getPivots("report")[0]?.itemNames).toBeUndefined();
    expect(grid.getCellText(at(2, 0))).toBe("East");

    editPivotCell(grid, at(1, 0), "Regions");
    expect(grid.getPivots("report")[0]?.rowHeaderCaption).toBe("Regions");
    expect(grid.getCellText(at(1, 0))).toBe("Regions");
  });
});

describe("moving an item by typing", () => {
  it("moves the item whose name is typed over a label there, in one undo step, and keeps that order", () => {
    const grid = mount();
    const regions = () => [2, 3, 4].map((row) => grid.getCellText(at(row, 0)));
    expect(regions()).toEqual(["East", "North", "West"]);

    editPivotCell(grid, at(2, 0), "west");
    expect(regions()).toEqual(["West", "East", "North"]);
    expect(grid.getPivots("report")[0]?.fields).toEqual([
      { field: REGION, itemOrder: ["West", "East", "North"] },
    ]);
    // Moving down: East takes North's place, and North moves up.
    editPivotCell(grid, at(4, 0), "East");
    expect(regions()).toEqual(["West", "North", "East"]);
    grid.undo();
    expect(regions()).toEqual(["West", "East", "North"]);
  });
});

/** Waits for the grid's dialog titled `title` to open. */
async function dialog_titled(title: string): Promise<HTMLDialogElement> {
  for (let attempt = 0; attempt < 100; attempt++) {
    const dialog = [...document.querySelectorAll("dialog")].find((candidate) =>
      candidate.textContent?.includes(title),
    );
    if (dialog?.open) return dialog;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(`no ${title} dialog`);
}

describe("Show Detail", () => {
  it("asks which field to show under an item of the innermost field, and shows it under that item only", async () => {
    const grid = mount();
    pivotCellDoubleClick(grid, at(2, 0));
    const dialog = await dialog_titled("Show Detail");
    expect(dialog.textContent).toContain(
      "Choose the field containing the detail you want to show:",
    );
    const options = [...dialog.querySelectorAll<HTMLElement>("[role=option]")];
    expect(options.map((option) => option.textContent)).toEqual(["Segment", "Amount"]);
    options[0]?.click();
    [...dialog.querySelectorAll("button")].find((button) => button.textContent === "OK")?.click();

    await new Promise((resolve) => setTimeout(resolve, 0));
    const pivot = grid.getPivots("report")[0];
    expect(pivot?.rows).toEqual([REGION, SEGMENT]);
    expect(pivot?.collapsed).toEqual([{ field: REGION, items: ["East"], all: true }]);
    expect([2, 3, 4, 5].map((row) => grid.getCellText(at(row, 0)))).toEqual([
      "East",
      "Online",
      "Retail",
      "North",
    ]);
  });

  it("is Expand on an innermost item's menu", () => {
    const grid = mount();
    const expand = submenu(grid, 2, 0).find((item) => item.label === "Expand");
    expect(expand?.disabled).toBe(false);
  });
});

/** Sales by region and segment down, compact: East, Online, Retail, North, Retail, West, Online. */
const by_segment = (changes: Partial<PivotDefinition> = {}) =>
  sales_pivot({ rows: [REGION, SEGMENT], ...changes });

function submenu(grid: Grid, row: number, col: number): readonly ContextMenuItem[] {
  return (
    pivotMenu(grid, at(row, col))?.find((item) => item.label === "Expand/Collapse")?.items ?? []
  );
}

describe("Expand/Collapse", () => {
  it("offers Excel's rows on an outer item, and collapses and expands it in one undo step each", () => {
    const grid = mount(by_segment());
    const rows = submenu(grid, 2, 0);
    expect(labels(rows)).toEqual([
      "Expand",
      "Collapse",
      "Expand Entire Field",
      "Collapse Entire Field",
    ]);
    expect(rows.find((item) => item.label === "Expand")?.disabled).toBe(true);

    rows.find((item) => item.label === "Collapse")?.onClick?.(grid, at(2, 0));
    expect(grid.getPivots("report")[0]?.collapsed).toEqual([{ field: REGION, items: ["East"] }]);
    expect(grid.getCellText(at(3, 0))).toBe("North");
    expect(grid.getCellText(at(2, 3))).toBe("17");

    // A double-click on the collapsed item's label expands it again.
    pivotCellDoubleClick(grid, at(2, 0));
    expect(grid.getPivots("report")[0]?.collapsed).toBeUndefined();
    expect(grid.getCellText(at(3, 0))).toBe("Online");
    grid.undo();
    expect(grid.getCellText(at(3, 0))).toBe("North");
  });

  it("collapses an entire field, and from an inner item collapses to its outer field", () => {
    const grid = mount(by_segment());
    const inner = submenu(grid, 3, 0);
    expect(labels(inner)).toContain('Collapse to "Region"');
    expect(inner.find((item) => item.label === "Collapse")?.disabled).toBe(true);
    inner.find((item) => item.label === 'Collapse to "Region"')?.onClick?.(grid, at(3, 0));
    expect(grid.getPivots("report")[0]?.collapsed).toEqual([{ field: REGION, all: true }]);
    expect([2, 3, 4, 5].map((row) => grid.getCellText(at(row, 0)))).toEqual([
      "East",
      "North",
      "West",
      "Grand Total",
    ]);

    submenu(grid, 3, 0)
      .find((item) => item.label === "Expand Entire Field")
      ?.onClick?.(grid, at(3, 0));
    expect(grid.getPivots("report")[0]?.collapsed).toBeUndefined();
  });

  it("draws a +/- button on each outer item, which toggles it, unless the pivot hides them", () => {
    const grid = mount(by_segment());
    const buttons = () =>
      storeEngine(grid.store)?.pivotExpandButtons("report", { start: 0, end: 20 }) ?? [];
    expect(buttons().map(({ row, col, collapsed }) => [row, col, collapsed])).toEqual([
      [2, 0, false],
      [5, 0, false],
      [7, 0, false],
    ]);
    togglePivotItemAt(grid, at(5, 0));
    expect(grid.getPivots("report")[0]?.collapsed).toEqual([{ field: REGION, items: ["North"] }]);
    expect(buttons().find((button) => button.row === 5)?.collapsed).toBe(true);

    const hidden = mount(by_segment({ showExpandButtons: false }));
    expect(storeEngine(hidden.store)?.pivotExpandButtons("report", { start: 0, end: 20 })).toEqual(
      [],
    );
  });

  it("lists a collapsed item's rows under it in Show Details", () => {
    const grid = mount(by_segment({ collapsed: [{ field: REGION, items: ["East"] }] }));
    showPivotDetails(grid, at(2, 1));
    expect(details(grid).slice(1)).toEqual([
      ["East", "Retail", "Q1", "10"],
      ["East", "Retail", "Q1", "2"],
    ]);
  });
});

describe("report layouts", () => {
  it("reads tabular rows, subtotals at the bottom and report filter rows alike", () => {
    const grid = mount(
      by_segment({
        layout: "tabular",
        subtotals: "bottom",
        filters: [{ field: QUARTER, values: ["Q1", "Q2"] }],
        columns: [],
      }),
    );
    const formulas = Array.from({ length: 14 }, (_, row) =>
      pivotDataFormula(grid, at(row, 2), "report"),
    ).filter((formula) => formula !== null);
    expect(formulas).toContain('GETPIVOTDATA("Amount",$A$1,"Region","East","Segment","Online")');
    expect(formulas).toContain('GETPIVOTDATA("Amount",$A$1,"Region","East")');
    expect(formulas).toContain('GETPIVOTDATA("Amount",$A$1)');
  });
});

describe("Generate GetPivotData", () => {
  it("writes the GETPIVOTDATA call of a value, which returns that value", () => {
    const grid = mount();
    const formula = pivotDataFormula(grid, at(2, 1), "report");
    expect(formula).toBe('GETPIVOTDATA("Amount",$A$1,"Region","East","Quarter","Q1")');
    expect(pivotDataFormula(grid, at(5, 3), "data")).toBe('GETPIVOTDATA("Amount",Report!$A$1)');
    expect(pivotDataFormula(grid, at(2, 0), "report")).toBeNull();

    grid.applyTransaction({
      patches: [{ op: "set", addr: at(10, 0), value: { kind: "formula", src: `=${formula}` } }],
    });
    expect(grid.getCellText(at(10, 0))).toBe("12");
  });
});
