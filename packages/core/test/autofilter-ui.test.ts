import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { dateToSerial } from "../src/date-serial.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellScalar, WorkbookSnapshot } from "../src/types.js";
import { eventually } from "./fixtures.js";

const ACTIONS_MODULE = "../src/autofilter-actions.js";
let restore_stubs: () => void;
const disposers: (() => void)[] = [];

beforeAll(async () => {
  await initSheetwrite();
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
  ["Item", "Qty"],
  ["apple", 3],
  ["banana", 12],
  ["fig", 7],
];

/**
 * A grid of `rows` on sheet s1. `formats` gives the number format of column
 * A's cell in each row, on the cell, as XLSX import puts it.
 */
function mount(
  rows: readonly (readonly CellScalar[])[] = ROWS,
  formats: readonly (string | undefined)[] = [],
): { grid: GridImpl; host: HTMLElement; store: SheetwriteStore } {
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Orders",
        order: 0,
        rowCount: Math.max(10, rows.length),
        columns: [
          { key: "item", header: "A", width: 100, type: "text" },
          { key: "qty", header: "B", width: 100, type: "number" },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: rows.length,
            colCount: 2,
            cells: rows.flatMap((row, row_offset) =>
              row.map((value, col_offset) => {
                const number_format = col_offset === 0 ? formats[row_offset] : undefined;
                return {
                  rowOffset: row_offset,
                  colOffset: col_offset,
                  value: { kind: "literal" as const, value },
                  ...(number_format ? { style: { numberFormat: number_format } } : {}),
                };
              }),
            ),
          },
        ],
      },
    ],
  };
  const store = SheetwriteStore.fromSnapshot(snapshot);
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 640, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 320, configurable: true });
  document.body.appendChild(host);
  const grid = new GridImpl(host, { workbook: store.getWorkbook() }, store);
  disposers.push(
    () => store.dispose(),
    () => grid.destroy(),
  );
  return { grid, host, store };
}

/** The newest notice. */
const notice = () => [...document.querySelectorAll<HTMLElement>(".sheetwrite-notice")].at(-1);
/** The newest notice's words and its button's, as a user reads them. */
const notice_text = () => {
  const card = notice();
  if (card === undefined) return undefined;
  const parts = [".sheetwrite-notice-message", ".sheetwrite-notice-action"].map(
    (selector) => card.querySelector(selector)?.textContent,
  );
  return parts.filter((part) => part !== undefined).join(" ");
};

const press = (target: HTMLElement, key: string, init: KeyboardEventInit = {}) =>
  target.dispatchEvent(
    new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }),
  );

/** The grid imports the AutoFilter dropdown lazily; awaiting the same module runs its callback first. */
async function loaded(): Promise<void> {
  await import(ACTIONS_MODULE);
  await Promise.resolve();
}

async function dropdown(): Promise<HTMLElement> {
  await loaded();
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!dialog) throw new Error("the dropdown did not open");
  return dialog;
}

/**
 * A browser clipboard whose rich format carries a cut's token, as a browser's
 * does. Returns a reader of its plain text.
 */
function stub_clipboard(): () => Promise<string | undefined> {
  class ClipItem {
    readonly types: string[];
    constructor(private readonly entries: Record<string, Blob>) {
      this.types = Object.keys(entries);
    }
    getType(type: string): Promise<Blob> {
      const blob = this.entries[type];
      return blob ? Promise.resolve(blob) : Promise.reject(new Error(`No ${type}`));
    }
  }
  let items: ClipItem[] = [];
  Object.defineProperty(globalThis, "ClipboardItem", { configurable: true, value: ClipItem });
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      write: (written: ClipItem[]) => {
        items = written;
        return Promise.resolve();
      },
      read: () => Promise.resolve(items),
    },
  });
  return async () => (await items[0]?.getType("text/plain"))?.text();
}

/** A browser clipboard of plain `text` only. */
function text_clipboard(text: string): void {
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { read: () => Promise.resolve([]), readText: () => Promise.resolve(text) },
  });
}

describe("AutoFilter in the grid", () => {
  it("turns on with Ctrl+Shift+L, opens a header's dropdown with Alt+Down right after it, keeps the header selected after filtering, and turns off", async () => {
    const { grid, host, store } = mount();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
    // Ctrl+Shift+L acts at once and ArrowUp reaches B1; Alt+Down loads the dropdown.
    press(host, "L", { ctrlKey: true, shiftKey: true });
    press(host, "ArrowUp");
    press(host, "ArrowDown", { altKey: true });
    expect(grid.getAutoFilter()?.range).toEqual({
      sheet: "s1",
      start: { row: 0, col: 0 },
      end: { row: 3, col: 1 },
    });
    expect(grid.getCommandState("filter").activity).toBe("active");

    // Alt+Down on B1 opens the Qty header's dropdown.
    await eventually(() => document.querySelector('[role="dialog"]'), "the dropdown opens");
    const dialog = await dropdown();
    expect(dialog.getAttribute("aria-label")).toBe("Filter Qty");
    const list = dialog.querySelector<HTMLElement>('[role="listbox"]');
    if (!list) throw new Error("no value list");
    list.focus();
    press(list, "ArrowDown");
    press(list, " ");
    press(list, "Enter");
    expect(grid.getColumnFilters().get(1)).toEqual({ kind: "values", values: [7, 12] });
    expect(store.viewRowCount("s1")).toBe(9);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 0, col: 1 } });
    expectSame(document.activeElement, host);

    press(host, "L", { ctrlKey: true, shiftKey: true });
    expect(grid.getAutoFilter()).toBeNull();
  });

  it("filters by the selected cell's value, turning the AutoFilter on", () => {
    const { grid } = mount();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 3, col: 0 } });
    grid.actions.filterBySelection();
    expect(grid.getAutoFilter()?.range.start).toEqual({ row: 0, col: 0 });
    expect(grid.getColumnFilters().get(0)).toEqual({ kind: "values", values: ["fig"] });
    grid.undo();
    expect(grid.getAutoFilter()).toBeNull();
  });

  it("edits a header cell in its text box, which ends before the filter button, as Excel does", () => {
    const { grid, host } = mount();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 1 } });
    press(host, "F2");
    // B1 is 100 px wide: its 16 px button sits 6 px from the right edge, and the
    // text box ends 6 px before the button.
    expect(document.querySelector<HTMLElement>(".sheetwrite-editor")?.style.width).toBe("72px");
  });

  it("groups only the numbers that show as dates in a mostly-date column, as Excel does", async () => {
    // Three dates of 2026, then 15%, $4.50 and a plain 7 in the same column.
    const rows = [
      ["Date", "Qty"],
      [46037, 1],
      [46068, 2],
      [0.15, 3],
      [4.5, 4],
      [7, 5],
      [46027, 6],
      ["N", 7],
    ];
    const formats = [undefined, "m/d/yyyy", "m/d/yyyy", "0%", "$#,##0.00", undefined, "m/d/yyyy"];
    const { grid, host } = mount(rows, formats);
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 7, col: 1 } });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
    press(host, "ArrowDown", { altKey: true });
    const dialog = await dropdown();
    const labels = [
      ...dialog.querySelectorAll(".sheetwrite-autofilter-option > .sheetwrite-label"),
    ].map((label) => label.textContent);
    expect(labels).toEqual(["(Select All)", "2026", "15%", "$4.50", "7", "N"]);
  });

  it("lists a date column by year, month and day with Date Filters", async () => {
    // 2 January 2026, 2 February 2026 and 1 January 2025, in the cells' own formats.
    const rows = [
      ["Date", "Price"],
      [46024, 39.5],
      [46055, 64.25],
      [45658, 39.5],
    ];
    const { grid, host, store } = mount(rows, [undefined, "m/d/yyyy", "m/d/yyyy", "m/d/yyyy"]);
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    const open = async (col: number) => {
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col } });
      press(host, "ArrowDown", { altKey: true });
      const dialog = await dropdown();
      const list = dialog.querySelector<HTMLElement>(".sheetwrite-autofilter-list");
      if (!list) throw new Error("no value list");
      const labels = () =>
        [...list.querySelectorAll(".sheetwrite-label")].map((label) => label.textContent);
      return { dialog, list, labels };
    };

    const dates = await open(0);
    expect(dates.list.getAttribute("role")).toBe("tree");
    expect(
      [...dates.dialog.querySelectorAll("button")].map((button) => button.textContent),
    ).toContain("Date Filters");
    expect(dates.labels()).toEqual(["(Select All)", "2025", "2026"]);
    dates.list.focus();
    press(dates.list, "End");
    press(dates.list, "ArrowRight");
    press(dates.list, "End");
    press(dates.list, "ArrowRight");
    expect(dates.labels()).toEqual(["(Select All)", "2025", "2026", "January", "February", "02"]);
    // Untick 2025: the 2026 rows stay.
    press(dates.list, "Home");
    press(dates.list, "ArrowDown");
    press(dates.list, " ");
    press(dates.list, "Enter");
    expect(grid.getColumnFilters().get(0)).toEqual({ kind: "values", values: [46024, 46055] });
    expect(store.viewRowCount("s1")).toBe(9);

    // All Dates in the Period › February keeps the February date of any year.
    grid.setColumnFilter(0, { kind: "dynamic", type: "M2" });
    expect(store.viewRowCount("s1")).toBe(8);
    // Today keeps the dates of the computer's calendar day.
    const now = new Date();
    const today = dateToSerial(
      new Date(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate())),
    );
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 1, col: 0 },
          value: { kind: "literal", value: today + 0.5 },
        },
      ],
    });
    grid.setColumnFilter(0, { kind: "dynamic", type: "today" });
    expect(store.viewRowCount("s1")).toBe(8);
  });

  it("cuts a filtered range as Excel does: the rows the filter hides move too", async () => {
    stub_clipboard();
    const { grid, store } = mount();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    grid.setColumnFilter(0, { kind: "values", values: ["apple", "fig"] });
    // A2:A4 shows apple and fig; banana, between them, is hidden.
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
    });
    expect(await grid.actions.cut()).toBe("done");
    // Excel moves the hidden rows silently; the grid says so.
    expect(notice_text()).toBe("This cut includes 1 hidden row. Show them");
    // Paste on A7: view row 5 is sheet row 7 below the filtered range.
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 5, col: 0 } });
    expect(await grid.actions.paste()).toBe("done");
    const item = (row: number) => store.getCell({ sheet: "s1", row, col: 0 }).resolved;
    expect([1, 2, 3, 6, 7, 8].map(item)).toEqual([null, null, null, "apple", "banana", "fig"]);
    expect(notice_text()).toBe("This paste moved 1 hidden row. Show them");

    // Pasted in the filtered list, the cut lands on the sheet rows from B2
    // down, the hidden B3 included, as in Excel.
    grid.undo();
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
    });
    expect(await grid.actions.cut()).toBe("done");
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
    expect(await grid.actions.paste()).toBe("done");
    const qty = (row: number) => store.getCell({ sheet: "s1", row, col: 1 }).resolved;
    expect([1, 2, 3].map(qty)).toEqual(["apple", "banana", "fig"]);

    const shown = notice();
    shown?.querySelector<HTMLElement>(".sheetwrite-notice-action")?.click();
    await loaded();
    expect(grid.getColumnFilters().size).toBe(0);
    expect(shown?.isConnected).toBe(false);
  });

  it.each([
    [
      "a filter",
      (grid: GridImpl) => {
        grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
        grid.setColumnFilter(0, { kind: "values", values: ["apple", "fig"] });
      },
    ],
    ["Hide Rows", (grid: GridImpl) => grid.hideRows([2])],
  ])(
    "pastes a block over rows %s hid into them too, then into the shown rows only (#937)",
    async (_, hide) => {
      text_clipboard("10\n20\n30");
      const { grid, store } = mount();
      hide(grid);
      const qty = (row: number) => store.getCell({ sheet: "s1", row, col: 1 }).resolved;

      // Three copied rows on B2 land on sheet rows 2 to 4, the hidden B3 included.
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
      expect(await grid.actions.paste()).toBe("done");
      expect([1, 2, 3, 4].map(qty)).toEqual([10, 20, 30, null]);
      expect(notice_text()).toBe(
        "This paste wrote into 1 hidden row. Paste Options › Paste into visible rows only skips them. Show them",
      );

      // Paste into visible rows only: the same paste on the shown rows B2, B4
      // and B5, as one undo step.
      expect(grid.canPasteVisibleRows()).toBe(true);
      grid.actions.pasteVisibleRows();
      expect([1, 2, 3, 4].map(qty)).toEqual([10, 12, 20, 30]);
      expect(grid.canPasteVisibleRows()).toBe(false);
      grid.undo();
      expect([1, 2, 3, 4].map(qty)).toEqual([3, 12, 7, null]);

      // Another change ends the offer.
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
      expect(await grid.actions.paste()).toBe("done");
      expect(grid.canPasteVisibleRows()).toBe(true);
      grid.applyTransaction({
        patches: [
          {
            op: "set",
            addr: { sheet: "s1", row: 8, col: 1 },
            value: { kind: "literal", value: 1 },
          },
        ],
      });
      expect(grid.canPasteVisibleRows()).toBe(false);
    },
  );

  it("refuses Paste into visible rows only when the shown rows below are too few, and keeps the paste", async () => {
    text_clipboard("10\n20\n30");
    const { grid, store } = mount();
    grid.hideRows([8]);
    const qty = (row: number) => store.getCell({ sheet: "s1", row, col: 1 }).resolved;

    // Three rows on B8 of a 10-row sheet land on rows 8 to 10, the hidden B9 included.
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 7, col: 1 } });
    expect(await grid.actions.paste()).toBe("done");
    expect([7, 8, 9].map(qty)).toEqual([10, 20, 30]);

    // Only B8 and B10 show below, so the shown rows cannot hold the three
    // values: the grid says so, and the paste stays as it was.
    grid.actions.pasteVisibleRows();
    expect(notice_text()).toStartWith(
      "Nothing was pasted: the paste has 3 rows, but only 2 visible rows are left from the selected cell down.",
    );
    expect([7, 8, 9].map(qty)).toEqual([10, 20, 30]);
    expect(store.getWorkbook().sheets[0]!.rowCount).toBe(10);
  });

  it("refuses a paste under a view sort that runs past the view's last row", async () => {
    text_clipboard("1\n2\n3");
    const { grid, store } = mount();
    grid.setViewSort([{ col: 1, ascending: false }]);
    const qty = () =>
      Array.from({ length: 10 }, (_, row) => store.getCell({ sheet: "s1", row, col: 1 }).resolved);
    const before = qty();

    // The second-last row of the sorted view has one row below it.
    const row = grid.sheetRowOf(8)!;
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row, col: 1 } });
    expect(await grid.actions.paste()).toBe("rejected");
    expect(notice_text()).toStartWith(
      "Nothing was pasted: the paste has 3 rows, but only 2 rows are left from the selected cell down in the sorted view.",
    );
    expect(qty()).toEqual(before);
  });

  it("pastes over more than 10,000 shown cells of a filtered range", async () => {
    // Excel fills one copied value into every shown cell of the selection,
    // however many; the paste is one operation, not one per cell.
    text_clipboard("5");
    const rows: CellScalar[][] = [["Item", "Qty"]];
    for (let row = 1; row <= 12_000; row++) rows.push([row % 2 === 1 ? "keep" : "hide", row]);
    const { grid, store } = mount(rows);
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 12_000, col: 1 } });
    grid.setColumnFilter(0, { kind: "values", values: ["keep"] });
    // 6,000 shown rows × 2 columns.
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 6_000, col: 1 } },
    });
    expect(await grid.actions.paste()).toBe("done");
    const cell = (row: number, col: number) => store.getCell({ sheet: "s1", row, col }).resolved;
    expect([cell(1, 0), cell(1, 1), cell(11_999, 0), cell(11_999, 1)]).toEqual(["5", 5, "5", 5]);
    // The hidden rows keep their cells.
    expect([cell(2, 0), cell(2, 1)]).toEqual(["hide", 2]);
  });

  it("offers Paste into visible rows only only after a paste that applied, and undoes only that paste", async () => {
    text_clipboard("10\n20\n30");
    const { grid, host, store } = mount();
    // An earlier edit, which no paste offer may undo.
    grid.beginEdit(8, 0, "x");
    host
      .querySelector("textarea.sheetwrite-editor")
      ?.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }),
      );
    expect(store.getCell({ sheet: "s1", row: 8, col: 0 }).resolved).toBe("x");

    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    grid.setColumnFilter(0, { kind: "values", values: ["apple", "fig"] });
    // The host refuses writes to the hidden B3, so the whole paste is refused.
    grid.setProtectedRange({
      id: "locked",
      range: { sheet: "s1", start: { row: 2, col: 1 }, end: { row: 2, col: 1 } },
    });
    grid.setProtectionResolver(() => "deny");
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
    expect(await grid.actions.paste()).toBe("rejected");
    const qty = (row: number) => store.getCell({ sheet: "s1", row, col: 1 }).resolved;
    expect([1, 2, 3].map(qty)).toEqual([3, 12, 7]);
    expect(grid.canPasteVisibleRows()).toBe(false);

    grid.actions.pasteVisibleRows();
    expect(store.getCell({ sheet: "s1", row: 8, col: 0 }).resolved).toBe("x");
  });

  it("says a paste or a cut's paste that the grid refused pasted nothing", async () => {
    text_clipboard("10\n20");
    const { grid, store } = mount();
    grid.setProtectedRange({
      id: "locked",
      range: { sheet: "s1", start: { row: 2, col: 1 }, end: { row: 2, col: 1 } },
    });
    grid.setProtectionResolver(() => "deny");
    const refused = 'Nothing was pasted: Protected range "locked" denied this mutation.';
    const qty = (row: number) => store.getCell({ sheet: "s1", row, col: 1 }).resolved;

    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
    expect(await grid.actions.paste()).toBe("rejected");
    expect(notice_text()).toBe(refused);
    expect([1, 2].map(qty)).toEqual([3, 12]);

    stub_clipboard();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    expect(await grid.actions.cut()).toBe("done");
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 1 } });
    expect(await grid.actions.paste()).toBe("rejected");
    expect(notice_text()).toBe(refused);
    expect([1, 2].map(qty)).toEqual([3, 12]);
  });

  it("shows the rows Hide Rows hid, from the cut notice's Show them", async () => {
    stub_clipboard();
    const { grid, host } = mount();
    // Sheet row 2 (banana) is hidden; view rows 1 and 2 show apple and fig.
    grid.hideRows([2]);
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
    });
    expect(await grid.actions.cut()).toBe("done");
    expect(notice_text()).toBe("This cut includes 1 hidden row. Show them");
    notice()?.querySelector("button")?.click();
    // The grid keeps the keys, so Ctrl+Z can undo it.
    expectSame(document.activeElement, host);
    expect(grid.hiddenRows()).toEqual([]);
    grid.undo();
    expect(grid.hiddenRows()).toEqual([2]);
  });

  it("shows the rows of the sheet that was cut, after a switch to another sheet", async () => {
    stub_clipboard();
    const { grid } = mount();
    grid.hideRows([2]);
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 0 } },
    });
    expect(await grid.actions.cut()).toBe("done");

    // Another sheet with its own hidden row 3 is active when Show them is clicked.
    grid.addSheet({
      id: "s2",
      name: "Other",
      rowCount: 5,
      columns: [{ key: "a", header: "A", width: 100, type: "text" }],
    });
    grid.setActiveSheet("s2");
    grid.hideRows([2]);
    notice()?.querySelector<HTMLElement>(".sheetwrite-notice-action")?.click();

    expect(grid.hiddenRows()).toEqual([2]);
    grid.setActiveSheet("s1");
    expect(grid.hiddenRows()).toEqual([]);
  });

  it("copies and cuts the active cell of a hidden row, as Excel does", async () => {
    const clipboard_text = stub_clipboard();
    const { grid, store } = mount();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    grid.setColumnFilter(0, { kind: "values", values: ["apple", "fig"] });
    // A3, banana, is on a row the filter hides; the Name Box goes there.
    const banana = { sheet: "s1", row: 2, col: 0 };
    expect(grid.goToCell(banana)).toBe(true);
    expect(await grid.actions.copy()).toBe("done");
    expect(await clipboard_text()).toBe("banana");

    expect(await grid.actions.cut()).toBe("done");
    // Paste on A7: view row 5 shows sheet row 7, below the filtered range.
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 5, col: 0 } });
    expect(await grid.actions.paste()).toBe("done");
    expect(store.getCell(banana).resolved).toBeNull();
    expect(store.getCell({ sheet: "s1", row: 6, col: 0 }).resolved).toBe("banana");
  });

  it("reports the sheet address of edited and selected cells under a filter", () => {
    const { grid } = mount();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    grid.setColumnFilter(0, { kind: "values", values: ["apple", "fig"] });
    const begins: unknown[] = [];
    const focuses: unknown[] = [];
    grid.on("edit-begin", ({ addr, sheetAddress: sheet_address }) =>
      begins.push([addr.row, sheet_address.row]),
    );
    grid.on("selection", ({ sheetFocus: sheet_focus }) => focuses.push(sheet_focus?.row));
    // View row 2 shows fig, on sheet row 3.
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 0 } });
    grid.beginEdit(2, 0);
    expect(focuses).toEqual([3]);
    expect(begins).toEqual([[2, 3]]);
  });

  it("maps view rows to sheet rows and back under a filter", () => {
    const { grid } = mount();
    grid.setAutoFilter({ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } });
    grid.setColumnFilter(0, { kind: "values", values: ["apple", "fig"] });
    // The view shows the header, apple (sheet row 1), fig (3), then sheet rows 4 to 9.
    expect([0, 1, 2, 3, 8, 9].map((row) => grid.sheetRowOf(row))).toEqual([0, 1, 3, 4, 9, null]);
    expect([0, 1, 2, 3, 9, 10].map((row) => grid.viewRowOf(row))).toEqual([0, 1, null, 2, 8, null]);
  });
});
