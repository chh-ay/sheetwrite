import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellScalar, WorkbookSnapshot } from "../src/types.js";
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

/** A grid with a header row and two data rows in A1:B3, and the ribbon. */
function mount(): { grid: GridImpl; host: HTMLElement; store: SheetwriteStore } {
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

  it("makes the current region a table with headers, and refuses one that overlaps it", async () => {
    const { grid, host, store } = mount();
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
    // One step: Undo removes the table.
    grid.undo();
    expect(store.getWorkbook().sheets[0]?.tables ?? []).toEqual([]);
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
