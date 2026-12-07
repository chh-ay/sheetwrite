// Excel's PivotTable field buttons and their dropdowns read the header the
// engine computes.
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { pivotsAddon } from "../src/pivots.js";
import { installCanvasTestStubs } from "../src/testing.js";

const DROPDOWN_MODULE = "../src/pivot-dropdown.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [pivotsAddon()] });
});

const request_frame = globalThis.requestAnimationFrame;
let restore: () => void;
const grids: Grid[] = [];
beforeEach(() => {
  restore = installCanvasTestStubs();
  // Paint at once, so the test reads the buttons the next frame shows.
  globalThis.requestAnimationFrame = (callback: FrameRequestCallback): number => {
    callback(0);
    return 0;
  };
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  globalThis.requestAnimationFrame = request_frame;
  restore();
});

/** Source fields of the Orders table. */
const REGION = 0;
const SEGMENT = 1;
const QUARTER = 2;
const AMOUNT = 3;

const ORDERS: readonly (readonly [string, string, string, number])[] = [
  ["East", "Retail", "Q1", 10],
  ["West", "Online", "Q2", 8],
  ["North", "Retail", "Q1", 6],
  ["East", "Online", "Q2", 5],
];

/** Sales by region down and quarter across, on Report at A1. */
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

function mount(pivot: PivotDefinition = sales_pivot()): { grid: Grid; host: HTMLElement } {
  const columns = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 100,
      type: "text" as const,
    }));
  const headers = ["Region", "Segment", "Quarter", "Amount"];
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
            columns: headers.map((name) => ({ id: name.toLowerCase(), name })),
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
              ...headers.map((header, col) => literal(0, col, header)),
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
  const grid = createGridFromSnapshot(host, snapshot);
  grids.push(grid);
  return { grid, host };
}

/** The pivot's output cell at `row`, `col` of its result. */
function output(grid: Grid, row: number, col: number): unknown {
  const result = grid.getPivotResult("report", "sales");
  if (result?.status !== "ok") throw new Error(`the pivot shows ${result?.status}`);
  return result.cells[row * result.cols + col];
}

/** The row labels below the pivot's header, the grand total last. */
function row_labels(grid: Grid): unknown[] {
  const result = grid.getPivotResult("report", "sales");
  if (result?.status !== "ok") throw new Error(`the pivot shows ${result?.status}`);
  return Array.from(
    { length: result.rows - result.headerRows },
    (_, index) => result.cells[(result.headerRows + index) * result.cols],
  );
}

/** The field buttons the grid paints in the pivot's header. */
function buttons(host: HTMLElement): HTMLElement[] {
  return [...host.querySelectorAll<HTMLElement>(".sheetwrite-autofilter-button[data-pivot]")];
}

/** Select the header cell at `row`, `col`, press Alt+Down as Excel's keyboard does, and return the dropdown. */
async function open(grid: Grid, host: HTMLElement, row: number, col: number): Promise<HTMLElement> {
  grid.setSelection({ kind: "cell", addr: { sheet: "report", row, col } });
  host.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: "ArrowDown",
      altKey: true,
      bubbles: true,
      cancelable: true,
    }),
  );
  // The grid imports the dropdown lazily; awaiting the same module runs its callback first.
  for (let tick = 0; tick < 10 && !document.querySelector('[role="dialog"]'); tick++) {
    await import(DROPDOWN_MODULE);
    await Promise.resolve();
  }
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!dialog) throw new Error("the dropdown did not open");
  return dialog;
}

/** The dropdown's command or menu entry named `name`. */
function command(dialog: HTMLElement, name: string): HTMLElement {
  const found = [...dialog.querySelectorAll<HTMLElement>("button, [role='menuitem']")].find(
    (element) => element.textContent?.trim() === name,
  );
  if (!found) throw new Error(`the dropdown has no ${name}`);
  return found;
}

describe("PivotTable field buttons in the header", () => {
  it("shows Excel's Row Labels and Column Labels buttons in a compact pivot, and one per field in a tabular one", () => {
    const { grid, host } = mount();
    // A selection change repaints the overlay over the computed output.
    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 5, col: 6 } });
    expect([output(grid, 0, 0), output(grid, 0, 1), output(grid, 1, 0)]).toEqual([
      "Sum of Amount",
      "Column Labels",
      "Row Labels",
    ]);
    expect(buttons(host)).toHaveLength(2);

    grid.setPivot(sales_pivot({ rows: [REGION, SEGMENT], layout: "tabular" }), "report");
    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 6, col: 6 } });
    expect([output(grid, 1, 0), output(grid, 1, 1), output(grid, 0, 2)]).toEqual([
      "Region",
      "Segment",
      "Quarter",
    ]);
    expect(buttons(host)).toHaveLength(3);
  });

  it("keeps the items left checked, in one undo step, and sorts Z to A", async () => {
    const { grid, host } = mount();
    const dialog = await open(grid, host, 1, 0);
    expect(dialog.getAttribute("aria-label")).toBe("Filter Region");
    const north = [...dialog.querySelectorAll<HTMLElement>('[role="option"]')].find((option) =>
      option.textContent?.includes("North"),
    );
    north?.click();
    dialog.querySelector<HTMLElement>(".sheetwrite-autofilter-ok")?.click();

    expect(grid.getPivots("report")[0]?.filters).toEqual([
      { field: REGION, values: ["East", "West"] },
    ]);
    expect(row_labels(grid)).toEqual(["East", "West", "Grand Total"]);
    expect(host.querySelector('[data-pivot][data-filtered="true"]')).not.toBeNull();
    grid.undo();
    expect(row_labels(grid)).toEqual(["East", "North", "West", "Grand Total"]);

    command(await open(grid, host, 1, 0), "Sort Z to A").click();
    expect(row_labels(grid)).toEqual(["West", "North", "East", "Grand Total"]);
  });

  it("applies a Label Filter from the dropdown's dialog", async () => {
    const { grid, host } = mount();
    const dialog = await open(grid, host, 1, 0);
    command(dialog, "Label Filters").click();
    command(dialog, "Begins With…").click();
    const value = dialog.querySelector<HTMLInputElement>('input[aria-label="Value"]');
    if (!value) throw new Error("the Label Filter dialog has no value");
    value.value = "e";
    dialog.querySelector("form")?.requestSubmit();

    expect(grid.getPivots("report")[0]?.labelFilters).toEqual([
      { field: REGION, op: "beginsWith", value: "e" },
    ]);
    expect(row_labels(grid)).toEqual(["East", "Grand Total"]);
  });

  // Excel: https://support.microsoft.com/en-us/office/filter-data-in-a-pivottable-cc1ed287-3a97-4e95-b377-ddfafe79fa8f
  it("shows a report filter above the pivot, whose dropdown keeps its field in the Filters area", async () => {
    const { grid, host } = mount(
      sales_pivot({ filters: [{ field: SEGMENT, values: ["Retail", "Online"] }] }),
    );
    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 8, col: 6 } });
    expect([output(grid, 0, 0), output(grid, 0, 1), output(grid, 1, 0)]).toEqual([
      "Segment",
      "(All)",
      null,
    ]);
    expect(buttons(host)).toHaveLength(3);
    // At "(All)" the report filter's button is a plain dropdown, as Excel draws it;
    // the row and column fields have no filters.
    const filtered = (): number =>
      buttons(host).filter((button) => button.dataset.filtered === "true").length;
    expect(filtered()).toBe(0);

    const dialog = await open(grid, host, 0, 1);
    expect(dialog.getAttribute("aria-label")).toBe("Filter Segment");
    [...dialog.querySelectorAll<HTMLElement>('[role="option"]')]
      .find((option) => option.textContent?.includes("Online"))
      ?.click();
    dialog.querySelector<HTMLElement>(".sheetwrite-autofilter-ok")?.click();
    expect(grid.getPivots("report")[0]?.filters).toEqual([{ field: SEGMENT, values: ["Retail"] }]);
    expect(output(grid, 0, 1)).toBe("Retail");
    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 8, col: 6 } });
    expect(filtered()).toBe(1);

    // Checking every item again keeps the field in the Filters area.
    const again = await open(grid, host, 0, 1);
    [...again.querySelectorAll<HTMLElement>('[role="option"]')]
      .find((option) => option.textContent?.includes("Online"))
      ?.click();
    again.querySelector<HTMLElement>(".sheetwrite-autofilter-ok")?.click();
    expect(grid.getPivots("report")[0]?.filters?.[0]?.field).toBe(SEGMENT);
    expect(output(grid, 0, 1)).toBe("(All)");
    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 8, col: 5 } });
    expect(filtered()).toBe(0);
  });

  // Excel: https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80
  it("lays out outline form with one button per field, and a field's Subtotals › None", () => {
    const { grid, host } = mount(
      sales_pivot({
        rows: [REGION, SEGMENT],
        layout: "outline",
        fields: [{ field: REGION, subtotals: "none" }],
      }),
    );
    grid.setSelection({ kind: "cell", addr: { sheet: "report", row: 9, col: 6 } });
    expect([output(grid, 1, 0), output(grid, 1, 1), output(grid, 0, 2)]).toEqual([
      "Region",
      "Segment",
      "Quarter",
    ]);
    expect(buttons(host)).toHaveLength(3);
    // East's own row holds no subtotal; its segments follow in the next column.
    expect([output(grid, 2, 0), output(grid, 2, 1), output(grid, 2, 2)]).toEqual([
      "East",
      null,
      null,
    ]);
    expect([output(grid, 3, 0), output(grid, 3, 1), output(grid, 3, 3)]).toEqual([
      null,
      "Online",
      5,
    ]);
  });
});
