import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, Sheet } from "../src/types.js";

const original_raf = globalThis.requestAnimationFrame;
const original_get_context = HTMLCanvasElement.prototype.getContext;
let restore_stubs: () => void;
let drawn: { text: string; x: number; y: number }[] = [];
let grids: GridImpl[] = [];

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
  const stubbed_get_context = HTMLCanvasElement.prototype.getContext;
  const recording_get_context = function (this: HTMLCanvasElement, ...args: unknown[]) {
    const context: unknown = Reflect.apply(stubbed_get_context, this, args);
    if (typeof context !== "object" || context === null) return context;
    return new Proxy(context, {
      get: (target, property) =>
        property === "fillText"
          ? (text: string, x: number, y: number) => drawn.push({ text, x, y })
          : Reflect.get(target, property),
      set: (target, property, value) => Reflect.set(target, property, value),
    });
  };
  HTMLCanvasElement.prototype.getContext =
    recording_get_context as typeof HTMLCanvasElement.prototype.getContext;
  globalThis.requestAnimationFrame = ((callback: FrameRequestCallback): number => {
    callback(0);
    return 0;
  }) as typeof globalThis.requestAnimationFrame;
});

afterEach(() => {
  for (const grid of grids) grid.destroy();
  grids = [];
  HTMLCanvasElement.prototype.getContext = original_get_context;
  restore_stubs();
  globalThis.requestAnimationFrame = original_raf;
});

const ROWS = 12;
const TITLE = "Title";

/** A sheet with a title over B:D, centered, from row `top` on, `tall` rows high. */
function sheet_with_title(
  top: number,
  {
    tall = 2,
    first = [],
    sheet = {},
  }: { tall?: number; first?: DocumentOp[]; sheet?: Partial<Sheet> } = {},
): GridImpl {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const merge = { r0: top, c0: 1, r1: top + tall - 1, c1: 3 };
  const grid = new GridImpl(host, {
    workbook: {
      activeSheet: "s",
      sheets: [
        {
          id: "s",
          name: "S",
          rowCount: ROWS,
          columns: ["a", "b", "c", "d", "e"].map((key) => ({ key, header: "", width: 100 })),
          merges: [merge],
          ...sheet,
        },
      ],
    },
  });
  grids.push(grid);
  grid.applyRemoteOperations([
    ...first,
    {
      op: "set",
      addr: { sheet: "s", row: top, col: 1 },
      value: { kind: "literal", value: TITLE },
    },
    {
      op: "setRangeStyle",
      range: { sheet: "s", start: { row: top, col: 1 }, end: { row: merge.r1, col: 3 } },
      style: { alignment: { horizontal: "center", vertical: "center" } },
    },
  ]);
  return grid;
}

const hide = (row: number, hidden = true): DocumentOp => ({
  op: "setRowMeta",
  sheet: "s",
  row,
  meta: { hidden },
});

/** Where a full repaint draws the title. */
function title_places(grid: GridImpl) {
  drawn = [];
  grid.replaceTheme({});
  const places = drawn.filter(({ text }) => text === TITLE).map(({ x, y }) => `${x} ${y}`);
  expect(places.length).toBeGreaterThan(0);
  return [...new Set(places)];
}

describe("a merged cell in a view", () => {
  it("moves up when a row above it hides, and down when it shows again", () => {
    const grid = sheet_with_title(3);
    const before = title_places(grid);
    grid.applyRemoteOperations([hide(0)]);
    expect(title_places(grid)).toEqual(title_places(sheet_with_title(2)));
    grid.applyRemoteOperations([hide(0, false)]);
    expect(title_places(grid)).toEqual(before);
  });

  it("stays merged in a sheet that opens with a hidden row", () => {
    const grid = sheet_with_title(3, { sheet: { hiddenRows: new Set([0]) } });
    expect(title_places(grid)).toEqual(title_places(sheet_with_title(2)));
  });

  it("gets shorter when one of its own rows hides", () => {
    const grid = sheet_with_title(3, { tall: 3 });
    grid.applyRemoteOperations([hide(4)]);
    expect(title_places(grid)).toEqual(title_places(sheet_with_title(3)));
  });

  it("moves up below rows that a filter hides", () => {
    const literal = (row: number, value: string): DocumentOp => ({
      op: "set",
      addr: { sheet: "s", row, col: 0 },
      value: { kind: "literal", value },
    });
    const cells = ["Region", "East", "West", "East"].map((value, row) => literal(row, value));
    const grid = sheet_with_title(6, { first: cells });
    grid.applyRemoteOperations([
      {
        op: "setSheetMeta",
        sheet: "s",
        patch: {
          autoFilter: {
            range: { sheet: "s", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } },
          },
          filters: [[0, { kind: "values", values: ["East"] }]],
        },
      },
    ]);
    expect(title_places(grid)).toEqual(title_places(sheet_with_title(5)));
  });

  it("moves up below frozen rows, one of them hidden", () => {
    const grid = sheet_with_title(5);
    grid.setFrozen(3, 0);
    grid.applyRemoteOperations([hide(1)]);
    const same = sheet_with_title(4);
    same.setFrozen(2, 0);
    expect(title_places(grid)).toEqual(title_places(same));
  });

  it("moves up in both panes of a split", () => {
    const split = { x: 0, y: 200 };
    const grid = sheet_with_title(3, { sheet: { split } });
    grid.applyRemoteOperations([hide(0)]);
    expect(title_places(grid)).toEqual(title_places(sheet_with_title(2, { sheet: { split } })));
  });

  it("beside a hidden column keeps its place and its width", () => {
    const grid = sheet_with_title(3);
    grid.applyRemoteOperations([
      { op: "setColumn", sheet: "s", col: 0, patch: { visible: false } },
      hide(0),
    ]);
    const same = sheet_with_title(2);
    same.applyRemoteOperations([
      { op: "setColumn", sheet: "s", col: 0, patch: { visible: false } },
    ]);
    expect(title_places(grid)).toEqual(title_places(same));
  });
});
