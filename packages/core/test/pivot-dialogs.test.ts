import { afterEach, describe, expect, it } from "bun:test";

import { registerDialogHost } from "../src/grid-dialogs.js";
import { DEFAULT_THEME } from "../src/grid.js";
import {
  openFieldSettings,
  openPivotOptions,
  openValueFieldSettings,
} from "../src/panels/pivot-dialogs.js";
import type { Grid } from "../src/types/grid.js";
import type { PivotDefinition } from "../src/types/pivot.js";
import type { ApplyTransactionResult } from "../src/types/transaction.js";

const pivot = (id: string, name: string): PivotDefinition => ({
  id,
  name,
  source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 9, col: 2 } } },
  anchor: { row: 2, col: 6 + Number(id.slice(1)) * 4 },
  rows: [0],
  columns: [],
  values: [{ field: 2, aggregation: "SUM" }],
});

/**
 * A grid as the dialogs read it: two pivots on `report`, the source fields'
 * names, and a `setPivot` that records each commit. No engine, so nothing
 * autofits.
 */
function grid_with_pivots() {
  const commits: PivotDefinition[] = [];
  const pivots = [pivot("p1", "Sales"), pivot("p2", "Costs")];
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = {
    getPivots: () => pivots,
    getPivotFields: () =>
      ["Region", "Month", "Revenue"].map((header, index) => ({ index, header })),
    getPivotResult: () => null,
    getActiveSheet: () => "report",
    setPivot: (next: PivotDefinition): ApplyTransactionResult => {
      commits.push(next);
      return { status: "applied" } as ApplyTransactionResult;
    },
    store: {
      getWorkbook: () => ({
        sheets: [
          { id: "data", name: "Data" },
          { id: "report", name: "Report", pivots },
        ],
      }),
      // The source's Region column: East on odd rows, West on even ones.
      getCell: ({ row, col }: { row: number; col: number }) => ({
        resolved: col === 0 ? (row % 2 === 1 ? "East" : "West") : row,
        style: {},
      }),
    },
  } as unknown as Grid;
  registerDialogHost(
    grid,
    {
      host,
      theme: () => DEFAULT_THEME,
      returnFocus: () => {},
      adopt: () => {},
      icons: () => undefined,
    },
    () => {},
  );
  return { grid, host, commits };
}

const dialog_of = (host: HTMLElement): HTMLDialogElement => {
  const dialog = host.querySelector<HTMLDialogElement>("dialog");
  if (dialog === null) throw new Error("no dialog opened");
  return dialog;
};
const button = (dialog: HTMLElement, label: string): HTMLButtonElement => {
  const found = [...dialog.querySelectorAll("button")].find((b) => b.textContent === label);
  if (found === undefined) throw new Error(`no ${label} button`);
  return found;
};
const text_box = (dialog: HTMLElement, label: string): HTMLInputElement => {
  const field = [...dialog.querySelectorAll("label")].find((candidate) =>
    candidate.textContent?.startsWith(label),
  );
  const input = field?.querySelector("input");
  if (!input) throw new Error(`no ${label} box`);
  return input;
};
const checkbox = (dialog: HTMLElement, label: string): HTMLInputElement => text_box(dialog, label);
const status = (dialog: HTMLElement): string =>
  dialog.querySelector(".sheetwrite-dialog-error")?.textContent ?? "";

afterEach(() => {
  document.body.replaceChildren();
});

describe("PivotTable Options", () => {
  it("refuses the name of another pivot on the sheet, then commits the name and options in one change", async () => {
    const { grid, host, commits } = grid_with_pivots();
    const done = openPivotOptions(grid, "report", "p1");
    const dialog = dialog_of(host);
    const name = text_box(dialog, "PivotTable Name");

    name.value = "costs";
    button(dialog, "OK").click();
    expect(status(dialog)).toBe(
      "A PivotTable report with that name already exists on the destination sheet.",
    );
    expect(dialog.open).toBe(true);

    name.value = "Sales by region";
    checkbox(dialog, "Show grand totals for rows").click();
    checkbox(dialog, "Autofit column widths on update").click();
    button(dialog, "OK").click();
    await done;

    expect(commits).toHaveLength(1);
    expect(commits[0]).toMatchObject({
      id: "p1",
      name: "Sales by region",
      columnTotals: false,
      rowTotals: true,
      autofitColumns: false,
      preserveFormatting: true,
    });
  });
});

describe("Value Field Settings", () => {
  it("refuses a source field's name as the custom name, and Cancel changes nothing", async () => {
    const { grid, host, commits } = grid_with_pivots();
    const done = openValueFieldSettings(grid, "report", "p1", 0);
    const dialog = dialog_of(host);
    const name = text_box(dialog, "Custom Name");
    expect(name.value).toBe("Sum of Revenue");

    name.value = "region";
    button(dialog, "OK").click();
    expect(status(dialog)).toBe("PivotTable field name already exists.");

    button(dialog, "Cancel").click();
    await done;
    expect(commits).toEqual([]);
  });

  it("renames the value field with Summarize Values By, and commits the function", async () => {
    const { grid, host, commits } = grid_with_pivots();
    const done = openValueFieldSettings(grid, "report", "p1", 0);
    const dialog = dialog_of(host);
    const average = dialog.querySelector<HTMLElement>('[role="option"][data-value="AVERAGE"]');
    if (average === null) throw new Error("no Average option");
    average.click();
    expect(text_box(dialog, "Custom Name").value).toBe("Average of Revenue");

    button(dialog, "OK").click();
    await done;
    expect(commits.map((next) => next.values)).toEqual([[{ field: 2, aggregation: "AVERAGE" }]]);
  });

  it("shows values as % Of a base item, read from the source only once a calculation needs one", async () => {
    const { grid, host, commits } = grid_with_pivots();
    const done = openValueFieldSettings(grid, "report", "p1", 0);
    const dialog = dialog_of(host);
    const control = (label: string): HTMLButtonElement => {
      const field = [...dialog.querySelectorAll("label")].find((candidate) =>
        candidate.textContent?.startsWith(label),
      );
      const found = field?.querySelector("button");
      if (!found) throw new Error(`no ${label} list`);
      return found;
    };
    const base_item = control("Base item");
    expect(base_item.disabled).toBe(true);

    const calculation = control("Show values as");
    calculation.value = "percentOf";
    calculation.dispatchEvent(new Event("change", { bubbles: true }));
    expect(base_item.disabled).toBe(false);
    base_item.value = "item-1";

    button(dialog, "OK").click();
    await done;
    expect(commits.map((next) => next.values[0])).toEqual([
      {
        field: 2,
        aggregation: "SUM",
        showValuesAs: { calculation: "percentOf", baseField: 0, baseItem: { item: "West" } },
      },
    ]);
  });
});

describe("Field Settings", () => {
  it("refuses another source field's name, then commits the field's name, form and labels", async () => {
    const { grid, host, commits } = grid_with_pivots();
    const done = openFieldSettings(grid, "report", "p1", 0);
    const dialog = dialog_of(host);
    const name = text_box(dialog, "Custom Name");
    expect(name.value).toBe("Region");

    name.value = "month";
    button(dialog, "OK").click();
    expect(status(dialog)).toBe("PivotTable field name already exists.");

    name.value = "Area";
    checkbox(dialog, "Show item labels in tabular form").click();
    checkbox(dialog, "Repeat item labels").click();
    button(dialog, "OK").click();
    await done;
    expect(commits.map((next) => next.fields)).toEqual([
      [
        {
          field: 0,
          name: "Area",
          subtotals: "automatic",
          layout: "tabular",
          subtotalsAtTop: true,
          repeatLabels: true,
          blankRowAfter: false,
          pageBreakAfter: false,
        },
      ],
    ]);
  });
});
