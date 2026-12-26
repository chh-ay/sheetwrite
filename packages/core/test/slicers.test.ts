import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  applyPivotViews,
  slicerItemsOf,
  timelineDatesOf,
} from "../src/dashboard/dashboard-engine.js";
import {
  type Grid,
  initSheetwrite,
  type PivotDefinition,
  type Slicer,
  type Timeline,
  type WorkbookSnapshot,
} from "../src/index.js";
// Worksheet slicers and timelines filter PivotTables through the engine.
import { gridFromSnapshot } from "../src/persistence.js";
import { reportConnectionOps, type SlicerChoice } from "../src/slicers.js";
import { installCanvasTestStubs } from "../src/testing.js";
import { snapshotLiteral } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore: () => void;
const grids: Grid[] = [];
beforeEach(() => {
  restore = installCanvasTestStubs();
});
afterEach(() => {
  for (const grid of grids.splice(0)) grid.destroy();
  document.body.replaceChildren();
  restore();
});

/** Source fields of the Orders table. */
const REGION = 0;
const SEGMENT = 1;
const DATE = 2;
const AMOUNT = 3;

/** Orders: region, segment, order date serial and amount. */
const ORDERS: readonly (readonly [string, string, number, number])[] = [
  ["East", "Retail", 45_292, 10],
  ["East", "Online", 45_300, 7],
  ["West", "Retail", 45_400, 4],
  ["West", "Online", 45_420, 3],
  ["North", "Retail", 45_500, 6],
];

const pivot = (id: string, rows: number[], anchor_col: number): PivotDefinition => ({
  id,
  name: id,
  source: { table: "orders" },
  anchor: { row: 1, col: anchor_col },
  rows,
  columns: [],
  values: [{ field: AMOUNT, aggregation: "SUM" }],
});

const ANCHOR = { row: 4, col: 10, offsetX: 0, offsetY: 0, width: 180, height: 240 };

const SEGMENT_SLICER: Slicer = {
  kind: "slicer",
  id: "segment",
  name: "Segment",
  anchor: ANCHOR,
  pivots: ["by-region", "by-segment"],
  field: SEGMENT,
};

const DATE_TIMELINE: Timeline = {
  kind: "timeline",
  id: "dates",
  name: "Date",
  anchor: { ...ANCHOR, row: 20 },
  pivots: ["by-region"],
  field: DATE,
};

/** Orders on Data, and Report with two pivots of it and `slicers`. */
function mount(slicers: (Slicer | Timeline)[] = [SEGMENT_SLICER, DATE_TIMELINE]): Grid {
  const headers = ["Region", "Segment", "Date", "Amount"];
  const columns = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 80,
    }));
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 2,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: 20,
        columns: columns(4),
        tables: [
          {
            id: "orders",
            name: "Orders",
            range: {
              sheet: "data",
              start: { row: 0, col: 0 },
              end: { row: ORDERS.length, col: 3 },
            },
            columns: headers.map((name) => ({ id: name.toLowerCase(), name })),
            headerRow: true,
            totalsRow: false,
          },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: ORDERS.length + 1,
            colCount: 4,
            cells: [
              ...headers.map((header, col) => snapshotLiteral(0, col, header)),
              ...ORDERS.flatMap((order, row) =>
                order.map((value, col) => snapshotLiteral(row + 1, col, value)),
              ),
            ],
          },
        ],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 40,
        columns: columns(16),
        pivots: [pivot("by-region", [REGION], 0), pivot("by-segment", [SEGMENT], 4)],
        slicers,
        cells: [],
      },
    ],
  };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid = gridFromSnapshot(host, snapshot);
  grids.push(grid);
  applyPivotViews(grid.store, []);
  return grid;
}

const filters_of = (grid: Grid) =>
  grid.getPivots("report").map((entry) => [entry.filters ?? [], entry.dateFilters ?? []]);

describe("worksheet slicers", () => {
  it("set the keep-list of their field on every PivotTable they filter, as one undo step", () => {
    const grid = mount();
    expect(grid.setSlicerSelection("segment", { only: ["Retail"] }).status).toBe("applied");
    const kept = [{ field: SEGMENT, only: ["Retail"] }];
    expect(filters_of(grid)).toEqual([
      [kept, []],
      [kept, []],
    ]);

    grid.undo();
    expect(filters_of(grid)).toEqual([
      [[], []],
      [[], []],
    ]);
    grid.redo();
    grid.setSlicerSelection("segment", null);
    expect(filters_of(grid)).toEqual([
      [[], []],
      [[], []],
    ]);
  });

  it("refuse a selection of another form, which would clear the filter", () => {
    const grid = mount();
    grid.setSlicerSelection("segment", { only: ["Retail"] });
    const before = filters_of(grid);

    for (const selection of [["Online"], { values: ["Online"] }, { start: 1, end: 2 }, {}]) {
      const { status } = grid.setSlicerSelection("segment", selection as unknown as SlicerChoice);
      expect(status).toBe("rejected");
    }
    const { status } = grid.setSlicerSelection("dates", { only: ["Online"] });
    expect(status).toBe("rejected");
    expect(filters_of(grid)).toEqual(before);
  });

  it("list their items and mark the ones no row has under the other filters", () => {
    const region: Slicer = { ...SEGMENT_SLICER, id: "region", name: "Region", field: REGION };
    const grid = mount([SEGMENT_SLICER, region]);
    grid.setSlicerSelection("segment", { only: ["Online"] });
    // North sells only Retail, so it has no data while Online is selected.
    expect(slicerItemsOf(grid.store, "report", region)).toEqual([
      { value: "East", hasData: true },
      { value: "North", hasData: false },
      { value: "West", hasData: true },
    ]);
  });

  it("follow Report Connections: a new PivotTable takes the selection, a dropped one loses it", () => {
    const grid = mount();
    grid.setSlicerSelection("segment", { only: ["Retail"] });
    const sheets = grid.store.getWorkbook().sheets;
    const slicer = grid.getSlicers("report")[0];
    if (slicer?.kind !== "slicer") throw new Error("the slicer is missing");
    grid.applyTransaction({
      patches: reportConnectionOps(sheets, "report", slicer, ["by-region"]),
    });
    expect(filters_of(grid)).toEqual([
      [[{ field: SEGMENT, only: ["Retail"] }], []],
      [[], []],
    ]);
    expect(grid.getSlicers("report")[0]?.pivots).toEqual(["by-region"]);
  });

  it("refuse PivotTables of different sources and names another slicer has", () => {
    const grid = mount();
    const other_source = grid.setPivot(
      {
        ...pivot("by-range", [REGION], 8),
        source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: 5, col: 3 } } },
      },
      "report",
    );
    expect(other_source.status).toBe("applied");
    grid.setSlicer({ ...SEGMENT_SLICER, pivots: ["by-region", "by-range"] }, "report");
    grid.setSlicer({ ...SEGMENT_SLICER, id: "copy" }, "report");
    expect(grid.getSlicers("report")).toEqual([SEGMENT_SLICER, DATE_TIMELINE]);
  });

  it("move with the rows above them and come back on undo of a delete", () => {
    const grid = mount();
    grid.insertRows(0, 2);
    expect(grid.getSlicers("report")[0]?.anchor.row).toBe(ANCHOR.row + 2);
    grid.removeRows(5, 3);
    expect(grid.getSlicers("report")[0]?.anchor.row).toBe(5);
    grid.undo();
    expect(grid.getSlicers("report")[0]?.anchor.row).toBe(ANCHOR.row + 2);
  });

  it("travel in snapshots", () => {
    const grid = mount();
    const sheet = grid.exportSnapshot().sheets.find((entry) => entry.id === "report");
    expect(sheet?.slicers).toEqual([SEGMENT_SLICER, DATE_TIMELINE]);
  });
});

describe("worksheet timelines", () => {
  it("set the date filter of their field and read its first and last date", () => {
    const grid = mount();
    expect(timelineDatesOf(grid.store, "report", DATE_TIMELINE)).toEqual({
      first: 45_292,
      last: 45_500,
    });
    grid.setSlicerSelection("dates", { start: 45_292, end: 45_400 });
    expect(filters_of(grid)[0]).toEqual([[], [{ field: DATE, start: 45_292, end: 45_400 }]]);
    // The output keeps East's two orders and West's first: 10 + 7 + 4.
    expect(grid.getPivotResult("report", "by-region")?.cells.at(-1)).toBe(21);
  });
});

/** Resolves once `ready` holds, checking after each task; fails after a second. */
async function until(ready: () => boolean): Promise<void> {
  const deadline = Date.now() + 1_000;
  while (!ready()) {
    if (Date.now() > deadline) throw new Error("the slicer did not draw in time");
    await Bun.sleep(5);
  }
}

describe("a worksheet slicer's buttons", () => {
  it("keep one item on a click, add one with Ctrl and clear with Clear Filter", async () => {
    const grid = mount([SEGMENT_SLICER]);
    const button = (label: string) =>
      [...document.querySelectorAll<HTMLButtonElement>(".sheetwrite-slicer-item")].find(
        (candidate) => candidate.textContent === label,
      );
    const selected = (label: string) => button(label)?.getAttribute("aria-selected") === "true";
    await until(() => button("Retail") !== undefined);

    button("Retail")?.click();
    expect(filters_of(grid)[0]).toEqual([[{ field: SEGMENT, only: ["Retail"] }], []]);
    await until(() => !selected("Online"));

    // Both items kept is no filter, as Excel shows it.
    button("Online")?.dispatchEvent(new MouseEvent("click", { ctrlKey: true, bubbles: true }));
    expect(filters_of(grid)[0]).toEqual([[], []]);

    button("Online")?.click();
    await until(() => !selected("Retail"));
    document.querySelector<HTMLButtonElement>('[aria-label="Clear Filter (Alt+C)"]')?.click();
    expect(filters_of(grid)[0]).toEqual([[], []]);
  });
});

it("takes the keyboard on a click, and keeps it when the new level draws the timeline again", async () => {
  const grid = mount([DATE_TIMELINE]);
  const level = () => document.querySelector<HTMLElement>('[aria-label="Time Level"]');
  await until(() => level() !== null);

  level()?.click();
  for (const key of ["ArrowUp", "Enter"])
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));

  expect(grid.getSlicers("report")[0]).toMatchObject({ level: "quarters" });
  await until(() => document.querySelector(".sheetwrite-timeline-period")?.textContent === "Q1");
  expect(document.activeElement).toBe(level());
  expect(level()?.textContent).toBe("QUARTERS");
});
