import { afterEach, beforeAll, beforeEach, describe, expect, test } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import { type Grid, type GridOptions, initSheetwrite } from "../src/index.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { ProtectedRange, Range, Workbook } from "../src/types.js";
import { answerDialog, elementAdded, mountHost } from "./fixtures.js";

const ROWS = 40;

let cleanups: (() => void)[] = [];
beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  cleanups = [installCanvasTestStubs()];
});
afterEach(() => {
  for (const cleanup of cleanups.reverse()) cleanup();
});

const area = (first_row: number, last_row: number, col = 0): Range => ({
  sheet: "s",
  start: { row: first_row, col },
  end: { row: last_row, col },
});
const TOTALS: ProtectedRange = { id: "totals", ranges: [area(4, 9)] };

function open(options: Partial<GridOptions> = {}, protected_ranges: ProtectedRange[] = []) {
  const workbook: Workbook = {
    activeSheet: "s",
    sheets: [
      {
        id: "s",
        name: "Data",
        rowCount: ROWS,
        columns: ["a", "b"].map((key) => ({ key, header: key, width: 80 })),
        protectedRanges: protected_ranges,
      },
    ],
  };
  const host = mountHost();
  const values = Array.from({ length: ROWS }, (_, row) => (row === 0 ? "a long text" : null));
  const grid = buildGrid(host, {
    workbook,
    data: { rowCount: ROWS, columns: { a: values } },
    ...options,
  });
  cleanups.push(() => grid.destroy());
  const notices = () =>
    [...host.querySelectorAll(".sheetwrite-notice")].map((notice) => notice.textContent ?? "");
  return { grid, host, notices };
}

function select(grid: Grid, range: Range): void {
  grid.setSelection({ kind: "range", range });
}

function fill_down(host: HTMLElement): void {
  host.dispatchEvent(
    new KeyboardEvent("keydown", { key: "d", ctrlKey: true, bubbles: true, cancelable: true }),
  );
}

function type_into(grid: Grid, host: HTMLElement, row: number, key: KeyboardEventInit): void {
  grid.beginEdit(row, 0);
  const input = host.querySelector<HTMLTextAreaElement>(".sheetwrite-editor");
  if (!input) throw new Error("the editor did not open");
  input.value = "a typed text";
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, ...key }));
}

const TOO_LARGE = "too large to make in one step, so nothing was changed";
const SMALL_EDITS = { transactionResourceLimits: { maxEncodedBytes: 400 } };

describe("a refused edit tells the user why, once", () => {
  test("Fill Down over more than one edit can hold", () => {
    const { grid, host, notices } = open(SMALL_EDITS);
    select(grid, area(0, ROWS - 1));
    fill_down(host);
    expect(notices()).toEqual([expect.stringContaining(TOO_LARGE)]);
    expect(grid.store.getCell({ sheet: "s", row: 1, col: 0 }).resolved).toBeNull();
  });

  test("Fill Down into a protected range", () => {
    const { grid, host, notices } = open({}, [TOTALS]);
    select(grid, area(0, 12));
    fill_down(host);
    expect(notices()).toEqual([
      expect.stringContaining("A5:A10 is protected, so nothing was changed."),
    ]);
  });

  test("Fill Down past a protected range, in a grid that keeps the other cells", () => {
    const { grid, host, notices } = open({ mutationPolicy: "partial" }, [TOTALS]);
    select(grid, area(0, 12));
    fill_down(host);
    expect(grid.store.getCell({ sheet: "s", row: 1, col: 0 }).resolved).toBe("a long text");
    expect(notices()).toEqual([
      expect.stringContaining("A5:A10 is protected and was left as it is."),
    ]);
  });

  test("typing into a protected cell", () => {
    const { grid, host, notices } = open({}, [TOTALS]);
    type_into(grid, host, 5, {});
    expect(notices()).toEqual([
      expect.stringContaining("A5:A10 is protected, so nothing was changed."),
    ]);
  });

  test("Ctrl+Enter into more cells than one edit can hold", () => {
    const { grid, host, notices } = open(SMALL_EDITS);
    select(grid, area(0, ROWS - 1));
    type_into(grid, host, 0, { ctrlKey: true });
    expect(notices()).toEqual([expect.stringContaining(TOO_LARGE)]);
  });

  test("moving protected rows", () => {
    const { grid, notices } = open({}, [TOTALS]);
    select(grid, { sheet: "s", start: { row: 5, col: 0 }, end: { row: 5, col: 1 } });
    grid.actions.moveRowDown();
    expect(notices()).toEqual([expect.stringContaining("A5:A10 is protected")]);
  });

  test("inserting cells above a protected range", () => {
    const values = Array.from({ length: ROWS }, (_, row) => (row < 12 ? row : null));
    const { grid, host, notices } = open({ data: { rowCount: ROWS, columns: { a: values } } }, [
      TOTALS,
    ]);
    select(grid, area(1, 1));
    grid.actions.insertCells({ shift: "down" });
    expect(notices()).toEqual([expect.stringContaining("A5:A10 is protected")]);
    expect(host.querySelector("dialog")).toBeNull();
  });

  test("Create Table that is too large for one edit", async () => {
    const { grid, host, notices } = open({ transactionResourceLimits: { maxEncodedBytes: 60 } });
    select(grid, area(0, 12));
    grid.actions.createTable();
    await answerDialog(host, "OK");
    expect(notices()).toEqual([expect.stringContaining(TOO_LARGE)]);
    expect(host.querySelector("dialog")).toBeNull();
  });

  test("a note typed on a protected cell", async () => {
    const { grid, host, notices } = open({}, [TOTALS]);
    select(grid, area(5, 5));
    const editor_added = elementAdded(host, ".sheetwrite-note-editor", HTMLTextAreaElement);
    grid.actions.editNote();
    const editor = await editor_added;
    editor.value = "check this";
    editor.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true }),
    );
    expect(grid.getNote({ sheet: "s", row: 5, col: 0 })).toBeNull();
    expect(notices()).toEqual([expect.stringContaining("A5:A10 is protected")]);
  });

  test("Custom Sort of the view says so in its dialog", async () => {
    const { grid, host, notices } = open({ transactionResourceLimits: { maxEncodedBytes: 60 } });
    select(grid, area(0, 12));
    const dialog_added = elementAdded(host, ".sheetwrite-dialog", HTMLDialogElement);
    grid.actions.customSort();
    const dialog = await dialog_added;
    const column = dialog.querySelector<HTMLButtonElement>("[role=combobox]");
    if (!column) throw new Error("the Sort dialog has no level");
    column.value = "0";
    column.dispatchEvent(new Event("change"));
    const view_only = [...dialog.querySelectorAll("label")].find((label) =>
      label.textContent?.includes("Sort view only"),
    );
    view_only?.querySelector("input")?.click();
    [...dialog.querySelectorAll("button")].find((button) => button.textContent === "OK")?.click();
    expect(dialog.querySelector("[role=alert], [role=status]")?.textContent).toContain(
      "maximum 60",
    );
    expect(notices()).toEqual([]);
  });

  test("undo of an edit whose cells have been locked since", () => {
    const { grid, host, notices } = open({ protectionResolver: () => "allow" }, [TOTALS]);
    type_into(grid, host, 5, {});
    grid.setProtectionResolver(() => "deny");
    grid.undo();
    expect(notices()).toEqual([
      expect.stringContaining("A5:A10 is protected, so nothing was changed."),
    ]);
    expect(grid.store.getCell({ sheet: "s", row: 5, col: 0 }).resolved).toBe("a typed text");
  });

  test("sorting a protected range says so in its own alert", async () => {
    const { grid, host, notices } = open({}, [TOTALS]);
    select(grid, area(0, 12));
    const alert = elementAdded(host, 'dialog[role="alertdialog"]', HTMLDialogElement);
    grid.actions.sort(true);
    expect((await alert).textContent).toContain("Protected range");
    expect(notices()).toEqual([]);
  });

  test("an edit from code tells its caller, not the user", () => {
    const { grid, notices } = open({}, [TOTALS]);
    const result = grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s", row: 5, col: 0 },
          value: { kind: "literal", value: 1 },
        },
      ],
    });
    expect(result.status).toBe("rejected");
    expect(notices()).toEqual([]);
  });
});
