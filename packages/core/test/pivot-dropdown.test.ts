import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import type { AutoFilterHost } from "../src/autofilter-actions.js";
import { DEFAULT_THEME } from "../src/grid.js";
import {
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type WorkbookSnapshot,
} from "../src/index.js";
import { openPivotDropdown } from "../src/pivot-dropdown.js";
import { installCanvasTestStubs } from "../src/testing.js";

// What a pivot field dropdown's choices write to the definition. The rule
// that one field takes one filter, as in Excel, needs no computed output, so
// the default engine runs it; `pivot-dropdown.full-engine.ts` covers the
// header buttons and the filtered output.

beforeAll(async () => {
  await initSheetwrite();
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

const literal = (row: number, col: number, value: string | number) => ({
  rowOffset: row,
  colOffset: col,
  value: { kind: "literal" as const, value },
});

/** Sales by region, its Region field filtered by a list, a label, a date and a value filter. */
const PIVOT: PivotDefinition = {
  id: "sales",
  name: "Sales",
  source: { table: "orders" },
  anchor: { row: 0, col: 0 },
  rows: [REGION],
  columns: [],
  values: [{ field: 1, aggregation: "SUM" }],
  filters: [{ field: REGION, values: ["East", "West"] }],
  labelFilters: [{ field: REGION, op: "contains", value: "st" }],
  dateFilters: [{ field: REGION, start: 45_658, end: 45_688 }],
  valueFilters: [{ field: REGION, valueField: 0, top: "top", count: 1, by: "items" }],
};

function mount(): { grid: Grid; host: AutoFilterHost } {
  const rows: (readonly [string, number])[] = [
    ["East", 3],
    ["West", 5],
    ["North", 2],
  ];
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 10,
        columns: ["Region", "Amount"].map((header, index) => ({
          key: `c${index}`,
          header,
          width: 80,
          type: "text" as const,
        })),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: rows.length, col: 1 } },
            columns: [
              { id: "region", name: "Region" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: rows.length + 1,
            colCount: 2,
            cells: [
              literal(0, 0, "Region"),
              literal(0, 1, "Amount"),
              ...rows.flatMap(([region, amount], row) => [
                literal(row + 1, 0, region),
                literal(row + 1, 1, amount),
              ]),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 10,
        columns: [{ key: "a", header: "A", width: 80, type: "text" as const }],
        pivots: [PIVOT],
        cells: [],
      },
    ],
  };
  const element = document.body.appendChild(document.createElement("div"));
  const grid = createGridFromSnapshot(element, snapshot);
  grids.push(grid);
  const host: AutoFilterHost = {
    grid,
    host: element,
    theme: DEFAULT_THEME,
    icons: () => undefined,
    sheet: () => {
      const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === "report");
      if (!sheet) throw new Error("the report sheet is missing");
      return sheet;
    },
    anchor: () => ({ left: 0, top: 0, bottom: 20 }),
    adopt: () => {},
    alert: (_title, message) => {
      throw new Error(message);
    },
    setColumnFilter: () => {
      throw new Error("a pivot dropdown filters through the grid");
    },
  };
  return { grid, host };
}

/** Open the Row Labels dropdown of the pivot, as its button does. */
function open(host: AutoFilterHost): HTMLElement {
  openPivotDropdown(host, {
    pivot: "sales",
    row: 0,
    col: 0,
    axis: "rows",
    fields: [REGION],
    filtered: true,
  });
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!dialog) throw new Error("the dropdown did not open");
  return dialog;
}

const named = (dialog: HTMLElement, name: string): HTMLElement => {
  const found = [...dialog.querySelectorAll<HTMLElement>("button, [role='menuitem']")].find(
    (element) => element.textContent?.trim() === name,
  );
  if (!found) throw new Error(`the dropdown has no ${name}`);
  return found;
};

const filters_of = (grid: Grid) => {
  const pivot = grid.getPivots("report")[0];
  return [pivot?.filters, pivot?.labelFilters, pivot?.dateFilters, pivot?.valueFilters];
};

describe("a pivot field dropdown's filter choices", () => {
  it("clears the field's list, label, date and value filter in one undo step", () => {
    const { grid, host } = mount();
    named(open(host), 'Clear Filter From "Region"').click();
    expect(filters_of(grid)).toEqual([[], [], [], []]);
    grid.undo();
    expect(filters_of(grid)).toEqual([
      PIVOT.filters,
      PIVOT.labelFilters,
      PIVOT.dateFilters,
      PIVOT.valueFilters,
    ]);
  });

  it("replaces the field's other filters with a label filter, as Excel keeps one per field", () => {
    const { grid, host } = mount();
    const dialog = open(host);
    named(dialog, "Label Filters").click();
    named(dialog, "Begins With…").click();
    const value = dialog.querySelector<HTMLInputElement>('input[aria-label="Value"]');
    if (!value) throw new Error("the Label Filter dialog has no value");
    value.value = "N";
    dialog.querySelector("form")?.requestSubmit();
    expect(filters_of(grid)).toEqual([
      [],
      [{ field: REGION, op: "beginsWith", value: "N" }],
      [],
      [],
    ]);
  });

  it("takes the Label Filter condition chosen in its dropdown", () => {
    const { grid, host } = mount();
    const dialog = open(host);
    named(dialog, "Label Filters").click();
    named(dialog, "Begins With…").click();
    const condition = dialog.querySelector<HTMLButtonElement>(
      '[role="combobox"][aria-label="Condition"]',
    );
    const value = dialog.querySelector<HTMLInputElement>('input[aria-label="Value"]');
    if (!condition || !value) throw new Error("the Label Filter dialog has no condition or value");
    condition.focus();
    // Typing "e" opens the list on the next option that starts with it, and Enter chooses it.
    for (const key of ["e", "Enter"]) {
      condition.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
      );
    }
    expect(condition.value).toBe("endsWith");
    expect(condition.textContent).toBe("ends with");
    value.value = "st";
    dialog.querySelector("form")?.requestSubmit();
    expect(filters_of(grid)).toEqual([
      [],
      [{ field: REGION, op: "endsWith", value: "st" }],
      [],
      [],
    ]);
  });
});
