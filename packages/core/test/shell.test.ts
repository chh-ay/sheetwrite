import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import {
  createFormulaBar,
  createNameBox,
  createSpreadsheetShell,
  createToolbar,
} from "../src/shell.js";
import { commitCellInput } from "../src/shell/grid-binding.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Grid, Selection, Workbook } from "../src/types.js";
import {
  answerDialog,
  elementAdded,
  eventually,
  makeColumnarData,
  makeWorkbook,
  mountHost,
} from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

/** Teardown of each test's grids and shell pieces, newest first. */
const cleanups: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of cleanups.splice(0).reverse()) cleanup();
  restore_stubs();
});

function make_grid(row_count = 20): { grid: Grid; store: SheetwriteStore; host: HTMLDivElement } {
  const workbook = makeWorkbook(row_count);
  const store = new SheetwriteStore(workbook, makeColumnarData(row_count));
  const host = mountHost();
  const grid = new GridImpl(host, { workbook }, store);
  cleanups.push(
    () => store.dispose(),
    () => grid.destroy(),
  );
  return { grid, store, host };
}

function track<T extends { destroy(): void }>(piece: T): T {
  cleanups.push(() => piece.destroy());
  return piece;
}

/** A name box over a 20-row grid; `enter` types a reference and presses Enter. */
function mount_name_box(options: Parameters<typeof createNameBox>[2] = {}) {
  const { grid, host } = make_grid();
  const input = track(createNameBox(host, grid, options)).field;
  const enter = (reference: string): void => {
    input.value = reference;
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
  };
  return { grid, host, input, enter };
}

function mount_formula_bar() {
  const { grid, store, host } = make_grid();
  const piece = track(createFormulaBar(host, grid, {}));
  return { grid, store, host, piece, input: piece.field };
}

function multi_sheet_workbook(): Workbook {
  const base = makeWorkbook(10);
  base.sheets.push({
    id: "s2",
    name: "Summary",
    rowCount: 5,
    columns: [{ key: "note", header: "Note", width: 200 }],
  });
  return base;
}

describe("Grid.getCellInput", () => {
  it("returns formula source, not the resolved value", () => {
    const { grid } = make_grid();
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 1 },
          value: { kind: "formula", src: "=B2+1" },
        },
      ],
    });

    expect(grid.getCellInput(0, 1)!.text).toBe("=B2+1");
  });
});

describe("a host's own formula bar", () => {
  it("writes the text of a cell back in the column's locale", () => {
    const { grid, store } = make_grid();
    const addr = { sheet: "s1", row: 0, col: 1 };
    store.getWorkbook().sheets[0]!.columns[1]!.numberLocale = "de-DE";
    store.applyTransaction({
      patches: [{ op: "set", addr, value: { kind: "literal", value: 1.234 } }],
    });

    const input = grid.getCellInput(0, 1)!;
    expect(input).toMatchObject({ text: "1,234", numberLocale: "de-DE" });
    commitCellInput(grid, input, input.text);
    expect(store.getCell(addr).resolved).toBe(1.234);
  });
});

describe("createToolbar", () => {
  it("keeps one-click border, merge, unmerge and clear-format buttons in custom toolbars", async () => {
    const { grid, store, host } = make_grid();
    const piece = track(
      createToolbar(host, grid, {
        items: [
          { action: "border" },
          { action: "merge" },
          { action: "unmerge" },
          { action: "clearFormat" },
        ],
      }),
    );
    const click = async (action: string): Promise<void> => {
      const button = piece.element.querySelector<HTMLButtonElement>(`[data-command="${action}"]`);
      if (button === null) throw new Error(`no ${action} button`);
      button.click();
      for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
    };
    const range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } };
    grid.setSelection({ kind: "range", range });
    grid.styleRange(range, { font: { bold: true } });

    await click("border");
    // The pre-0.7 one-click toggle: an all-sides border on every selected cell.
    expect(store.getCell({ sheet: "s1", row: 1, col: 1 }).style?.borders?.top).toBeDefined();
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).style?.borders?.top).toBeDefined();
    // A second click removes it again, so the item is a toggle, not a one-way setter.
    await click("border");
    expect(store.getCell({ sheet: "s1", row: 1, col: 1 }).style?.borders?.top).toBeUndefined();
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).style?.borders?.top).toBeUndefined();
    await click("merge");
    // A1:B2 holds values, so the merge asks first, as in Excel.
    await answerDialog(host, "Merge");
    expect(grid.store.getWorkbook().sheets[0]?.merges ?? []).toHaveLength(1);
    await click("unmerge");
    expect(grid.store.getWorkbook().sheets[0]?.merges ?? []).toHaveLength(0);
    await click("clearFormat");
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).style?.font?.bold).not.toBe(true);
  });

  it("draws no separator that an unavailable command leaves, from its first paint", () => {
    // No XLSX add-on is registered, so Import XLSX, the first command, is unavailable.
    const { grid, host } = make_grid();
    const piece = track(createToolbar(host, grid));
    const import_button = piece.element.querySelector('[aria-label="Import XLSX"]');
    if (import_button === null) throw new Error("the toolbar has no Import XLSX button");
    expect(import_button.closest("[hidden]")).not.toBeNull();
    // Read before any animation frame runs: what the browser paints first.
    const row = piece.element.querySelector(".sheetwrite-command-toolbar-row");
    if (row === null) throw new Error("the toolbar has no row");
    const shown = [...row.children].filter((item) => item instanceof HTMLElement && !item.hidden);
    const is_separator = (item: Element | undefined): boolean =>
      item?.getAttribute("role") === "separator";
    expect(is_separator(shown[0])).toBe(false);
    expect(is_separator(shown.at(-1))).toBe(false);
    expect(shown.some((item, index) => is_separator(item) && is_separator(shown[index + 1]))).toBe(
      false,
    );
  });

  it("moves keyboard focus within toolbar bounds and ignores unrelated keys", () => {
    const { grid, host } = make_grid();
    const piece = track(
      createToolbar(host, grid, {
        label: "Editing",
        items: [
          { onClick: () => {}, title: "One" },
          { onClick: () => {}, title: "Two" },
          { onClick: () => {}, title: "Three" },
        ],
      }),
    );
    const controls = [...piece.element.querySelectorAll<HTMLButtonElement>("button")];
    controls[1]!.focus();
    for (const [key, expected] of [
      ["ArrowLeft", 0],
      ["ArrowRight", 1],
      ["End", 2],
      ["ArrowRight", 2],
      ["Home", 0],
      ["ArrowLeft", 0],
      ["Enter", 0],
    ] as const) {
      piece.element.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }),
      );
      expectSame(document.activeElement, controls[expected]!, key);
    }
    expect(piece.element.getAttribute("role")).toBe("toolbar");
    expect(piece.element.getAttribute("aria-label")).toBe("Editing");
  });
});

describe("createNameBox", () => {
  it("follows the selection and jumps on Enter within bounds", () => {
    let focused = 0;
    const { grid, input, enter } = mount_name_box({ focusGrid: () => focused++ });

    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 4, col: 2 } });
    expect(input.value).toBe("C5");

    // Several ranges show the cell of the last one, where Excel keeps the active cell.
    grid.setSelection({
      kind: "multi",
      ranges: [
        { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
        { sheet: "s1", start: { row: 3, col: 3 }, end: { row: 4, col: 4 } },
      ],
    });
    expect(input.value).toBe("D4");

    // A change elsewhere leaves pasted text, which comes without a key.
    input.focus();
    input.value = "b3";
    input.dispatchEvent(new InputEvent("input", { inputType: "insertFromPaste" }));
    const range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } };
    grid.applyTransaction({
      patches: [{ op: "setNamedRange", namedRange: { name: "Total", range } }],
    });
    expect(input.value).toBe("b3");

    enter("b3");
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 2, col: 1 } });
    expect(focused).toBe(1);

    // Ranges select like Excel's name box; $ anchors are ignored.
    enter("a2:$C$4");
    expect(grid.getSelection()).toEqual({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 3, col: 2 } },
    });

    // A union selects each of its ranges, as Excel does; its first cell is the active cell.
    enter("A1:A3,c2,B4:$C$5");
    expect(grid.getSelection()).toEqual({
      kind: "multi",
      ranges: [
        { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 0 } },
        { sheet: "s1", start: { row: 1, col: 2 }, end: { row: 1, col: 2 } },
        { sheet: "s1", start: { row: 3, col: 1 }, end: { row: 4, col: 2 } },
      ],
      active: { sheet: "s1", row: 0, col: 0 },
    });
    expect(input.value).toBe("A1");
  });

  it("takes any cell up to XFD1048576, as Excel does, also past the sheet's rows and drawn columns", () => {
    const { grid, input, enter } = mount_name_box();
    // The sheet has columns A to C; the test host's width shows empty columns up to I.
    enter("H2");
    expect(input.hasAttribute("aria-invalid")).toBe(false);
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 1, col: 7 } });

    enter("ZZ9");
    expect(input.hasAttribute("aria-invalid")).toBe(false);
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 8, col: 701 } });
    enter("B2:AAB3");
    expect(input.hasAttribute("aria-invalid")).toBe(false);
    expect(grid.getSelection()).toEqual({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 2, col: 703 } },
    });

    // The sheet has 20 rows; Excel's always has 1,048,576, so the rows grow to reach the cell.
    enter("A999");
    expect(input.hasAttribute("aria-invalid")).toBe(false);
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 998, col: 0 } });
    expect(input.value).toBe("A999");
    enter("B2:C1200");
    expect(grid.getSelection()).toEqual({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 1199, col: 2 } },
    });
    expect(grid.store.getWorkbook().sheets[0]?.rowCount).toBe(1200);
  });

  it("takes R1C1 references, as Excel's name box does in either reference style", () => {
    const { grid, input, enter } = mount_name_box();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 4, col: 2 } });
    const c5 = { sheet: "s1", row: 4, col: 2 };

    enter("R2C3");
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 1, col: 2 } });
    expect(input.value).toBe("C2");
    enter("r[2]c[-1]");
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 3, col: 1 } });

    // R and C alone select the active cell's row and column.
    grid.setSelection({ kind: "cell", addr: c5 });
    enter("R");
    expect(grid.getSelection()).toEqual({ kind: "row", sheet: "s1", row: 4, active: c5 });
    enter("C");
    expect(grid.getSelection()).toEqual({ kind: "column", sheet: "s1", col: 2, active: c5 });
    expect(input.hasAttribute("aria-invalid")).toBe(false);
  });

  it("shows and reads the sheet's row numbers under a filter, as Excel does", () => {
    const { grid, input, enter } = mount_name_box();
    // Only the Tokyo rows show: sheet rows 2, 5, 8 and so on.
    grid.filterBy(2, "Tokyo");
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    expect(input.value).toBe("A5");

    enter("B8");
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 2, col: 1 } });
    expect(input.value).toBe("B8");

    // A range selects the rows of it that show.
    enter("A2:B8");
    expect(grid.getSelection()).toEqual({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } },
    });

    // A cell whose row the filter hides becomes the active cell, as in Excel.
    enter("A3");
    expect(input.hasAttribute("aria-invalid")).toBe(false);
    expect(input.value).toBe("A3");
    expect(grid.getSelection()).toBeNull();
    expect(grid.getActiveSheetCell()).toEqual({ sheet: "s1", row: 2, col: 0 });
  });

  it("edits, clears and leaves a cell on a hidden row, as Excel's Go To does", () => {
    const { grid, store, host } = make_grid();
    const box = track(createNameBox(host, grid, {})).field;
    const field = track(createFormulaBar(host, grid, {})).field;
    const press = (target: HTMLElement, key: string): void => {
      target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    };
    const a3 = { sheet: "s1", row: 2, col: 0 };
    const sheet_focus: unknown[] = [];
    grid.on("selection", (event) => sheet_focus.push(event.sheetFocus));

    // Only the Tokyo rows show: sheet rows 2, 5, 8 and so on. A3 is hidden.
    grid.filterBy(2, "Tokyo");
    expect(grid.goToCell(a3)).toBe(true);
    expect(sheet_focus.at(-1)).toEqual(a3);
    expect(box.value).toBe("A3");
    expect(field.value).toBe("Customer 2");

    // Typing on the grid edits the cell in the formula bar; Enter stores it.
    press(host, "x");
    expectSame(document.activeElement, field);
    expect(field.value).toBe("x");
    press(field, "Enter");
    expect(store.getCell(a3).resolved).toBe("x");

    press(host, "Delete");
    expect(store.getCell(a3).resolved).toBeNull();

    // Right stays on the hidden row; Down goes to the next row that shows (A5).
    press(host, "ArrowRight");
    expect(box.value).toBe("B3");
    press(host, "ArrowDown");
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: { sheet: "s1", row: 1, col: 1 } });
    expect(box.value).toBe("B5");

    // A clear filter shows the hidden active cell's row, which it then selects.
    expect(grid.goToCell(a3)).toBe(true);
    grid.clearView();
    expect(grid.getSelection()).toEqual({ kind: "cell", addr: a3 });
  });

  it("goes to names, defines new ones and refuses the rest with Excel's alert", async () => {
    const { grid, host, input, enter } = mount_name_box();
    const range = (top: number, left: number, bottom: number, right: number) => ({
      sheet: "s1",
      start: { row: top, col: left },
      end: { row: bottom, col: right },
    });
    grid.applyTransaction({
      patches: [
        { op: "setNamedRange", namedRange: { name: "Region", range: range(1, 1, 3, 2) } },
        { op: "setNamedRange", namedRange: { name: "Subtotal", range: range(4, 0, 5, 1) } },
        // Name Manager writes a name as a formula.
        {
          op: "setNamedRange",
          namedRange: { name: "Totals", scope: "s1", formula: "='Sheet 1'!$A$5:$B$6" },
        },
        { op: "setNamedRange", namedRange: { name: "Rate", formula: "=0.07" } },
        {
          op: "addTable",
          table: {
            id: "t1",
            name: "Orders",
            range: range(9, 0, 12, 1),
            columns: [
              { id: "name", name: "Name" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        },
      ],
    });
    const start = { kind: "range" as const, range: range(6, 0, 7, 1) };

    // What each entry does, from A7:B8: the selection it goes to and what the
    // name box then shows (of the names that refer to exactly that range, the
    // first from A to Z, as in Excel), the name it defines for A7:B8, or the alert.
    const cases: [typed: string, outcome: "defines" | "refuses" | [Selection, shows: string]][] = [
      ["Region", [{ kind: "range", range: range(1, 1, 3, 2) }, "Region"]],
      ["totals", [{ kind: "range", range: range(4, 0, 5, 1) }, "Subtotal"]],
      // A sheet-qualified name, as Excel writes one scoped to a sheet.
      ["'Sheet 1'!Totals", [{ kind: "range", range: range(4, 0, 5, 1) }, "Subtotal"]],
      ["Orders", [{ kind: "range", range: range(10, 0, 12, 1) }, "A11"]],
      ["Budget", "defines"],
      // Not cell references: SALES and XFE are past column XFD.
      ["Sales2026", "defines"],
      ["XFE9", "defines"],
      ...["Rate", "5B", "A1:", "1abc", "two words", "R[-9]C", "N".repeat(256)].map(
        (typed): [string, "refuses"] => [typed, "refuses"],
      ),
    ];
    for (const [typed, outcome] of cases) {
      grid.setSelection(start);
      enter(typed);
      if (outcome === "defines") {
        expect(grid.getSelection()).toEqual(start);
        const names = grid.store.getWorkbook().namedRanges ?? [];
        expect(names.find((definition) => definition.name === typed)).toEqual({
          name: typed,
          range: start.range,
        });
        expect(input.value).toBe(typed);
        // One undoable change.
        grid.undo();
        expect(input.value).toBe("A7");
        const after_undo = grid.store.getWorkbook().namedRanges ?? [];
        expect(after_undo.some((definition) => definition.name === typed)).toBe(false);
        continue;
      }
      if (outcome !== "refuses") {
        expect(input.hasAttribute("aria-invalid")).toBe(false);
        expect([grid.getSelection(), input.value]).toEqual(outcome);
        continue;
      }

      expect(input.getAttribute("aria-invalid")).toBe("true");
      expect(grid.getSelection()).toEqual(start);
      // The alert is read out as it opens; OK gives the name box the keys
      // with the typed text selected, as in Excel.
      const alert = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
      expect(alert.getAttribute("role")).toBe("alertdialog");
      const message = document.getElementById(alert.getAttribute("aria-describedby") ?? "");
      expect(message?.textContent).toBeTruthy();
      await answerDialog(host, "OK");
      expectSame(document.activeElement, input);
      expect([input.selectionStart, input.selectionEnd]).toEqual([0, typed.length]);
    }

    // An empty name box only marks itself, as Excel does nothing.
    enter("");
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(host.querySelector(".sheetwrite-dialog")).toBeNull();
  });

  // Recorded in Excel: when several names refer to exactly the selection, the
  // name box shows the first from A to Z, whichever was defined first, however
  // long each is and whatever its scope, and a sheet's name without the sheet.
  it.each<{ defined: [name: string, scope?: string][]; shows: string }>([
    { defined: [["Zeta"], ["Alpha"]], shows: "Alpha" },
    { defined: [["Bb"], ["Aaaa"]], shows: "Aaaa" },
    { defined: [["Zlocal", "s1"], ["Aglobal"]], shows: "Aglobal" },
    { defined: [["Alocal", "s1"], ["Zglobal"]], shows: "Alocal" },
  ])("shows $shows, the first from A to Z of a range's names", ({ defined, shows }) => {
    const { grid, input } = mount_name_box();
    const range = { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 1 } };
    const named = grid.applyTransaction({
      patches: defined.map(([name, scope]) => ({
        op: "setNamedRange",
        namedRange: { name, range, ...(scope === undefined ? {} : { scope }) },
      })),
    });
    expect(named.status).toBe("applied");

    grid.setSelection({ kind: "range", range });
    expect(input.value).toBe(shows);
  });

  it("lists names from A to Z without constants, and Escape goes to none of them", async () => {
    const { grid, host, input } = mount_name_box();
    const range = { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 1 } };
    const named = grid.applyTransaction({
      patches: [
        { op: "setNamedRange", namedRange: { name: "zeta", range } },
        { op: "setNamedRange", namedRange: { name: "Rate", formula: "=0.07" } },
        { op: "setNamedRange", namedRange: { name: "Local", scope: "s1", range } },
        { op: "setNamedRange", namedRange: { name: "alpha", range } },
      ],
    });
    expect(named.status).toBe("applied");

    const selection = grid.getSelection();
    const shown = input.value;
    const press = (key: string, alt_key = false): void => {
      input.dispatchEvent(new KeyboardEvent("keydown", { key, altKey: alt_key, cancelable: true }));
    };

    press("ArrowDown", true);
    const list = await elementAdded(host, "[role=listbox]", HTMLElement);
    const options = [...list.querySelectorAll("[role=option]")];
    expect(options.map((option) => option.textContent)).toEqual(["alpha", "Local", "zeta"]);

    press("ArrowDown");
    expect(input.value).toBe("alpha");

    press("Escape");
    expect(input.getAttribute("aria-expanded")).toBe("false");
    expect(input.value).toBe(shown);
    expect(grid.getSelection()).toEqual(selection);
  });

  it("starts a later name box at the width the user chose, within its limits", () => {
    const width_of = (host: HTMLElement): string | undefined =>
      host
        .querySelector<HTMLElement>(".sheetwrite-name-box")
        ?.style.getPropertyValue("--sheetwrite-name-box-width");
    const first = mount_name_box();
    const divider = first.host.querySelector<HTMLElement>(".sheetwrite-name-box-divider");

    divider?.dispatchEvent(new KeyboardEvent("keydown", { key: "End", cancelable: true }));
    expect(width_of(first.host)).toBe("400px");
    expect(width_of(mount_name_box().host)).toBe("400px");

    divider?.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", cancelable: true }));
    expect(width_of(mount_name_box().host)).toBe("80px");
  });

  it("shows the reference again when the focus leaves a name that was only browsed to", async () => {
    const { grid, host, input } = mount_name_box();
    const range = { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 2, col: 1 } };
    grid.applyTransaction({
      patches: [{ op: "setNamedRange", namedRange: { name: "alpha", range } }],
    });
    const shown = input.value;
    const press = (key: string, alt_key = false): void => {
      input.dispatchEvent(new KeyboardEvent("keydown", { key, altKey: alt_key, cancelable: true }));
    };

    input.focus();
    press("ArrowDown", true);
    await elementAdded(host, "[role=listbox]", HTMLElement);
    press("ArrowDown");
    expect(input.value).toBe("alpha");

    press("Tab");
    input.blur();
    expect(input.value).toBe(shown);
  });
});

describe("createFormulaBar", () => {
  it("commits through the undoable grid path at the captured data address", () => {
    const { grid, store, input } = mount_formula_bar();
    // Descending sort: view row 0 = data row 19.
    grid.setViewSort([{ col: 1, ascending: false }]);
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
    expect(input.value).toBe("Customer 19");

    input.value = "edited-via-bar";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));

    const data_addr = { sheet: "s1", row: 19, col: 0 };
    expect(store.getCell(data_addr).resolved).toBe("edited-via-bar");
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("Customer 0");

    grid.undo();
    expect(store.getCell(data_addr).resolved).toBe("Customer 19");
  });

  it("never overwrites a focused dirty draft and restores on Escape", () => {
    const { grid, input } = mount_formula_bar();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    const stable = input.value;

    input.focus();
    input.value = "draft-in-progress";
    input.dispatchEvent(new InputEvent("input", { inputType: "insertFromPaste" }));

    // A concurrent change event must not clobber the draft.
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 9, col: 0 },
          value: { kind: "literal", value: "z" },
        },
      ],
    });
    expect(input.value).toBe("draft-in-progress");

    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
    expect(input.value).toBe(stable);
  });

  it("blocks commits in read-only mode", () => {
    const { grid, store, piece, input } = mount_formula_bar();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    piece.setReadOnly(true);
    expect(input.readOnly).toBe(true);

    input.value = "should-not-land";
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
    expect(store.getCell({ sheet: "s1", row: 1, col: 0 }).resolved).toBe("Customer 1");
  });

  describe("shares one draft with the cell editor", () => {
    function setup() {
      const { grid, store, host, input: bar } = mount_formula_bar();
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 2, col: 0 } });
      const cell_editor = (): HTMLTextAreaElement | null =>
        host.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor");
      const type = (field: HTMLTextAreaElement, value: string, input_type = "insertText") => {
        field.value = value;
        field.dispatchEvent(new InputEvent("input", { inputType: input_type }));
      };
      return { grid, store, bar, cellEditor: cell_editor, type };
    }

    it("shows every change in the cell editor in the bar, and Escape restores both", () => {
      const { grid, bar, cellEditor: cell_editor, type } = setup();
      expect(bar.value).toBe("Customer 2");
      grid.beginEdit(2, 0, "=");
      expect(bar.value).toBe("=");
      const editor = cell_editor();
      if (!editor) throw new Error("the cell editor did not open");
      type(editor, "=SUM(");
      expect(bar.value).toBe("=SUM(");
      type(editor, "=SUM(\nB1)", "insertLineBreak");
      expect(bar.value).toBe("=SUM(\nB1)");
      type(editor, "=SUM(", "historyUndo");
      expect(bar.value).toBe("=SUM(");
      editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
      expect(cell_editor()).toBeNull();
      expect(bar.value).toBe("Customer 2");
    });

    it("shows typing in the bar in the cell without moving focus, and Enter commits and moves down", () => {
      const { grid, store, bar, cellEditor: cell_editor, type } = setup();
      bar.focus();
      type(bar, "Typed");
      expect(cell_editor()?.value).toBe("Typed");
      expectSame(document.activeElement, bar);
      type(bar, "Typed in bar", "insertFromPaste");
      expect(cell_editor()?.value).toBe("Typed in bar");
      bar.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
      expect(cell_editor()).toBeNull();
      expect(store.getCell({ sheet: "s1", row: 2, col: 0 }).resolved).toBe("Typed in bar");
      expect(grid.getActiveSheetCell()).toEqual({ sheet: "s1", row: 3, col: 0 });
      expect(bar.value).toBe("Customer 3");
    });

    it("cancels the cell's draft when Escape is pressed in the bar", () => {
      const { store, bar, cellEditor: cell_editor, type } = setup();
      bar.focus();
      type(bar, "draft");
      bar.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
      expect(cell_editor()).toBeNull();
      expect(bar.value).toBe("Customer 2");
      expect(store.getCell({ sheet: "s1", row: 2, col: 0 }).resolved).toBe("Customer 2");
    });

    it("keeps the edit open when focus moves from the cell editor into the bar", () => {
      const { grid, store, bar, cellEditor: cell_editor, type } = setup();
      grid.beginEdit(2, 0, "a");
      const editor = cell_editor();
      if (!editor) throw new Error("the cell editor did not open");
      type(editor, "ab");
      bar.focus();
      expectSame(cell_editor(), editor);
      type(bar, "abc");
      expect(editor.value).toBe("abc");
      editor.focus();
      type(editor, "abcd");
      expect(bar.value).toBe("abcd");
      editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));
      expect(store.getCell({ sheet: "s1", row: 2, col: 0 }).resolved).toBe("abcd");
    });

    it("does not open the cell editor from the bar in read-only mode", () => {
      const { grid, bar, cellEditor: cell_editor, type } = setup();
      grid.setReadOnly(true);
      bar.focus();
      type(bar, "x");
      expect(cell_editor()).toBeNull();
    });
  });
});

describe("createSpreadsheetShell", () => {
  it("composes one grid with shell chrome and no duplicate built-ins", async () => {
    const host = mountHost();
    const workbook = multi_sheet_workbook();
    const ready: Grid[] = [];

    const shell = await createSpreadsheetShell(host, {
      grid: { workbook, data: makeColumnarData(10), config: { toolbar: true, tabs: true } },
      onReady: (grid) => ready.push(grid),
    });

    expect(ready).toEqual([shell.grid]);
    await eventually(() => host.querySelector('[role="toolbar"]'), "the toolbar's code loads");

    // One toolbar and one tab list: the grid's own built-ins are suppressed.
    expect(host.querySelectorAll('[role="toolbar"]')).toHaveLength(1);
    expect(host.querySelectorAll('[role="tablist"]')).toHaveLength(1);
    expect(host.querySelectorAll('[role="grid"]')).toHaveLength(1);

    // Tab activation switches by id.
    const tab_buttons = [...host.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    tab_buttons[1]!.click();
    expect(shell.grid.getActiveSheet()).toBe("s2");

    const root = shell.element;
    shell.destroy();
    shell.destroy(); // idempotent
    expect(host.contains(root)).toBe(false);
  });

  it("honors live tabs false configuration without creating a second primitive", async () => {
    const host = mountHost();
    const shell = await createSpreadsheetShell(host, {
      grid: {
        workbook: makeWorkbook(10),
        data: makeColumnarData(10),
        config: { tabs: false },
      },
    });

    expect(host.querySelector(".sheetwrite-shell-tabs")).toBeNull();
    shell.setGridConfig({ tabs: true });
    expect(host.querySelectorAll(".sheetwrite-shell-tabs [role='tab']")).toHaveLength(1);
    const add = host.querySelector<HTMLButtonElement>(
      ".sheetwrite-shell-tabs [aria-label='Add sheet']",
    );
    if (!add) throw new Error("expected one-sheet Add action");
    add.click();
    expect(shell.grid.store.getWorkbook().sheets).toHaveLength(2);
    expect(host.querySelectorAll(".sheetwrite-shell-tabs [role='tab']")).toHaveLength(2);
    shell.setGridConfig({ tabs: false });
    expect(host.querySelector(".sheetwrite-shell-tabs")).toBeNull();

    shell.destroy();
  });

  it("keeps an open tab menu when a cell edit does not change the sheet list", async () => {
    const host = mountHost();
    const shell = await createSpreadsheetShell(host, {
      grid: { workbook: multi_sheet_workbook(), data: makeColumnarData(10) },
    });
    const trigger = host.querySelector<HTMLButtonElement>(
      ".sheetwrite-shell-tabs .sheetwrite-tab-options-button",
    );
    if (!trigger) throw new Error("expected the active tab's options button");
    trigger.click();
    expect(host.querySelector(".sheetwrite-tab-menu")).not.toBeNull();

    shell.grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: "remote edit" },
        },
      ],
    });
    expect(host.querySelector(".sheetwrite-tab-menu")).not.toBeNull();

    shell.grid.applyTransaction({ patches: [{ op: "renameSheet", sheet: "s2", name: "Renamed" }] });
    expect(host.querySelector(".sheetwrite-shell-tabs")?.textContent).toContain("Renamed");

    shell.destroy();
  });

  it("keeps read-only and config wrappers coherent with the shell chrome", async () => {
    const host = mountHost();
    const shell = await createSpreadsheetShell(host, {
      grid: { workbook: multi_sheet_workbook(), data: makeColumnarData(10) },
    });

    shell.setReadOnly(true);
    const formula = host.querySelector(".sheetwrite-shell-formula");
    if (!(formula instanceof HTMLTextAreaElement)) throw new Error("expected formula textarea");
    expect(formula.readOnly).toBe(true);
    expect(host.querySelector('[role="grid"]')?.getAttribute("aria-readonly")).toBe("true");

    // Reconfiguring can never resurrect a second toolbar or tab list.
    shell.setGridConfig({ toolbar: true, tabs: true, find: false });
    await import("../src/shell/toolbar-factory.js");
    for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
    expect(host.querySelectorAll('[role="toolbar"]')).toHaveLength(1);
    expect(host.querySelectorAll('[role="tablist"]')).toHaveLength(1);

    shell.setTheme({ bg: "#123456" });
    expect(shell.element.style.getPropertyValue("--sheetwrite-widget-bg")).toBe("#123456");
    shell.setActiveSheet("s2");
    expect(shell.grid.getActiveSheet()).toBe("s2");

    shell.destroy();
  });
});

describe("the formula bar's formula help", () => {
  it("takes the grid's theme colours", async () => {
    // The core stylesheet's dark palette (`styles/grid.css`), which differs from the defaults.
    const theme = { bg: "#0b0b0c", fg: "#e7e7e7" };
    const workbook = makeWorkbook(5);
    const store = new SheetwriteStore(workbook, makeColumnarData(5));
    const host = mountHost();
    const grid = new GridImpl(host, { workbook, theme }, store);
    cleanups.push(
      () => store.dispose(),
      () => grid.destroy(),
    );
    const input = track(createFormulaBar(host, grid, {})).field;

    input.focus();
    input.value = "=SUM(";
    input.dispatchEvent(new Event("input"));
    // The help loads its chunk on the first formula, then adds its layer.
    const find_layer = () => document.querySelector<HTMLElement>(".sheetwrite-formula-help");
    const { promise: added, resolve } = Promise.withResolvers<HTMLElement>();
    const observer = new MutationObserver(() => {
      const layer = find_layer();
      if (layer !== null) resolve(layer);
    });
    observer.observe(document.body, { childList: true, subtree: true });
    const layer = find_layer() ?? (await added);
    observer.disconnect();

    const background = layer.style.getPropertyValue("--sheetwrite-widget-bg");
    const text = layer.style.getPropertyValue("--sheetwrite-widget-fg");
    expect([background, text]).toEqual([theme.bg, theme.fg]);
  });
});
