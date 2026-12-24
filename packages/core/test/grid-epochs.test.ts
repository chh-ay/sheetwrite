import { afterEach, beforeAll, beforeEach, expect, it, setSystemTime, spyOn } from "bun:test";

import { buildGrid } from "../src/grid-start.js";
import { initSheetwrite } from "../src/grid.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellValue, DocumentOp, Grid, Sheet, Workbook } from "../src/types.js";

const ROW_COUNT = 1_000;
const OFFSCREEN_ROW = ROW_COUNT - 1;
const HOST_WIDTH = 800;
const HOST_HEIGHT = 400;
let restore_canvas: () => void;
let original_frame: typeof requestAnimationFrame;
let original_cancel_frame: typeof cancelAnimationFrame;
const mounted: Array<{ grid: Grid; host: HTMLElement }> = [];
const frames = new Map<number, FrameRequestCallback>();
let next_frame = 0;

beforeAll(async () => {
  await initSheetwrite();
});
beforeEach(() => {
  restore_canvas = installCanvasTestStubs();
  original_frame = globalThis.requestAnimationFrame;
  original_cancel_frame = globalThis.cancelAnimationFrame;
  globalThis.requestAnimationFrame = (callback) => {
    next_frame += 1;
    frames.set(next_frame, callback);
    return next_frame;
  };
  globalThis.cancelAnimationFrame = (id) => {
    frames.delete(id);
  };
});
afterEach(() => {
  for (const { grid, host } of mounted) {
    grid.destroy();
    host.remove();
  }
  mounted.length = 0;
  frames.clear();
  setSystemTime();
  globalThis.requestAnimationFrame = original_frame;
  globalThis.cancelAnimationFrame = original_cancel_frame;
  restore_canvas();
});

function flush_frames(): void {
  while (frames.size > 0) {
    const pending = [...frames.values()];
    frames.clear();
    for (const callback of pending) callback(performance.now());
  }
}

function mount(
  first_value: CellValue = { kind: "literal", value: "visible" },
  metadata: Partial<Sheet> = {},
  { primed = true }: { primed?: boolean } = {},
) {
  const columns: Sheet["columns"] = [
    { key: "a", header: "A", width: 100 },
    { key: "b", header: "B", width: 100 },
  ];
  const workbook: Workbook = {
    activeSheet: "s1",
    sheets: [
      { id: "s1", name: "One", rowCount: ROW_COUNT, columns, ...metadata },
      { id: "s2", name: "Two", rowCount: ROW_COUNT, columns },
    ],
  };
  const values: Array<string | CellValue> = new Array<string | CellValue>(ROW_COUNT).fill("match");
  values[0] = first_value;
  if (first_value.kind === "formula" && first_value.src.startsWith("=SEQUENCE")) {
    values[1] = { kind: "literal", value: null };
    values[2] = { kind: "literal", value: null };
  }
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: HOST_WIDTH });
  Object.defineProperty(host, "clientHeight", { value: HOST_HEIGHT });
  document.body.appendChild(host);
  const grid = buildGrid(host, {
    workbook,
    data: {
      rowCount: ROW_COUNT,
      columns: { a: values, b: Float64Array.from({ length: ROW_COUNT }, (_, row) => row) },
    },
    config: { toolbar: false, find: false, contextMenu: false },
  });
  mounted.push({ grid, host });
  flush_frames();
  if (!primed) return { grid, host };
  // The first change on a sheet always repaints while the grid learns whether
  // the sheet holds formulas. Spend it on a value-preserving write so each test
  // exercises the steady-state decision.
  commit(grid, [
    {
      op: "set",
      addr: { sheet: "s1", row: OFFSCREEN_ROW, col: 1 },
      value: { kind: "literal", value: OFFSCREEN_ROW },
    },
  ]);
  return { grid, host };
}

function commit(grid: Grid, patches: DocumentOp[]): void {
  expect(grid.applyRemoteOperations(patches).status).toBe("applied");
  flush_frames();
}

function cell(host: HTMLElement, row = 0, col = 0): HTMLElement {
  const result = host.querySelector<HTMLElement>(
    `.sheetwrite-aria [role="gridcell"][id$="-${row}-${col}"]`,
  );
  if (!result) throw new Error(`Missing aria cell ${row}:${col}`);
  return result;
}

it.each([
  {
    label: "same-sheet formula",
    value: { kind: "formula", src: "=B1000" } as CellValue,
    sheet: "s1",
  },
  {
    label: "cross-sheet formula",
    value: { kind: "formula", src: "='Two'!B1000" } as CellValue,
    sheet: "s2",
  },
  {
    label: "cross-sheet formula",
    value: { kind: "formula", src: `=Two!B${OFFSCREEN_ROW + 1}` } as CellValue,
    sheet: "s2",
  },
  {
    label: "spill formula",
    value: { kind: "formula", src: "=SEQUENCE(3,1,B1000)" } as CellValue,
    sheet: "s1",
  },
])(
  "updates visible values and aria text after an off-window input changes: $label",
  ({ value, sheet }) => {
    const { grid, host } = mount(value);
    commit(grid, [
      {
        op: "set",
        addr: { sheet, row: OFFSCREEN_ROW, col: 1 },
        value: { kind: "literal", value: 42 },
      },
    ]);
    expect(cell(host).textContent).toBe("42");
    if (value.kind === "formula" && value.src.startsWith("=SEQUENCE"))
      expect(cell(host, 1).textContent).toBe("43");
  },
);

it("refreshes search matches for numbers whose engine text differs from JavaScript", () => {
  const { grid } = mount();
  expect(grid.search("000").matches).toHaveLength(0);
  commit(grid, [
    {
      op: "set",
      addr: { sheet: "s1", row: OFFSCREEN_ROW, col: 1 },
      value: { kind: "literal", value: 1e21 },
    },
  ]);
  expect(grid.findNext().matches).toEqual([{ sheet: "s1", row: OFFSCREEN_ROW, col: 1 }]);
});

function expect_window_read_after(grid: Grid, patch: DocumentOp): void {
  const reads = spyOn(grid.store, "getVisibleWindow");
  try {
    commit(grid, [patch]);
    expect(reads).toHaveBeenCalled();
  } finally {
    reads.mockRestore();
  }
}

const OFFSCREEN_EDIT: DocumentOp = {
  op: "set",
  addr: { sheet: "s1", row: OFFSCREEN_ROW, col: 1 },
  value: { kind: "literal", value: 42 },
};

it.each([
  {
    label: "a formula conditional format",
    metadata: {
      conditionalFormats: [
        {
          range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
          when: { kind: "formula", source: "=$B$1000>10" },
          style: { backgroundColor: "#00ff00" },
        },
      ],
    },
  },
  {
    label: "validation rules",
    metadata: {
      validationRules: [
        {
          id: "positive",
          range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: OFFSCREEN_ROW, col: 1 } },
          condition: { kind: "number", comparison: { operator: "greaterThanOrEqual", value: 0 } },
          policy: "warn",
        },
      ],
    },
  },
  { label: "merges", metadata: { merges: [{ r0: 0, c0: 0, r1: 1, c1: 0 }] } },
] satisfies Array<{ label: string; metadata: Partial<Sheet> }>)(
  "re-reads the painted window for off-window edits on a sheet with $label",
  ({ metadata }) => {
    const { grid } = mount(undefined, metadata);
    expect_window_read_after(grid, OFFSCREEN_EDIT);
  },
);

it("marks a date that became overdue at midnight after another person's edit elsewhere", () => {
  const YESTERDAY = 46_378; // 2026-12-22
  setSystemTime(new Date(2026, 11, 23, 23, 50));
  const { grid } = mount(undefined, {
    conditionalFormats: [
      {
        range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 2, col: 1 } },
        when: { kind: "formula", source: "=B1<TODAY()" },
        style: { backgroundColor: "#ff0000" },
      },
    ],
  });
  const reads = spyOn(grid.store, "getVisibleWindow");
  const marks_after = (patches: DocumentOp[]) => {
    reads.mockClear();
    commit(grid, patches);
    const painted = reads.mock.results.at(-1)!.value as ReturnType<
      Grid["store"]["getVisibleWindow"]
    >;
    const columns = painted.cols.length;
    return [0, 1, 2].map((row) => {
      const style = painted.styles[painted.styleIds[row * columns + 1]!];
      return style?.backgroundColor === "#ff0000";
    });
  };

  const dates = [0, 1, 2].map((row): DocumentOp => ({
    op: "set",
    addr: { sheet: "s1", row, col: 1 },
    value: { kind: "literal", value: YESTERDAY + row },
  }));
  expect(marks_after(dates)).toEqual([true, false, false]);

  setSystemTime(new Date(2026, 11, 24, 0, 10));
  expect(marks_after([OFFSCREEN_EDIT])).toEqual([true, true, false]);
  reads.mockRestore();
});
