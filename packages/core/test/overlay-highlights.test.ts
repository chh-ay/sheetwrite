import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { ColumnarData, Theme, Workbook } from "../src/types.js";

// A 40-row sheet whose odd data rows match "hit" and whose rank column reverses
// the view order when sorted ascending. The expectations below are derived from
// the fixture alone: a match on data row r sits at y = headerHeight + r *
// rowHeight - scrollTop, and the paint order is match order.
const ROW_COUNT = 40;
const COL_WIDTH = 120;
const ROW_HEIGHT = DEFAULT_THEME.rowHeight;
const HEADER_HEIGHT = DEFAULT_THEME.headerHeight;
/** Data rows 1, 3, ..., 13 are on screen at the top of the sheet. */
const TOP_MATCH_TOPS = [60, 116, 172, 228, 284, 340, 396];

let restore_stubs: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs({ width: 800, height: 400 });
});

afterEach(() => {
  restore_stubs();
  document.body.replaceChildren();
});

function fixture(): { workbook: Workbook; data: ColumnarData } {
  const hits: string[] = new Array(ROW_COUNT);
  const rank = new Float64Array(ROW_COUNT);
  for (let row = 0; row < ROW_COUNT; row++) {
    hits[row] = row % 2 === 1 ? `hit-${row}` : `miss-${row}`;
    rank[row] = ROW_COUNT - row;
  }
  return {
    workbook: {
      activeSheet: "s1",
      sheets: [
        {
          id: "s1",
          name: "Sheet 1",
          rowCount: ROW_COUNT,
          columns: [
            { key: "hits", header: "Hits", width: COL_WIDTH },
            { key: "rank", header: "Rank", width: 80 },
          ],
        },
      ],
    },
    data: { rowCount: ROW_COUNT, columns: { hits, rank } },
  };
}

/**
 * The tops of the overlay rects a viewer can actually see, in paint order.
 * The fill handle is no highlight; it moves by `translate`, not `top`.
 */
function tops_of(host: HTMLElement): number[] {
  const overlay = host.querySelector(".sheetwrite-overlay");
  if (!(overlay instanceof HTMLElement)) throw new Error("expected grid overlay");
  return [...overlay.children]
    .filter(
      (child): child is HTMLElement =>
        child instanceof HTMLElement &&
        !child.hidden &&
        child.style.display !== "none" &&
        !child.classList.contains("sheetwrite-fill-handle"),
    )
    .map((child) => Number.parseFloat(child.style.top || "0"));
}

/** Screen top of data row `row` for a uniform 28px row grid. */
function body_top(row: number, content_top: number): number {
  return HEADER_HEIGHT + row * ROW_HEIGHT - content_top;
}

function mount_grid(theme?: Partial<Theme>): {
  grid: GridImpl;
  host: HTMLDivElement;
  scroller: HTMLDivElement;
} {
  const { workbook, data } = fixture();
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 400, configurable: true });
  document.body.appendChild(host);
  const grid = new GridImpl(host, {
    workbook,
    data,
    overscan: 0,
    ...(theme ? { theme } : {}),
    config: { toolbar: false, contextMenu: false, find: false },
  });
  const scroller = host.querySelector(".sheetwrite-scroller");
  if (!(scroller instanceof HTMLDivElement)) throw new Error("expected grid scroller");
  return { grid, host, scroller };
}

it("the active cell's outline ends where the column beside it is hidden", () => {
  const { grid, host } = mount_grid();
  grid.applyTransaction({
    patches: [{ op: "setColumn", sheet: "s1", col: 1, patch: { visible: false } }],
  });
  grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });
  grid.refresh();

  const drawn = host.querySelectorAll<HTMLElement>(".sheetwrite-overlay > div");
  const widths = [...drawn].map(({ style }) => Number.parseFloat(style.width || "0"));
  expect(Math.max(...widths)).toBe(COL_WIDTH);
  grid.destroy();
});

describe("search highlights follow the active view", () => {
  it("re-maps every highlight when a sort reverses the view", () => {
    const { grid, host } = mount_grid();
    grid.search("hit");
    grid.refresh();

    // rank is ROW_COUNT - row, so ascending view order starts at data row 39:
    // view row v holds data row 39 - v, and every even view row is a match.
    // Match order is data-row order, which the reversed view paints last-first.
    grid.setViewSort([{ col: 1, ascending: true }]);
    grid.refresh();
    expect(tops_of(host)).toEqual([368, 312, 256, 200, 144, 88, 32]);

    // A second sort of the same length restores the identity view.
    grid.setViewSort([{ col: 1, ascending: false }]);
    grid.refresh();
    expect(tops_of(host)).toEqual(TOP_MATCH_TOPS);
    grid.destroy();
  });
});

describe("note indicators follow the active view", () => {
  it("keeps a pinned-row note marker on its row while the body scrolls", () => {
    const { grid, host, scroller } = mount_grid();
    grid.setFrozen(1, 0);
    // Only the note markers: no active cell outline on the pinned row.
    grid.setSelection(null);
    grid.setNote({ sheet: "s1", row: 0, col: 0 }, "pinned");
    grid.setNote({ sheet: "s1", row: 20, col: 0 }, "body");

    scroller.scrollTop = 19 * ROW_HEIGHT;
    grid.refresh();

    expect(tops_of(host)).toEqual([HEADER_HEIGHT, body_top(20, 19 * ROW_HEIGHT)]);
    grid.destroy();
  });
});

describe("the fill handle follows the theme", () => {
  it("paints in fillHandle when the theme sets it", () => {
    const { grid, host } = mount_grid({ fillHandle: "#dc2626" });
    grid.setSelection({ kind: "cell", addr: { sheet: "s1", row: 1, col: 0 } });
    grid.refresh();

    const handle = host.querySelector(".sheetwrite-fill-handle");
    if (!(handle instanceof HTMLElement)) throw new Error("expected the fill handle");
    expect([handle.style.background, handle.style.outlineColor]).toEqual(["#dc2626", "#dc2626"]);
    grid.destroy();
  });
});
