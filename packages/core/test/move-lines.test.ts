import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellAddress, DocumentOp } from "../src/types.js";
import { elementAdded, makeColumnarData, makeWorkbook, mountHost, scrollerOf } from "./fixtures.js";

const { headerHeight: HEADER, rowHeight: ROW, rowHeaderWidth: GUTTER } = DEFAULT_THEME;

let restore_stubs: () => void;
let grid: GridImpl;
let store: SheetwriteStore;
let host: HTMLDivElement;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(() => {
  grid.destroy();
  store.dispose();
  host.remove();
  restore_stubs();
});

function mount(row_count = 10): void {
  const workbook = makeWorkbook(row_count);
  store = new SheetwriteStore(workbook, makeColumnarData(row_count));
  host = mountHost();
  grid = new GridImpl(host, { workbook }, store);
  const scroller = scrollerOf(host);
  Object.defineProperty(scroller, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(scroller, "clientHeight", { value: 400, configurable: true });
}

const at = (row: number, col = 0): CellAddress => ({ sheet: "s1", row, col });

/** Select whole rows as a user does, by a drag across their numbers. */
function select_rows(first: number, last: number): void {
  const scroller = scrollerOf(host);
  pointer(scroller, "pointerdown", GUTTER / 2, HEADER + (first + 0.5) * ROW);
  pointer(scroller, "pointermove", GUTTER / 2, HEADER + (last + 0.5) * ROW);
  pointer(scroller, "pointerup", GUTTER / 2, HEADER + (last + 0.5) * ROW);
}

function selected_rows(): [first: number, last: number] | null {
  const selection = grid.getSelection();
  if (selection?.kind === "row") return [selection.row, selection.row];
  return selection?.kind === "range" ? [selection.range.start.row, selection.range.end.row] : null;
}

/** The customers' numbers down column A, which name the rows wherever they move; NaN for a blank row. */
function order(count = 10): number[] {
  return Array.from({ length: count }, (_, row) =>
    Number(String(store.getCell(at(row)).resolved).replace("Customer ", "")),
  );
}

function frame(): Promise<number> {
  return new Promise((resolve) => requestAnimationFrame(resolve));
}

/** The move grip once the lazy UI is here, after a frame that places it. */
async function grip(): Promise<HTMLElement> {
  host.dispatchEvent(new Event("pointerover"));
  const element = await elementAdded(host, ".sheetwrite-move-grip", HTMLDivElement);
  await frame();
  await frame();
  return element;
}

function pointer(target: HTMLElement, type: string, x: number, y: number): void {
  target.dispatchEvent(
    new PointerEvent(type, {
      clientX: x,
      clientY: y,
      pointerId: 1,
      pointerType: "mouse",
      button: 0,
      bubbles: true,
      cancelable: true,
    }),
  );
}

describe("the move grip", () => {
  it("drops the selected rows where the line shows them, as one undo step", async () => {
    mount();
    select_rows(1, 2);
    const handle = await grip();
    expect(handle.hidden).toBe(false);

    pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
    pointer(handle, "pointermove", GUTTER - 5, HEADER + 6 * ROW - 3);
    const line = host.querySelector<HTMLElement>(".sheetwrite-move-line");
    expect([line?.hidden, line?.style.top]).toEqual([false, `${HEADER + 6 * ROW}px`]);
    pointer(handle, "pointerup", GUTTER - 5, HEADER + 6 * ROW - 3);

    expect(order()).toEqual([0, 3, 4, 5, 1, 2, 6, 7, 8, 9]);
    expect(selected_rows()).toEqual([4, 5]);
    expect(line?.hidden).toBe(true);

    grid.undo();
    expect(order()).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(grid.getCommandState("undo").disabled).toBe(true);
  });

  it("changes nothing on Escape or on a drop at its own place", async () => {
    mount();
    select_rows(1, 2);
    const handle = await grip();

    pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
    pointer(handle, "pointermove", GUTTER - 5, HEADER + 6 * ROW);
    host.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    pointer(handle, "pointerup", GUTTER - 5, HEADER + 6 * ROW);

    pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
    pointer(handle, "pointermove", GUTTER - 5, HEADER + 6 * ROW);
    pointer(handle, "pointermove", GUTTER - 5, HEADER + 3 * ROW);
    pointer(handle, "pointerup", GUTTER - 5, HEADER + 3 * ROW);

    expect(order()).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(grid.getCommandState("undo").disabled).toBe(true);
  });

  it.each([
    {
      change: "inserts a row above",
      theirs: { op: "addRows", sheet: "s1", at: 0, count: 1 },
      moved: [NaN, 0, 3, 4, 5, 1, 2, 6, 7, 8, 9],
      undone: [NaN, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    },
    {
      change: "moves another row to the top",
      theirs: { op: "moveRows", sheet: "s1", from: 8, count: 1, to: 0 },
      moved: [8, 0, 3, 4, 5, 1, 2, 6, 7, 9],
      undone: [8, 0, 1, 2, 3, 4, 5, 6, 7, 9],
    },
  ] satisfies {
    change: string;
    theirs: DocumentOp;
    moved: number[];
    undone: number[];
  }[])(
    "undo takes back only the dragged rows after someone else $change",
    async ({ theirs, moved, undone }) => {
      mount();
      select_rows(1, 2);
      const handle = await grip();
      pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
      pointer(handle, "pointermove", GUTTER - 5, HEADER + 6 * ROW);
      pointer(handle, "pointerup", GUTTER - 5, HEADER + 6 * ROW);

      expect(grid.applyRemoteOperations([theirs]).status).toBe("applied");
      expect(order(moved.length)).toEqual(moved);

      grid.undo();
      expect(order(undone.length)).toEqual(undone);
    },
  );

  describe("while someone else edits the sheet", () => {
    const rows_op = { sheet: "s1", count: 1 } as const;
    const kept = 10;

    it.each<{ change: string; theirs: DocumentOp[]; line: number | null; after: number[] }>([
      {
        change: "a row inserted at the top",
        theirs: [{ op: "addRows", ...rows_op, at: 0 }],
        // The pointer stays, so the block lands one of the sheet's rows earlier.
        line: 6,
        after: [NaN, 0, 3, 4, 1, 2, 5, 6, 7, 8],
      },
      {
        change: "the dragged rows moved down",
        theirs: [{ op: "moveRows", ...rows_op, count: 2, from: 1, to: 7 }],
        line: 6,
        after: [0, 3, 4, 5, 6, 7, 1, 2, 8, 9].slice(0, kept),
      },
      {
        change: "one of the dragged rows deleted",
        theirs: [{ op: "removeRows", ...rows_op, at: 2 }],
        line: 6,
        after: [0, 3, 4, 5, 6, 1, 7, 8, 9],
      },
      {
        change: "the dragged rows deleted",
        theirs: [{ op: "removeRows", ...rows_op, count: 2, at: 1 }],
        line: null,
        after: [0, 3, 4, 5, 6, 7, 8, 9],
      },
      {
        change: "a row inserted between the dragged ones",
        theirs: [{ op: "addRows", ...rows_op, at: 2 }],
        line: null,
        after: [0, 1, NaN, 2, 3, 4, 5, 6, 7, 8],
      },
    ])("moves only the dragged rows after $change", async ({ theirs, line, after }) => {
      mount();
      select_rows(1, 2);
      const handle = await grip();
      const y = HEADER + 6 * ROW;
      pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
      pointer(handle, "pointermove", GUTTER - 5, y);

      expect(grid.applyRemoteOperations(theirs).status).toBe("applied");
      const drawn = host.querySelector<HTMLElement>(".sheetwrite-move-line");
      expect(drawn?.hidden ? null : drawn?.style.top).toBe(
        line === null ? null : `${HEADER + line * ROW}px`,
      );

      pointer(handle, "pointerup", GUTTER - 5, y);
      expect(order(after.length)).toEqual(after);
    });
  });

  it("offers no place to rows that hold only part of a merged cell, and says why", async () => {
    mount();
    const merge = { r0: 2, c0: 1, r1: 4, c1: 2 };
    store.applyTransaction({ patches: [{ op: "addMerge", sheet: "s1", merge }] });
    select_rows(2, 2);
    const handle = await grip();

    pointer(handle, "pointerdown", GUTTER - 5, HEADER + 2.5 * ROW);
    pointer(handle, "pointermove", GUTTER - 5, HEADER + 8 * ROW);
    expect(host.querySelector<HTMLElement>(".sheetwrite-move-line")?.hidden).toBe(true);
    pointer(handle, "pointerup", GUTTER - 5, HEADER + 8 * ROW);

    expect(order()).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(store.getWorkbook().sheets[0]?.merges).toMatchObject([merge]);
    expect(host.querySelector(".sheetwrite-notice-message")?.textContent).toBe(
      "We can't do that to a merged cell.",
    );
  });

  it("moves a whole merged cell with its rows", () => {
    mount();
    const merge = { r0: 2, c0: 1, r1: 4, c1: 2 };
    store.applyTransaction({ patches: [{ op: "addMerge", sheet: "s1", merge }] });
    select_rows(2, 4);
    grid.actions.moveRowDown();
    expect(store.getWorkbook().sheets[0]?.merges).toMatchObject([{ r0: 3, c0: 1, r1: 5, c1: 2 }]);
  });

  it("a second pointer on the dots leaves the running drag alone", async () => {
    mount();
    select_rows(1, 2);
    const handle = await grip();
    pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
    pointer(handle, "pointermove", GUTTER - 5, HEADER + 6 * ROW);
    pointer(handle, "pointerdown", GUTTER - 5, HEADER + 1.5 * ROW);
    pointer(handle, "pointerup", GUTTER - 5, HEADER + 6 * ROW);
    expect(order()).toEqual([0, 3, 4, 5, 1, 2, 6, 7, 8, 9]);
  });

  it("drags whole columns", async () => {
    mount();
    grid.setSelection({ kind: "column", sheet: "s1", col: 0 });
    const handle = await grip();

    pointer(handle, "pointerdown", GUTTER + 12, HEADER / 2);
    pointer(handle, "pointermove", GUTTER + 160 + 120 - 4, HEADER / 2);
    pointer(handle, "pointerup", GUTTER + 160 + 120 - 4, HEADER / 2);

    const keys = store.getWorkbook().sheets[0]?.columns.map(({ key }) => key);
    expect(keys?.slice(0, 3)).toEqual(["amount", "name", "city"]);
    expect(grid.getSelection()).toMatchObject({ kind: "column", col: 1 });
  });

  it("drags a column among the blank columns past the document's last, in one undo step", async () => {
    mount();
    const columns = () => store.getWorkbook().sheets[0]?.columns.map(({ key }) => key) ?? [];
    expect(columns()).toEqual(["name", "amount", "city"]);
    grid.setSelection({ kind: "column", sheet: "s1", col: 0 });
    const handle = await grip();

    pointer(handle, "pointerdown", GUTTER + 12, HEADER / 2);
    pointer(handle, "pointermove", GUTTER + 160 + 120 + 140 + 90, HEADER / 2);
    pointer(handle, "pointerup", GUTTER + 160 + 120 + 140 + 90, HEADER / 2);

    expect(columns().indexOf("name")).toBeGreaterThanOrEqual(3);
    grid.undo();
    expect(columns()).toEqual(["name", "amount", "city"]);
  });

  it("stays away where a drop could move other rows than the ones shown", async () => {
    mount();
    select_rows(1, 3);
    const handle = await grip();
    expect(handle.hidden).toBe(false);

    grid.hideRows([2]);
    select_rows(1, 2);
    await frame();
    await frame();
    expect(handle.hidden).toBe(true);

    grid.showRows();
    grid.setViewSort([{ col: 1, ascending: false }]);
    select_rows(1, 2);
    await frame();
    await frame();
    expect(handle.hidden).toBe(true);

    grid.setViewSort([]);
    grid.setSelection({ kind: "range", range: { sheet: "s1", start: at(1), end: at(2, 1) } });
    await frame();
    await frame();
    expect(handle.hidden).toBe(true);
  });
});

describe("Move Up and Move Down", () => {
  const press = (key: string): void => {
    host.dispatchEvent(
      new KeyboardEvent("keydown", { key, altKey: true, shiftKey: true, bubbles: true }),
    );
  };

  it("carry the selected rows with their keys and stop at the sheet's edge", () => {
    mount(5);
    select_rows(2, 3);

    press("ArrowDown");
    expect(order(5)).toEqual([0, 1, 4, 2, 3]);
    press("ArrowDown");
    expect(order(5)).toEqual([0, 1, 4, 2, 3]);

    press("ArrowUp");
    press("ArrowUp");
    expect(order(5)).toEqual([0, 2, 3, 1, 4]);
    expect(selected_rows()).toEqual([1, 2]);
  });

  it("land beside the shown row they pass, not among the hidden rows behind it", () => {
    mount(6);
    grid.hideRows([1, 3]);
    // Shown: 0, 2, 4, 5. Row 0 moves past row 2, whose hidden neighbour 3 stays behind it.
    grid.setSelection({ kind: "cell", addr: at(0) });

    grid.actions.moveRowDown();

    expect(order(6)).toEqual([1, 2, 0, 3, 4, 5]);
    expect(grid.hiddenRows()).toEqual([0, 3]);
  });

  it("move nothing in a sorted view or with hidden rows inside the selection", () => {
    mount(6);
    grid.hideRows([2]);
    grid.setSelection({ kind: "range", range: { sheet: "s1", start: at(1), end: at(2) } });
    grid.actions.moveRowDown();
    expect(order(6)).toEqual([0, 1, 2, 3, 4, 5]);

    grid.showRows();
    grid.setViewSort([{ col: 1, ascending: false }]);
    grid.setSelection({ kind: "cell", addr: at(1) });
    grid.actions.moveRowDown();
    expect(order(6)).toEqual([0, 1, 2, 3, 4, 5]);
  });
});

// Recorded in Excel with Cut and Insert Cut Cells on whole rows. `first` holds
// 1 to 10 in A1:A10 and the formulas of START; one Undo gives START back.
const START: Record<string, string> = {
  C1: "=A3",
  C2: "=$A$3",
  C3: "=SUM(A2:A5)",
  C4: "=SUM(A3:A4)",
  D4: "=A3",
  C5: "=SUM(A:A)",
  C6: "=INDEX(A1:A10,3)",
  D8: "=A4",
};

const EXCEL_MOVES: {
  from: number;
  count: number;
  to: number;
  name: [first: number, last: number];
  formulas: Record<string, string>;
}[] = [
  {
    from: 2,
    count: 2,
    to: 6,
    name: [6, 7],
    formulas: {
      C1: "=A7",
      C2: "=$A$7",
      C3: "=SUM(A:A)",
      C4: "=INDEX(A1:A10,3)",
      D6: "=A8",
      C7: "=SUM(A2:A3)",
      C8: "=SUM(A7:A8)",
      D8: "=A7",
    },
  },
  {
    from: 7,
    count: 2,
    to: 1,
    name: [4, 5],
    formulas: {
      C1: "=A5",
      D2: "=A6",
      C4: "=$A$5",
      C5: "=SUM(A4:A7)",
      C6: "=SUM(A5:A6)",
      D6: "=A5",
      C7: "=SUM(A:A)",
      C8: "=INDEX(A1:A10,3)",
    },
  },
  {
    from: 2,
    count: 1,
    to: 3,
    name: [2, 2],
    formulas: {
      C1: "=A4",
      C2: "=$A$4",
      C3: "=SUM(A3:A3)",
      D3: "=A4",
      C4: "=SUM(A2:A5)",
      C5: "=SUM(A:A)",
      C6: "=INDEX(A1:A10,3)",
      D8: "=A3",
    },
  },
  {
    from: 1,
    count: 1,
    to: 7,
    name: [1, 2],
    formulas: {
      C1: "=A2",
      C2: "=SUM(A2:A4)",
      C3: "=SUM(A2:A3)",
      D3: "=A2",
      C4: "=SUM(A:A)",
      C5: "=INDEX(A1:A10,3)",
      D7: "=A3",
      C8: "=$A$2",
    },
  },
  {
    from: 4,
    count: 1,
    to: 7,
    name: [2, 3],
    formulas: {
      C1: "=A3",
      C2: "=$A$3",
      C3: "=SUM(A2:A8)",
      C4: "=SUM(A3:A4)",
      D4: "=A3",
      C5: "=INDEX(A1:A10,3)",
      D7: "=A4",
      C8: "=SUM(A:A)",
    },
  },
];

describe("a dragged block beside Excel's Cut and Insert Cut Cells", () => {
  const cell_of = (ref: string): CellAddress =>
    at(Number(ref.slice(1)) - 1, ref.charCodeAt(0) - "A".charCodeAt(0));

  function formulas(): Record<string, string> {
    const found: Record<string, string> = {};
    for (let row = 0; row < 10; row++) {
      for (const [col, letter] of [
        [2, "C"],
        [3, "D"],
      ] as const) {
        const formula = store.getFormula(at(row, col));
        if (formula !== null) found[`${letter}${row + 1}`] = formula;
      }
    }
    return found;
  }

  const name_rows = (): unknown => {
    const range = store.getWorkbook().namedRanges?.[0]?.range;
    return [range?.start.row, range?.end.row];
  };

  function build(): void {
    mount();
    const setup: DocumentOp[] = [
      {
        op: "addColumns",
        sheet: "s1",
        at: 3,
        columns: [{ key: "d", header: "D", width: 80, type: "number" }],
      },
      { op: "clearRange", range: { sheet: "s1", start: at(0), end: at(9, 3) } },
      ...Array.from({ length: 10 }, (_, row): DocumentOp => ({
        op: "set",
        addr: at(row),
        value: { kind: "literal", value: row + 1 },
      })),
      ...Object.entries(START).map(([ref, src]): DocumentOp => ({
        op: "set",
        addr: cell_of(ref),
        value: { kind: "formula", src },
      })),
      {
        op: "setNamedRange",
        namedRange: { name: "N", range: { sheet: "s1", start: at(2), end: at(3) } },
      },
    ];
    expect(store.applyTransaction({ patches: setup }).status).toBe("applied");
  }

  for (const { from, count, to, name, formulas: expected } of EXCEL_MOVES) {
    it(`rewrites formulas and names for rows ${from + 1} to ${from + count} moved to ${to + 1}`, async () => {
      build();
      select_rows(from, from + count - 1);
      const handle = await grip();
      const gap = to > from ? to + count : to;
      const y = HEADER + gap * ROW;
      pointer(handle, "pointerdown", GUTTER - 5, HEADER + (from + 0.5) * ROW);
      pointer(handle, "pointermove", GUTTER - 5, y);
      pointer(handle, "pointerup", GUTTER - 5, y);

      expect(formulas()).toEqual(expected);
      expect(name_rows()).toEqual(name);

      grid.undo();
      expect(formulas()).toEqual(START);
      expect(name_rows()).toEqual([2, 3]);
    });
  }
});
