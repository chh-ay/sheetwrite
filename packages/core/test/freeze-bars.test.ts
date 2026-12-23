import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { Workbook } from "../src/types.js";
import { elementAdded, makeColumnarData, makeWorkbook, mountHost, scrollerOf } from "./fixtures.js";

const ROW_COUNT = 30;

let restore_stubs: () => void;
let grid: GridImpl | null = null;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});

afterEach(() => {
  grid?.destroy();
  grid = null;
  restore_stubs();
});

/** A grid with its freeze grips placed, and the workbook it edits. */
async function mount(): Promise<{ host: HTMLDivElement; workbook: Workbook }> {
  const workbook = makeWorkbook(ROW_COUNT);
  const host = mountHost();
  grid = new GridImpl(
    host,
    { workbook },
    new SheetwriteStore(workbook, makeColumnarData(ROW_COUNT)),
  );
  const scroller = scrollerOf(host);
  Object.defineProperty(scroller, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(scroller, "clientHeight", { value: 400, configurable: true });
  host.dispatchEvent(new Event("pointerover"));
  await elementAdded(host, ".sheetwrite-freeze-grip:not([hidden])", HTMLDivElement);
  return { host, workbook };
}

function grip(host: HTMLElement, axis: "rows" | "columns"): HTMLDivElement {
  const element = host.querySelector(`.sheetwrite-freeze-grip[data-axis="${axis}"]`);
  if (!(element instanceof HTMLDivElement)) throw new Error(`expected the ${axis} freeze grip`);
  return element;
}

function press(
  target: HTMLElement,
  type: string,
  client_x: number,
  client_y: number,
  pointer_type = "mouse",
): void {
  target.dispatchEvent(
    new PointerEvent(type, {
      clientX: client_x,
      clientY: client_y,
      pointerId: 1,
      pointerType: pointer_type,
      button: 0,
      buttons: type === "pointerup" ? 0 : 1,
      bubbles: true,
      cancelable: true,
    }),
  );
}

describe("freeze bars", () => {
  it("freeze and unfreeze rows and columns from the keyboard", async () => {
    const { host, workbook } = await mount();
    const sheet = workbook.sheets[0];
    grip(host, "rows").dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
    );
    grip(host, "rows").dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
    );
    grip(host, "columns").dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
    );
    expect([sheet?.frozenRows, sheet?.frozenCols]).toEqual([2, 1]);

    grip(host, "rows").dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true }));
    expect(sheet?.frozenRows ?? 0).toBe(0);
  });

  it("freezeBars: false takes the grips away, and the freeze stays", async () => {
    const { host, workbook } = await mount();
    grid?.setFrozen(2, 1);
    grid?.setConfig({ freezeBars: false });
    expect([grip(host, "rows").hidden, grip(host, "columns").hidden]).toEqual([true, true]);
    expect(workbook.sheets[0]?.frozenRows).toBe(2);

    grid?.setConfig({});
    expect(grip(host, "rows").hidden).toBe(false);
  });

  it("a drag freezes where it drops, and Escape puts the freeze back", async () => {
    const { host, workbook } = await mount();
    const rows = grip(host, "rows");
    const x = DEFAULT_THEME.rowHeaderWidth / 2;
    const three_rows = DEFAULT_THEME.headerHeight + 3 * DEFAULT_THEME.rowHeight;
    press(rows, "pointerdown", x, DEFAULT_THEME.headerHeight + 1);
    press(rows, "pointermove", x, three_rows + 2);
    press(rows, "pointerup", x, three_rows + 2);
    expect(workbook.sheets[0]?.frozenRows).toBe(3);

    press(rows, "pointerdown", x, three_rows + 1);
    press(rows, "pointermove", x, three_rows + 2 * DEFAULT_THEME.rowHeight);
    rows.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(workbook.sheets[0]?.frozenRows).toBe(3);
  });

  it("leaves the row numbers to a finger, except for a drag that starts on its own strip", async () => {
    const { host, workbook } = await mount();
    const rows = grip(host, "rows");
    const x = DEFAULT_THEME.rowHeaderWidth / 2;
    const { headerHeight: top, rowHeight: row } = DEFAULT_THEME;
    const swipe = (from: number, to: number): void => {
      press(rows, "pointerdown", x, from, "touch");
      press(rows, "pointermove", x, to, "touch");
      press(rows, "pointerup", x, to, "touch");
    };

    // A tap on the strip, and one past it that the browser moves onto the grip.
    for (const y of [top + 4, top + row - 6]) {
      grid?.setSelection({ kind: "cell", addr: { sheet: "s1", row: 5, col: 1 } });
      swipe(y, y);
      expect(grid?.getSelection()).toMatchObject({ kind: "row", row: 0 });
    }

    swipe(top + row - 6, top + 3 * row);
    expect(workbook.sheets[0]?.frozenRows ?? 0).toBe(0);
    swipe(top + 4, top + 3 * row);
    expect(workbook.sheets[0]?.frozenRows).toBe(3);
  });

  it("a press on the frozen side of the line resizes the last frozen column", async () => {
    const { host, workbook } = await mount();
    grid?.setFrozen(0, 1);
    const frame = Promise.withResolvers<number>();
    requestAnimationFrame(frame.resolve);
    await frame.promise;
    const columns = grip(host, "columns");
    const sheet = workbook.sheets[0];
    const width = sheet?.columns[0]?.width ?? 0;
    // A touch near the line reaches the grip even from the frozen side.
    const edge = DEFAULT_THEME.rowHeaderWidth + width;
    press(columns, "pointerdown", edge - 2, DEFAULT_THEME.headerHeight / 2);
    const scroller = scrollerOf(host);
    press(scroller, "pointermove", edge + 30, DEFAULT_THEME.headerHeight / 2);
    press(scroller, "pointerup", edge + 30, DEFAULT_THEME.headerHeight / 2);
    expect([sheet?.columns[0]?.width, sheet?.frozenCols]).toEqual([width + 32, 1]);
  });
});
