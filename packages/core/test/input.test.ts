import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, Grid, TransactionResourceLimits, Workbook } from "../src/types.js";
import { makeColumnarData, makeWorkbook, mountHost, scrollerOf } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

const mounted: { grid: Grid; store: SheetwriteStore }[] = [];

afterEach(() => {
  for (const { grid, store } of mounted.splice(0)) {
    grid.destroy();
    store.dispose();
  }
  restore_stubs();
});

/** Pointer-capture recorder: happy-dom lacks the capture API entirely. */
interface CaptureLog {
  set: number[];
  released: number[];
}

function stub_capture(scroller: HTMLDivElement): CaptureLog {
  const log: CaptureLog = { set: [], released: [] };
  const captured = new Set<number>();
  Object.assign(scroller, {
    setPointerCapture: (id: number) => {
      log.set.push(id);
      captured.add(id);
    },
    releasePointerCapture: (id: number) => {
      log.released.push(id);
      captured.delete(id);
    },
    hasPointerCapture: (id: number) => captured.has(id),
  });
  return log;
}

function cell_point(
  row: number,
  col: number,
  workbook: Workbook,
): { clientX: number; clientY: number } {
  const sheet = workbook.sheets[0];
  if (!sheet) throw new Error("expected fixture sheet");

  let x = DEFAULT_THEME.rowHeaderWidth;
  for (let c = 0; c < col; c++) x += sheet.columns[c]?.width ?? 0;
  x += (sheet.columns[col]?.width ?? DEFAULT_THEME.rowHeight) / 2;

  const y =
    DEFAULT_THEME.headerHeight + row * DEFAULT_THEME.rowHeight + DEFAULT_THEME.rowHeight / 2;

  return { clientX: x, clientY: y };
}

/** Bottom-right corner of a cell — where the fill handle renders. */
function fill_handle_point(
  row: number,
  col: number,
  workbook: Workbook,
): { clientX: number; clientY: number } {
  const sheet = workbook.sheets[0];
  if (!sheet) throw new Error("expected fixture sheet");

  let x = DEFAULT_THEME.rowHeaderWidth;
  for (let c = 0; c <= col; c++) x += sheet.columns[c]?.width ?? 0;
  const y = DEFAULT_THEME.headerHeight + (row + 1) * DEFAULT_THEME.rowHeight;
  return { clientX: x, clientY: y };
}

type PointerInit = {
  clientX?: number;
  clientY?: number;
  button?: number;
  pointerId?: number;
  pointerType?: string;
};

function pointer(type: string, init: PointerInit): PointerEvent {
  return new PointerEvent(type, {
    button: 0,
    pointerId: 1,
    bubbles: true,
    cancelable: true,
    ...init,
  });
}

function make_grid(
  row_count = 10,
  transaction_resource_limits?: Partial<TransactionResourceLimits>,
  prepare?: (workbook: Workbook) => void,
): {
  grid: Grid;
  store: SheetwriteStore;
  workbook: Workbook;
  scroller: HTMLDivElement;
  host: HTMLDivElement;
  capture: CaptureLog;
} {
  const workbook = makeWorkbook(row_count);
  prepare?.(workbook);
  const store = new SheetwriteStore(workbook, makeColumnarData(row_count), {
    transactionResourceLimits: transaction_resource_limits,
  });
  const host = mountHost();
  const grid = new GridImpl(host, { workbook }, store);
  const scroller = scrollerOf(host);
  const capture = stub_capture(scroller);
  mounted.push({ grid, store });
  return { grid, store, workbook, host, scroller, capture };
}

/** Drag the fill handle of (row, col) to the cell (to_row, to_col) and release it there. */
function fill_drag(
  { scroller, workbook }: { scroller: HTMLDivElement; workbook: Workbook },
  [row, col]: readonly [number, number],
  [to_row, to_col]: readonly [number, number],
): void {
  scroller.dispatchEvent(pointer("pointerdown", fill_handle_point(row, col, workbook)));
  scroller.dispatchEvent(pointer("pointermove", cell_point(to_row, to_col, workbook)));
  scroller.dispatchEvent(pointer("pointerup", cell_point(to_row, to_col, workbook)));
}

describe("presses on the headers", () => {
  const { headerHeight: header, rowHeaderWidth: gutter, rowHeight: row_height } = DEFAULT_THEME;
  const tap = (scroller: HTMLElement, client_x: number, client_y: number): void => {
    for (const type of ["pointerdown", "pointerup"])
      scroller.dispatchEvent(
        pointer(type, { clientX: client_x, clientY: client_y, pointerType: "touch" }),
      );
  };

  it("a tap on the edge between two headers selects one and resizes nothing", () => {
    const { grid, scroller, workbook } = make_grid();
    const width = workbook.sheets[0]?.columns[0]?.width ?? 0;

    tap(scroller, gutter / 2, header + 3 * row_height + 2);
    expect(grid.getSelection()).toMatchObject({ kind: "row", row: 3 });
    tap(scroller, gutter + width - 2, header / 2);
    expect(grid.getSelection()).toMatchObject({ kind: "column", col: 0 });

    expect(grid.getCommandState("undo").disabled).toBe(true);
  });

  it("a finger that drags the edge between two headers still resizes", () => {
    const { scroller, workbook } = make_grid();
    const width = workbook.sheets[0]?.columns[0]?.width ?? 0;
    const at = (client_x: number) => ({
      clientX: client_x,
      clientY: header / 2,
      pointerType: "touch",
    });

    scroller.dispatchEvent(pointer("pointerdown", at(gutter + width)));
    scroller.dispatchEvent(pointer("pointermove", at(gutter + width + 15)));
    scroller.dispatchEvent(pointer("pointermove", at(gutter + width + 40)));
    scroller.dispatchEvent(pointer("pointerup", at(gutter + width + 40)));

    expect(workbook.sheets[0]?.columns[0]?.width).toBe(width + 40);
  });

  it("a double-click on a row number opens no cell", () => {
    const { host, scroller } = make_grid();
    scroller.dispatchEvent(
      new MouseEvent("dblclick", {
        clientX: gutter / 2,
        clientY: header + 2.5 * row_height,
        bubbles: true,
      }),
    );
    expect(host.querySelectorAll(".sheetwrite-editor:not([hidden])").length).toBe(0);
  });
});

describe("pointer input: mouse parity", () => {
  it("keeps a date column's serial when its editor commits unchanged", () => {
    const { grid, store, host } = make_grid(10, undefined, ({ sheets }) => {
      Object.assign(sheets[0]!.columns[1]!, { numberFormat: "yyyy-mm-dd" });
    });
    const cell = { sheet: "s1", row: 0, col: 1 };
    store.applyTransaction({
      patches: [{ op: "set", addr: cell, value: { kind: "literal", value: 45_351 } }],
    });

    grid.beginEdit(0, 1);
    const editor = host.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor");
    if (!editor) throw new Error("cell editor missing");
    // Excel's formula bar shows a date in the short date, whatever its format.
    expect(editor.value).toBe("2/29/2024");
    editor.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(store.getCell(cell).resolved).toBe(45_351);

    grid.beginEdit(0, 1, "45352.5");
    host
      .querySelector("textarea.sheetwrite-editor")
      ?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(store.getCell(cell).resolved).toBe(45_352.5);

    grid.beginEdit(0, 1);
    const timed = host.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor");
    expect(timed?.value).toBe("3/1/2024  12:00:00 PM");
    timed?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(store.getCell(cell).resolved).toBe(45_352.5);
  });

  it("keeps what is typed into a Text-formatted cell as text, as Excel does", () => {
    const { grid, store, host } = make_grid();
    const text = { sheet: "s1", row: 0, col: 1 };
    const number = { sheet: "s1", row: 1, col: 1 };
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: text,
          value: { kind: "literal", value: null },
          style: { numberFormat: { code: "@" } },
        },
      ],
    });
    const type = (row: number, input: string): void => {
      grid.beginEdit(row, 1, input);
      host
        .querySelector("textarea.sheetwrite-editor")
        ?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    };

    type(0, "0123");
    expect(store.getCell(text).resolved).toBe("0123");
    // The entry keeps the cell's format, as in Excel, so the next one is text too.
    expect(store.getCell(text).style).toEqual({ numberFormat: { code: "@" } });
    type(0, "=1+2");
    expect(store.getCell(text).resolved).toBe("=1+2");
    type(1, "0123");
    expect(store.getCell(number).resolved).toBe(123);
  });
});

describe("pointer input: touch policy", () => {
  it("fills through a spill child without dropping the fill or persisting projections in history", () => {
    const { grid, store, scroller, workbook } = make_grid();
    const anchor = { sheet: "s1", row: 1, col: 0 };
    store.applyTransaction({
      patches: [
        {
          op: "clearRange",
          range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 3, col: 0 } },
        },
        { op: "set", addr: anchor, value: { kind: "formula", src: "=SEQUENCE(3)" } },
        { op: "set", addr: { ...anchor, row: 0 }, value: { kind: "literal", value: "filled" } },
      ],
    });
    grid.setSelection({ kind: "cell", addr: { ...anchor, row: 0 } });
    fill_drag({ scroller, workbook }, [0, 0], [2, 0]);

    expect(store.getCell(anchor).resolved).toBe("filled");
    expect(store.getCell({ ...anchor, row: 2 }).resolved).toBe("filled");
    expect(store.getCell({ ...anchor, row: 3 }).resolved).toBeNull();
    grid.undo();
    expect(store.getFormula(anchor)).toBe("=SEQUENCE(3)");
    expect(store.getCell({ ...anchor, row: 2 }).resolved).toBe(2);
    grid.redo();
    expect(store.getCell({ ...anchor, row: 2 }).resolved).toBe("filled");
  });

  it("continues a number series to the right and copies the source format, as Excel does", () => {
    const { grid, store, scroller, workbook } = make_grid();
    const at = (col: number) => ({ sheet: "s1", row: 1, col });
    store.applyTransaction({
      patches: [
        { op: "set", addr: at(0), value: { kind: "literal", value: 1 } },
        {
          op: "set",
          addr: at(1),
          value: { kind: "literal", value: 2 },
          style: { font: { bold: true } },
        },
      ],
    });
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 1, col: 0 }, end: { row: 1, col: 1 } },
    });

    fill_drag({ scroller, workbook }, [1, 1], [1, 2]);

    expect(store.getCell(at(2)).resolved).toBe(3);
    expect(store.getCell(at(2)).style?.font?.bold).toBeUndefined();
    grid.setSelection({ kind: "cell", addr: at(1) });
    fill_drag({ scroller, workbook }, [1, 1], [3, 1]);
    expect(store.getCell({ sheet: "s1", row: 3, col: 1 }).style?.font?.bold).toBe(true);
  });

  describe("fill handle feedback", () => {
    const original_raf = globalThis.requestAnimationFrame;
    beforeEach(() => {
      // Paint the overlay at once, so the tip and the button are observable.
      globalThis.requestAnimationFrame = ((callback: FrameRequestCallback): number => {
        callback(0);
        return 0;
      }) as typeof globalThis.requestAnimationFrame;
    });
    afterEach(() => {
      globalThis.requestAnimationFrame = original_raf;
    });

    const at = (row: number) => ({ sheet: "s1", row, col: 1 });
    /** Choose `label` from the Auto Fill Options button. */
    const choose = (host: HTMLElement, label: string): void => {
      host.querySelector<HTMLElement>(".sheetwrite-auto-fill-options")?.click();
      const rows = host.querySelectorAll<HTMLElement>(".sheetwrite-context-menu-item");
      [...rows].find((row) => row.textContent === label)?.click();
    };

    it("fills only the rows a filter shows, from the fill handle, as Excel does", () => {
      const { grid, store, scroller, workbook, host } = make_grid();
      // Tokyo is in sheet rows 1, 4 and 7, which the view shows as rows 0 to 2.
      grid.setColumnFilter(2, { kind: "values", values: ["Tokyo"] });
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 1 } });

      fill_drag({ scroller, workbook }, [0, 1], [2, 1]);
      // Release hides the value tip of the drag.
      expect(host.querySelector<HTMLElement>(".sheetwrite-fill-tip")?.hidden).toBe(true);

      // One number copies, as in Excel; the hidden rows between keep their values.
      expect([1, 2, 3, 4, 5, 6, 7].map((row) => store.getCell(at(row)).resolved)).toEqual([
        10.5, 20.5, 30.5, 10.5, 50.5, 60.5, 10.5,
      ]);
    });

    // A typed #N/A is an error value in Excel, and a fill copies it as one. The
    // editor opens it as typed, not as text behind an apostrophe.
    it("fills a typed error constant down as the error, and edits it as typed", () => {
      const { grid, store, scroller, workbook } = make_grid();
      store.applyTransaction({
        patches: [{ op: "set", addr: at(1), value: { kind: "error", error: "#N/A" } }],
      });
      grid.setSelection({ kind: "cell", addr: at(1) });

      fill_drag({ scroller, workbook }, [1, 1], [3, 1]);

      expect([2, 3].map((row) => store.getCell(at(row)).error)).toEqual(["#N/A", "#N/A"]);
      expect(grid.getCellInput(1, 1)?.text).toBe("#N/A");
    });

    // Excel draws only the dashed outline and the tip while the handle drags,
    // never the new values over the cells' own.
    it("shows the value the last new cell will get in a tip, and none in the cells, while the fill handle drags", () => {
      const { grid, store, scroller, workbook, host } = make_grid();
      store.applyTransaction({
        patches: [
          { op: "set", addr: at(1), value: { kind: "literal", value: 10 } },
          { op: "set", addr: at(2), value: { kind: "literal", value: 20 } },
        ],
      });
      grid.setSelection({
        kind: "range",
        range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 2, col: 1 } },
      });
      const canvases = host.querySelectorAll("canvas").length;

      scroller.dispatchEvent(pointer("pointerdown", fill_handle_point(2, 1, workbook)));
      scroller.dispatchEvent(pointer("pointermove", cell_point(7, 1, workbook)));
      // Rows 4 to 8 get 30 to 70; the tip shows the last, and nothing draws over the cells.
      const tip = host.querySelector<HTMLElement>("[role=tooltip].sheetwrite-fill-tip");
      expect(tip?.textContent).toBe("70");
      expect(tip?.hidden).toBe(false);
      expect(host.querySelectorAll("canvas").length).toBe(canvases);

      // Esc ends the drag without filling, as in Excel.
      host.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
      );
      expect(tip?.hidden).toBe(true);
      scroller.dispatchEvent(pointer("pointerup", cell_point(7, 1, workbook)));
      expect(store.getCell(at(7)).resolved).toBe(70.5);
    });

    describe("data validation, as Excel's fill copies it", () => {
      const list = (id: string, row: number, col: number, values: string[]): DocumentOp => ({
        op: "setValidationRule",
        sheet: "s1",
        rule: {
          id,
          range: { sheet: "s1", start: { row, col }, end: { row, col } },
          condition: { kind: "list", values },
          policy: "reject",
        },
      });
      /** The conditions of the rules over a cell. */
      const rules_at = (store: SheetwriteStore, row: number, col = 1): unknown[] =>
        (store.getWorkbook().sheets[0]?.validationRules ?? [])
          .filter(
            ({ range }) =>
              range.start.row <= row &&
              row <= range.end.row &&
              range.start.col <= col &&
              col <= range.end.col,
          )
          .map((rule) => rule.condition);
      const fruit = { kind: "list", values: ["Apple", "Pear"] };
      const other = { kind: "list", values: ["X", "Y"] };
      const key = (host: HTMLElement, key: string): void => {
        host.dispatchEvent(
          new KeyboardEvent("keydown", { key, ctrlKey: true, bubbles: true, cancelable: true }),
        );
      };

      it("gives the filled cells the source's rule in place of their own, with the fill handle, Ctrl+D and Ctrl+R", () => {
        const { grid, store, scroller, workbook, host } = make_grid();
        store.applyTransaction({
          patches: [
            { op: "set", addr: at(1), value: { kind: "literal", value: "Apple" } },
            list("fruit", 1, 1, ["Apple", "Pear"]),
            list("other", 2, 1, ["X", "Y"]),
          ],
        });
        grid.setSelection({ kind: "cell", addr: at(1) });

        fill_drag({ scroller, workbook }, [1, 1], [3, 1]);
        // The filled value lands although B3's old rule refused it, as in Excel.
        expect([2, 3].map((row) => store.getCell(at(row)).resolved)).toEqual(["Apple", "Apple"]);
        expect([1, 2, 3].map((row) => rules_at(store, row))).toEqual([[fruit], [fruit], [fruit]]);

        grid.setSelection({
          kind: "range",
          range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 5, col: 1 } },
        });
        key(host, "d");
        expect([4, 5].map((row) => rules_at(store, row))).toEqual([[fruit], [fruit]]);

        grid.setSelection({
          kind: "range",
          range: { sheet: "s1", start: { row: 1, col: 1 }, end: { row: 1, col: 2 } },
        });
        key(host, "r");
        expect(rules_at(store, 1, 2)).toEqual([fruit]);

        grid.actions.undo();
        expect(rules_at(store, 1, 2)).toEqual([]);
      });

      it("keeps the target's rules only for Fill Formatting Only", () => {
        const { grid, store, scroller, workbook, host } = make_grid();
        store.applyTransaction({
          patches: [
            { op: "set", addr: at(1), value: { kind: "literal", value: "Apple" } },
            list("fruit", 1, 1, ["Apple", "Pear"]),
            list("other", 2, 1, ["X", "Y"]),
          ],
        });
        grid.setSelection({ kind: "cell", addr: at(1) });
        const before = store.getCell(at(2)).resolved;

        fill_drag({ scroller, workbook }, [1, 1], [2, 1]);
        // Verified in Excel 16.0.20625: a cell's validation goes with its
        // value, not its formats.
        choose(host, "Fill Without Formatting");
        expect([store.getCell(at(2)).resolved, rules_at(store, 2)]).toEqual(["Apple", [fruit]]);
        choose(host, "Fill Formatting Only");
        expect([store.getCell(at(2)).resolved, rules_at(store, 2)]).toEqual([before, [other]]);
      });
    });

    it("redoes a fill from the Auto Fill Options button as one undo step", () => {
      const { grid, store, scroller, workbook, host } = make_grid();
      store.applyTransaction({
        patches: [
          {
            op: "set",
            addr: at(1),
            value: { kind: "literal", value: 10 },
            style: { font: { bold: true } },
          },
        ],
      });
      grid.setSelection({ kind: "cell", addr: at(1) });
      const before = [2, 3, 4].map((row) => store.getCell(at(row)).resolved);

      fill_drag({ scroller, workbook }, [1, 1], [4, 1]);
      // One number is copied; Fill Series counts it up instead.
      expect(store.getCell(at(4)).resolved).toBe(10);
      const button = host.querySelector<HTMLButtonElement>(".sheetwrite-auto-fill-options");
      expect(button?.hidden).toBe(false);
      expect(button?.getAttribute("aria-label")).toBe("Auto Fill Options");

      choose(host, "Fill Series");
      expect([2, 3, 4].map((row) => store.getCell(at(row)).resolved)).toEqual([11, 12, 13]);
      expect(store.getCell(at(4)).style?.font?.bold).toBe(true);

      choose(host, "Fill Formatting Only");
      expect([2, 3, 4].map((row) => store.getCell(at(row)).resolved)).toEqual(before);
      expect(store.getCell(at(4)).style?.font?.bold).toBe(true);

      choose(host, "Fill Without Formatting");
      expect(store.getCell(at(4)).resolved).toBe(10);
      expect(store.getCell(at(4)).style?.font?.bold).toBeUndefined();

      grid.actions.undo();
      expect([2, 3, 4].map((row) => store.getCell(at(row)).resolved)).toEqual(before);
      expect(store.getCell(at(4)).style?.font?.bold).toBeUndefined();
      // Another edit ends the offer.
      expect(button?.hidden).toBe(true);
    });
  });

  it("fills down as far as the next column's data on a fill-handle double-click", () => {
    const { grid, store, scroller, workbook, host } = make_grid();
    store.applyTransaction({
      patches: [
        {
          op: "clearRange",
          range: { sheet: "s1", start: { row: 1, col: 2 }, end: { row: 9, col: 2 } },
        },
        {
          op: "clearRange",
          range: { sheet: "s1", start: { row: 7, col: 1 }, end: { row: 9, col: 1 } },
        },
      ],
    });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 2 } });

    const handle = fill_handle_point(0, 2, workbook);
    scroller.dispatchEvent(new MouseEvent("dblclick", { ...handle, bubbles: true }));

    expect(store.getCell({ sheet: "s1", row: 6, col: 2 }).resolved).toBe("Phnom Penh");
    expect(store.getCell({ sheet: "s1", row: 7, col: 2 }).resolved).toBeNull();
    expect(host.querySelector("textarea.sheetwrite-editor")).toBeNull();
  });

  it("refuses a paste wider than a sheet with a plain message, and resolves", async () => {
    const { grid, host } = make_grid();
    // One row of 16,385 cells, one more than a paste may have.
    const text = "\t".repeat(16_384);
    const clipboard = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        read: () =>
          Promise.resolve([
            {
              types: ["text/plain"],
              getType: () => Promise.resolve(new Blob([text], { type: "text/plain" })),
            },
          ]),
      },
    });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
    const status = () =>
      [...host.querySelectorAll(".sheetwrite-notice-message")].at(-1)?.textContent;
    const message =
      "Nothing was pasted: this paste has 16,385 columns, and a paste can have at most 16,384.";

    expect(await grid.actions.paste()).toBe("rejected");
    expect(status()).toBe(message);
    expect(await grid.actions.pasteSpecial({ paste: "values" })).toBe("rejected");
    expect(await grid.actions.pasteValues()).toBe("rejected");
    expect(status()).toBe(message);
    if (clipboard) Object.defineProperty(navigator, "clipboard", clipboard);
    else Reflect.deleteProperty(navigator, "clipboard");
  });

  it("clears contents with Delete and keeps the cells' formats, as Excel does, in a merge too", () => {
    const { grid, store, host } = make_grid();
    const cell = (row: number, col: number) => ({ sheet: "s1", row, col });
    const style = { numberFormat: { code: "0%" }, font: { bold: true } };
    store.applyTransaction({
      patches: [
        { op: "set", addr: cell(1, 1), value: { kind: "literal", value: 0.15 }, style },
        { op: "set", addr: cell(4, 1), value: { kind: "literal", value: 0.5 }, style },
        { op: "addMerge", sheet: "s1", merge: { r0: 4, c0: 1, r1: 5, c1: 2 } },
      ],
    });
    const press = (): void => {
      host.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Delete", bubbles: true, cancelable: true }),
      );
    };

    grid.setSelection({ kind: "cell", addr: cell(1, 1) });
    press();
    expect(store.getCell(cell(1, 1))).toMatchObject({ resolved: null, style });

    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 3, col: 1 }, end: { row: 5, col: 2 } },
    });
    press();
    expect(store.getCell(cell(4, 1))).toMatchObject({ resolved: null, style });
  });

  it("copies the top row and its format into the selection with Ctrl+D", () => {
    const { grid, store, host } = make_grid();
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 1 },
          value: { kind: "formula", src: "=A1" },
          style: { font: { bold: true } },
        },
      ],
    });
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 2, col: 1 } },
    });
    host.dispatchEvent(
      new KeyboardEvent("keydown", { key: "d", ctrlKey: true, bubbles: true, cancelable: true }),
    );

    expect(store.getFormula({ sheet: "s1", row: 2, col: 1 })).toBe("=A3");
    expect(store.getCell({ sheet: "s1", row: 2, col: 1 }).style?.font?.bold).toBe(true);
  });

  it.each([
    { row: 3, col: 1, formula: "=A4" },
    { row: 0, col: 1, formula: "=A1" },
    { row: 1, col: 2, formula: "=B2" },
  ])("shifts a copied formula when filling toward $row,$col", ({ row, col, formula }) => {
    const { grid, store, scroller, workbook } = make_grid();
    const source = { sheet: "s1", row: 1, col: 1 };
    const target = { sheet: "s1", row, col };
    const before = store.getCell(target);
    store.applyTransaction({
      patches: [{ op: "set", addr: source, value: { kind: "formula", src: "=A2" } }],
    });
    grid.setSelection({ kind: "cell", addr: source });

    fill_drag({ scroller, workbook }, [1, 1], [row, col]);

    expect(store.getFormula(target)).toBe(formula);
    expect(store.getFormula(source)).toBe("=A2");
    grid.actions.undo();
    expect(store.getCell(target)).toEqual(before);
    grid.actions.redo();
    expect(store.getFormula(target)).toBe(formula);
  });

  it("fills 20,000 cells under default limits and restores them with one undo", () => {
    const target_row = 20_000;
    const { grid, store, scroller, workbook } = make_grid(target_row + 1);
    // The city column holds plain text, which a fill copies; names end in a number and count.
    const target = { sheet: "s1", row: target_row, col: 2 };
    const before = store.getCell(target).resolved;
    const source = store.getCell({ ...target, row: 0 }).resolved;
    const first_before = store.getCell({ ...target, row: 1 }).resolved;
    grid.setSelection({ kind: "cell", addr: { ...target, row: 0 } });

    fill_drag({ scroller, workbook }, [0, 2], [target_row, 2]);
    expect(store.getCell(target).resolved).toBe(source);

    grid.actions.undo();
    expect(store.getCell(target).resolved).toBe(before);
    expect(store.getCell({ ...target, row: 1 }).resolved).toBe(first_before);
    grid.actions.redo();
    expect(store.getCell(target).resolved).toBe(source);
  });

  it("rejects an over-byte-budget bulk fill without changing cells or selection", () => {
    const { grid, store, scroller, workbook } = make_grid(20, { maxEncodedBytes: 128 });
    const selection = { kind: "cell" as const, addr: { sheet: "s1", row: 0, col: 0 } };
    const target = { sheet: "s1", row: 19, col: 0 };
    const before = store.getCell(target).resolved;
    const rejected: string[] = [];
    grid.on("mutation-rejected", ({ issues }) => {
      for (const issue of issues) {
        if (issue.kind === "resource-limit") rejected.push(issue.resource);
      }
    });
    grid.setSelection(selection);

    fill_drag({ scroller, workbook }, [0, 0], [19, 0]);

    expect(rejected).toEqual(["encoded-bytes"]);
    expect(store.getCell(target).resolved).toBe(before);
    expect(grid.getSelection()).toEqual(selection);
  });
});

// Excel copies and fills the rows hidden with Hide Rows; only the rows a
// filter hides stay out ("Copy visible cells only").
describe("rows hidden by hand, as Excel's copy and fill take them", () => {
  /** B1:B6 hold 1, 2 and blanks, C1 holds x, and row 3 is hidden. */
  function hidden_row_grid(): ReturnType<typeof make_grid> {
    const harness = make_grid();
    const set = (row: number, col: number, value: number | string | null): DocumentOp => ({
      op: "set",
      addr: { sheet: "s1", row, col },
      value: { kind: "literal", value },
    });
    harness.store.applyTransaction({
      patches: [
        ...[0, 1, 2, 3, 4, 5].flatMap((row) => [
          set(row, 1, row < 2 ? row + 1 : null),
          set(row, 2, row === 0 ? "x" : null),
        ]),
      ],
    });
    harness.grid.actions.hideRows([2]);
    return harness;
  }
  const value = (store: SheetwriteStore, row: number, col: number) =>
    store.getCell({ sheet: "s1", row, col }).resolved;
  const select = (grid: Grid, r0: number, c0: number, r1: number, c1: number): void => {
    grid.setSelection({
      kind: "range",
      range: { sheet: "s1", start: { row: r0, col: c0 }, end: { row: r1, col: c1 } },
    });
  };
  const ctrl = (host: HTMLElement, key: string): void => {
    host.dispatchEvent(
      new KeyboardEvent("keydown", { key, ctrlKey: true, bubbles: true, cancelable: true }),
    );
  };

  it("copies the hidden row with the rows around it", async () => {
    const { grid, store } = hidden_row_grid();
    let written: Record<string, Blob> = {};
    Object.defineProperty(globalThis, "ClipboardItem", {
      configurable: true,
      value: class {
        constructor(entries: Record<string, Blob>) {
          written = entries;
        }
      },
    });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { write: () => Promise.resolve() },
    });
    store.applyTransaction({
      patches: [2, 3].map((row) => ({
        op: "set" as const,
        addr: { sheet: "s1", row, col: 1 },
        value: { kind: "literal" as const, value: row + 1 },
      })),
    });
    // View rows 0 to 2 are sheet rows 1, 2 and 4: B3 is hidden between them.
    select(grid, 0, 1, 2, 1);
    expect(await grid.actions.copy()).toBe("done");
    expect(await written["text/plain"]?.text()).toBe("1\r\n2\r\n3\r\n4");
  });

  it("fills the hidden row with the fill handle, Ctrl+D and Ctrl+R, a series counting through it", () => {
    const { grid, store, scroller, workbook, host } = hidden_row_grid();
    select(grid, 0, 1, 1, 1);
    // Drag B1:B2's handle to view row 3, sheet row 5.
    fill_drag({ scroller, workbook }, [1, 1], [3, 1]);
    expect([2, 3, 4].map((row) => value(store, row, 1))).toEqual([3, 4, 5]);

    select(grid, 0, 2, 3, 2);
    ctrl(host, "d");
    expect([1, 2, 3, 4].map((row) => value(store, row, 2))).toEqual(["x", "x", "x", "x"]);

    select(grid, 0, 1, 3, 2);
    ctrl(host, "r");
    expect([0, 1, 2, 3, 4].map((row) => value(store, row, 2))).toEqual([1, 2, 3, 4, 5]);
  });
});

/** Where a drag of the first column's or row's border starts, and 40 px past it. */
function resize_drag(axis: "column" | "row") {
  const original = axis === "column" ? 160 : DEFAULT_THEME.rowHeight;
  const start =
    axis === "column"
      ? { clientX: DEFAULT_THEME.rowHeaderWidth + original, clientY: 10 }
      : { clientX: 10, clientY: DEFAULT_THEME.headerHeight + original };
  const end =
    axis === "column"
      ? { ...start, clientX: start.clientX + 40 }
      : { ...start, clientY: start.clientY + 40 };
  return { original, start, end };
}

describe("pointer input: drag lifecycle", () => {
  it.each(["pointercancel", "a structure change"] as const)(
    "abandons a fill drag on %s and commits nothing, then or on a later release",
    (ending) => {
      const { grid, store, scroller, workbook, capture } = make_grid();
      grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 1 } });
      const before = store.getCell({ sheet: "s1", row: 1, col: 1 }).resolved;
      scroller.dispatchEvent(pointer("pointerdown", fill_handle_point(0, 1, workbook)));
      scroller.dispatchEvent(pointer("pointermove", cell_point(2, 1, workbook)));
      if (ending === "pointercancel") {
        scroller.dispatchEvent(pointer("pointercancel", cell_point(2, 1, workbook)));
      } else grid.setColumnWidth(0, 200);
      scroller.dispatchEvent(pointer("pointerup", cell_point(3, 1, workbook)));
      expect(store.getCell({ sheet: "s1", row: 1, col: 1 }).resolved).toBe(before);
      expect(capture.released).toEqual([1]);
    },
  );
  for (const axis of ["column", "row"] as const) {
    it(`${axis} resize previews without mutations and commits one undoable change`, () => {
      const { grid, store, scroller } = make_grid();
      const { original, start, end } = resize_drag(axis);
      const dimension = () =>
        axis === "column"
          ? store.getWorkbook().sheets[0]?.columns[0]?.width
          : (store.getWorkbook().sheets[0]?.rowHeights?.get(0) ?? DEFAULT_THEME.rowHeight);
      const changes: string[] = [];
      grid.on("change", (event) => changes.push(event.commitReason));
      scroller.dispatchEvent(pointer("pointerdown", start));
      scroller.dispatchEvent(pointer("pointermove", end));
      scroller.dispatchEvent(pointer("pointermove", end));
      expect(dimension()).toBe(original);
      expect(changes).toEqual([]);
      scroller.dispatchEvent(pointer("pointerup", end));
      expect(dimension()).toBe(original + 40);
      expect(changes).toEqual(["structure"]);
      grid.undo();
      expect(dimension()).toBe(original);
    });

    for (const termination of [
      "pointercancel",
      "lostpointercapture",
      "read-only",
      "protection",
    ] as const) {
      it(`${axis} resize restores geometry on ${termination}`, () => {
        const { grid, scroller, capture } = make_grid();
        const { start, end } = resize_drag(axis);
        if (termination === "protection") {
          grid.setProtectedRange({
            id: "deny-resize",
            ranges: [{ sheet: "s1", start: { row: 0, col: 0 }, end: { row: 9, col: 2 } }],
          });
          grid.setProtectionResolver(() => "deny");
        }
        const changes: string[] = [];
        grid.on("change", (event) => changes.push(event.commitReason));
        grid.on("mutation-rejected", ({ issues }) =>
          changes.push(...issues.map((issue) => issue.kind)),
        );
        scroller.dispatchEvent(pointer("pointerdown", start));
        scroller.dispatchEvent(pointer("pointermove", end));
        if (termination === "read-only") grid.setReadOnly(true);
        else if (termination !== "protection") scroller.dispatchEvent(pointer(termination, end));
        scroller.dispatchEvent(pointer("pointerup", end));
        expect(changes).toEqual(termination === "protection" ? ["protection"] : []);
        expect(capture.released).toEqual([1]);
        const address = grid.getCellAtPoint(
          axis === "column" ? start.clientX + 10 : DEFAULT_THEME.rowHeaderWidth + 20,
          axis === "row" ? start.clientY + 10 : DEFAULT_THEME.headerHeight + 10,
        );
        expect(axis === "column" ? address?.col : address?.row).toBe(1);
      });
    }
  }

  it("ignores another pointerdown before it can replace selection or capture", () => {
    const { grid, scroller, workbook, capture } = make_grid();
    scroller.dispatchEvent(pointer("pointerdown", cell_point(0, 0, workbook)));
    scroller.dispatchEvent(pointer("pointerdown", { ...cell_point(4, 2, workbook), pointerId: 2 }));
    scroller.dispatchEvent(pointer("pointermove", cell_point(2, 1, workbook)));
    scroller.dispatchEvent(pointer("pointerup", cell_point(2, 1, workbook)));
    expect(grid.getSelection()).toMatchObject({
      kind: "range",
      range: { start: { row: 0, col: 0 }, end: { row: 2, col: 1 } },
    });
    expect(capture.set).toEqual([1]);
    expect(capture.released).toEqual([1]);
  });

  it("ends a cancelled formula reference span before the next pick", () => {
    const { grid, host, scroller, workbook } = make_grid();
    grid.beginEdit(0, 0, "=");
    const editor = host.querySelector<HTMLTextAreaElement>("textarea.sheetwrite-editor");
    if (!editor) throw new Error("formula editor missing");
    scroller.dispatchEvent(pointer("pointerdown", cell_point(1, 1, workbook)));
    scroller.dispatchEvent(pointer("pointercancel", cell_point(1, 1, workbook)));
    editor.value += "+";
    editor.setSelectionRange(editor.value.length, editor.value.length);
    scroller.dispatchEvent(pointer("pointerdown", cell_point(2, 2, workbook)));
    scroller.dispatchEvent(pointer("pointerup", cell_point(2, 2, workbook)));
    expect(editor.value).toBe("=B2+C3");
  });
});
describe("pointer input: headers", () => {
  it("selects rows by clicking and dragging the row numbers, as in Excel", () => {
    const { grid, scroller } = make_grid();
    const row_point = (row: number) => ({
      clientX: DEFAULT_THEME.rowHeaderWidth / 2,
      clientY: DEFAULT_THEME.headerHeight + (row + 0.5) * DEFAULT_THEME.rowHeight,
    });

    scroller.dispatchEvent(pointer("pointerdown", row_point(2)));
    expect(grid.getSelection()).toEqual({ kind: "row", sheet: "s1", row: 2 });
    scroller.dispatchEvent(pointer("pointermove", row_point(4)));
    scroller.dispatchEvent(pointer("pointerup", row_point(4)));
    expect(grid.getSelection()).toEqual({
      kind: "range",
      // Whole rows run to the grid's last column, which includes empty display columns.
      range: { sheet: "s1", start: { row: 2, col: 0 }, end: { row: 4, col: expect.any(Number) } },
    });
  });
});

describe("keyboard whole-axis selection", () => {
  it("selects the focused column with Ctrl+Space", () => {
    const { grid, host } = make_grid();
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 3, col: 1 } });

    const event = new KeyboardEvent("keydown", {
      key: " ",
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    host.dispatchEvent(event);

    expect(event.defaultPrevented).toBe(true);
    // As in Excel, the active cell stays where it was.
    expect(grid.getSelection()).toEqual({
      kind: "column",
      sheet: "s1",
      col: 1,
      active: { sheet: "s1", row: 3, col: 1 },
    });
  });
});
