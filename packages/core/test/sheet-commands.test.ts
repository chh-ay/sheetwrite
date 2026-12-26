import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellValue, Grid, Sheet, SheetId, Workbook } from "../src/types.js";
import { answerDialog, elementAdded, mountHost, sheet } from "./fixtures.js";

// Excel's sheet commands: Insert, Tab Color, Move or Copy, and the keys that
// switch sheets.
// https://support.microsoft.com/en-us/excel/get-started/insert-or-delete-a-worksheet
// https://support.microsoft.com/en-us/excel/add-a-background-color-to-a-sheet-tab
// https://support.microsoft.com/en-us/office/move-or-copy-worksheets-or-worksheet-data-47207967-bbb2-4e95-9b5c-3c174aa69328

beforeAll(async () => {
  await initSheetwrite();
  // The sheet menu's panels load on first use; load them once here.
  await import("../src/sheet-tab-panels.js");
});

let restore_stubs: () => void;
let store: SheetwriteStore;
let grid: Grid;
let host: HTMLDivElement;

function named(id: SheetId, name: string): Sheet {
  return { ...sheet(id), name };
}

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
  const workbook: Workbook = {
    activeSheet: "a",
    sheets: [
      named("a", "Sales"),
      named("b", "Costs"),
      { ...named("c", "Old"), visibility: "hidden" },
      named("d", "Notes"),
    ],
  };
  store = new SheetwriteStore(workbook);
  host = mountHost();
  grid = new GridImpl(host, { workbook }, store);
});

afterEach(() => {
  grid.destroy();
  store.dispose();
  restore_stubs();
});

const names = (): string[] => store.getWorkbook().sheets.map((candidate) => candidate.name);
const sheet_by_id = (id: SheetId): Sheet | undefined =>
  store.getWorkbook().sheets.find((candidate) => candidate.id === id);

function press(key: string, init: KeyboardEventInit): void {
  host.dispatchEvent(
    new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }),
  );
}

/** Let a panel whose code loads on first use open. */
function panel_loaded(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

function set(sheet_id: SheetId, row: number, value: CellValue): void {
  store.applyTransaction({
    patches: [{ op: "set", addr: { sheet: sheet_id, row, col: 0 }, value }],
  });
}

describe("switching sheets from the keyboard", () => {
  it("moves to the next or previous visible sheet with Ctrl+PageDown and Ctrl+PageUp, or with Ctrl+Alt as in Excel for the web", () => {
    press("PageDown", { ctrlKey: true });
    expect(grid.getActiveSheet()).toBe("b");
    // The hidden sheet is skipped.
    press("PageDown", { ctrlKey: true, altKey: true });
    expect(grid.getActiveSheet()).toBe("d");
    // The last sheet stays active.
    press("PageDown", { ctrlKey: true });
    expect(grid.getActiveSheet()).toBe("d");
    press("PageUp", { ctrlKey: true, altKey: true });
    expect(grid.getActiveSheet()).toBe("b");
    press("PageUp", { ctrlKey: true });
    expect(grid.getActiveSheet()).toBe("a");
  });
});

describe("Insert", () => {
  it("adds a sheet at a tab position", () => {
    expect(grid.addSheet({ name: "Q3", index: 1 }).status).toBe("applied");
    expect(names()).toEqual(["Sales", "Q3", "Costs", "Old", "Notes"]);
  });

  it("adds Excel's empty SheetN after the active sheet from the add button", () => {
    grid.setActiveSheet("b");
    host.querySelector<HTMLButtonElement>(".sheetwrite-tab-add")!.click();

    expect(names()).toEqual(["Sales", "Costs", "Sheet5", "Old", "Notes"]);
    const added = store.getWorkbook().sheets[2]!;
    expect(grid.getActiveSheet()).toBe(added.id);
    expect(added.rowCount).toBe(1000);
    expect(added.columns.map((column) => column.header).join("")).toBe(
      "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    );

    // The next free number: Sheet6 is taken, so Sheet7.
    grid.renameSheet("d", "Sheet6");
    host.querySelector<HTMLButtonElement>(".sheetwrite-tab-add")!.click();
    expect(names()).toEqual(["Sales", "Costs", "Sheet5", "Sheet7", "Old", "Sheet6"]);
  });

  it("inserts a sheet before the active sheet with Shift+F11", () => {
    grid.setActiveSheet("b");
    press("F11", { shiftKey: true });
    expect(names()).toEqual(["Sales", "Sheet5", "Costs", "Old", "Notes"]);
    expect(sheet_by_id(grid.getActiveSheet())?.name).toBe("Sheet5");
  });

  it("takes typed numbers, percentages and dates in a new sheet, as Excel's General does", () => {
    press("F11", { shiftKey: true });
    const id = grid.getActiveSheet();
    const enter = (row: number, text: string): void => {
      (grid as GridImpl).beginEdit(row, 0, text);
      host
        .querySelector("textarea.sheetwrite-editor")
        ?.dispatchEvent(
          new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }),
        );
    };
    enter(0, "5");
    enter(1, "12%");
    enter(2, "1/15/2026");
    enter(3, "=SUM(A1:A3)");
    const cell = (row: number) => store.getCell({ sheet: id, row, col: 0 });
    expect(cell(0).resolved).toBe(5);
    expect([cell(1).resolved, cell(1).style?.numberFormat]).toEqual([0.12, { code: "0%" }]);
    expect([cell(2).resolved, cell(2).style?.numberFormat]).toEqual([46_037, { code: "m/d/yyyy" }]);
    expect(cell(3).resolved).toBeCloseTo(46_042.12, 9);
  });
});

describe("Tab Color", () => {
  it("colors a tab as one undo step and keeps the color in a snapshot", () => {
    expect(grid.setSheetTabColor("b", "#C00000").status).toBe("applied");
    expect(sheet_by_id("b")?.tabColor).toBe("#C00000");
    const saved = store.exportSnapshot();
    expect(saved.sheets.find((candidate) => candidate.id === "b")?.tabColor).toBe("#C00000");
    const reloaded = SheetwriteStore.fromSnapshot(saved);
    expect(reloaded.getWorkbook().sheets.find((candidate) => candidate.id === "b")?.tabColor).toBe(
      "#C00000",
    );
    reloaded.dispose();

    grid.undo();
    expect(sheet_by_id("b")?.tabColor).toBeUndefined();
    expect(grid.setSheetTabColor("b", "red").status).toBe("rejected");
  });
});

describe("Move or Copy", () => {
  it("copies a sheet before another and points the copy's own references at the copy", () => {
    set("a", 0, { kind: "literal", value: 5 });
    set("a", 1, { kind: "formula", src: "=Sales!A1*2" });
    set("a", 2, { kind: "formula", src: "=Costs!A1+A1" });

    const result = grid.copySheet("a", { index: 2 });
    expect(result.status).toBe("applied");
    expect(names()).toEqual(["Sales", "Costs", "Sales (2)", "Old", "Notes"]);
    const copy = result.sheet;
    expect(store.getFormula({ sheet: copy, row: 1, col: 0 })).toBe("='Sales (2)'!A1*2");
    expect(store.getFormula({ sheet: copy, row: 2, col: 0 })).toBe("=Costs!A1+A1");

    set(copy, 0, { kind: "literal", value: 7 });
    expect(store.getCell({ sheet: copy, row: 1, col: 0 }).resolved).toBe(14);
    expect(store.getCell({ sheet: "a", row: 1, col: 0 }).resolved).toBe(10);

    expect(grid.copySheet("a").status).toBe("applied");
    expect(names()).toContain("Sales (3)");
    grid.undo();
    expect(names()).toEqual(["Sales", "Costs", "Sales (2)", "Old", "Notes"]);
  });
});

describe("the sheet menu", () => {
  /** Choose an item of the active sheet's menu, and let a panel it opens load. */
  async function choose(label: string): Promise<HTMLElement | null> {
    host.querySelector<HTMLButtonElement>(".sheetwrite-tab-options-button")!.click();
    host.querySelector<HTMLButtonElement>(`[role="menuitem"][aria-label="${label}"]`)!.click();
    await panel_loaded();
    return host.querySelector<HTMLElement>(".sheetwrite-tab-panel");
  }

  it("inserts a sheet before the sheet and activates it", async () => {
    await choose("Insert a sheet before Sales");
    expect(names()).toEqual(["Sheet5", "Sales", "Costs", "Old", "Notes"]);
    expect(sheet_by_id(grid.getActiveSheet())?.name).toBe("Sheet5");
  });

  it("colors the tab from Excel's Tab Color palette", async () => {
    const palette = (await choose("Tab color for Sales sheet"))!;
    expect(palette.querySelectorAll('[role="menuitemradio"]').length).toBe(11);
    palette.querySelector<HTMLButtonElement>('[aria-label="Dark Red"]')!.click();
    expect(sheet_by_id("a")?.tabColor).toBe("#C00000");
    expect(host.querySelector(".sheetwrite-tab-panel")).toBeNull();
    const tab = host.querySelector<HTMLElement>('[role="tab"][data-sheet-id="a"]')!;
    expect(tab.style.getPropertyValue("--sheetwrite-tab-color")).toBe("#C00000");

    (await choose("Tab color for Sales sheet"))!
      .querySelector<HTMLButtonElement>('[aria-label="No Color"]')!
      .click();
    expect(sheet_by_id("a")?.tabColor).toBeUndefined();
  });

  it("copies or moves the sheet from the Move or Copy dialog", async () => {
    const move_or_copy = async (name: string, before: string, copy: boolean): Promise<void> => {
      await choose(`Move or copy ${name} sheet`);
      const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
      // The sheet menu closes under the modal dialog.
      expect(host.querySelector(".sheetwrite-tab-menu")).toBeNull();
      const options = [...dialog.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')];
      // The hidden sheet is not offered.
      expect(options.map((option) => option.textContent)).not.toContain("Old");
      const option = options.find((candidate) => candidate.textContent === before);
      if (!option) throw new Error(`expected a ${before} option`);
      option.click();
      const create_copy = dialog.querySelector<HTMLInputElement>('input[type="checkbox"]');
      if (!create_copy) throw new Error("expected the Create a copy checkbox");
      create_copy.checked = copy;
      await answerDialog(host, "OK");
      expect(host.querySelector(".sheetwrite-dialog")).toBeNull();
    };

    // The copy goes before the chosen sheet and is activated.
    await move_or_copy("Sales", "Notes", true);
    expect(names()).toEqual(["Sales", "Costs", "Old", "Sales (2)", "Notes"]);
    expect(sheet_by_id(grid.getActiveSheet())?.name).toBe("Sales (2)");

    await move_or_copy("Sales (2)", "(move to end)", false);
    expect(names()).toEqual(["Sales", "Costs", "Old", "Notes", "Sales (2)"]);
    await move_or_copy("Sales (2)", "Sales", false);
    expect(names()).toEqual(["Sales (2)", "Sales", "Costs", "Old", "Notes"]);
  });

  /** Microsoft Support: Excel asks before it deletes a sheet that holds data. */
  it("keeps plain keys on a tab away from the cells", () => {
    const at = { kind: "cell", addr: { sheet: "a", row: 2, col: 0 } } as const;
    grid.setSelection(at);
    const tab = host.querySelector<HTMLElement>('[role="tab"][data-sheet-id="a"]');
    if (!tab) throw new Error("expected the tab of a");
    tab.focus();
    for (const key of ["Enter", "Tab", " ", "x", "ArrowRight", "Backspace"]) {
      tab.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
      expect([key, grid.getSelection()]).toEqual([key, at]);
      expect(host.querySelector("textarea:not([readonly])")).toBeNull();
    }
  });

  it("asks before removing a sheet with data, and removes an empty sheet at once", async () => {
    const remove = (id: SheetId): void => {
      const tab = host.querySelector<HTMLElement>(`[role="tab"][data-sheet-id="${id}"]`);
      if (!tab) throw new Error(`expected the tab of ${id}`);
      tab.focus();
      tab.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true }),
      );
    };
    set("a", 0, { kind: "literal", value: 5 });

    remove("a");
    const dialog = await elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    expect(dialog.getAttribute("role")).toBe("alertdialog");
    expect(dialog.querySelector(".sheetwrite-dialog-message")?.textContent).toBe(
      "Sheetwrite will permanently delete this sheet. Do you want to continue?",
    );
    await answerDialog(host, "Cancel");
    expect(names()).toEqual(["Sales", "Costs", "Old", "Notes"]);

    remove("a");
    await answerDialog(host, "Delete");
    expect(names()).toEqual(["Costs", "Old", "Notes"]);

    set("d", 0, { kind: "literal", value: 7 });
    remove("b");
    expect(names()).toEqual(["Old", "Notes"]);
    // Notes shows now, and the tab's key didn't clear its cell.
    expect(store.getCell({ sheet: "d", row: 0, col: 0 }).resolved).toBe(7);
    expect(host.querySelector(".sheetwrite-dialog")).toBeNull();
  });
});
