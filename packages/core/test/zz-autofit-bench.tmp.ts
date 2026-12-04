// Scratch benchmark (not committed): one pivot edit through the UI path, with
// "Autofit column widths on update" off and on, over a wide pivot.
import { afterAll, beforeAll, it } from "bun:test";

import * as formulas from "@sheetwrite/formulas";

import {
  createGridFromSnapshot,
  type Grid,
  initSheetwrite,
  type WorkbookSnapshot,
} from "../src/index.js";
import { pivotOutputRange, updatePivot } from "../src/panels/pivot-update.js";
import { fittedWidths } from "../src/pivot-fit.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { PivotDefinition } from "../src/types/pivot.js";

const ROWS = 20_000;
const PRODUCTS = 60;
const ROUNDS = Number(process.env.ROUNDS ?? 40);
const VARIANT = process.env.VARIANT ?? "ab"; // "ab" (off vs on) or "aa" (off vs off)

let restore: () => void;
beforeAll(async () => {
  await initSheetwrite({ engine: formulas });
  restore = installCanvasTestStubs();
});
afterAll(() => restore());

function snapshot(rows_field: number): WorkbookSnapshot {
  const cells = [];
  cells.push({ rowOffset: 0, colOffset: 0, value: { kind: "literal" as const, value: "Region" } });
  cells.push({ rowOffset: 0, colOffset: 1, value: { kind: "literal" as const, value: "Product" } });
  cells.push({
    rowOffset: 0,
    colOffset: 2,
    value: { kind: "literal" as const, value: "Customer" },
  });
  cells.push({ rowOffset: 0, colOffset: 3, value: { kind: "literal" as const, value: "Amount" } });
  for (let row = 1; row <= ROWS; row++) {
    cells.push({
      rowOffset: row,
      colOffset: 0,
      value: { kind: "literal" as const, value: `Region ${row % 12}` },
    });
    cells.push({
      rowOffset: row,
      colOffset: 1,
      value: { kind: "literal" as const, value: `Product number ${row % PRODUCTS}` },
    });
    cells.push({
      rowOffset: row,
      colOffset: 2,
      value: { kind: "literal" as const, value: `Customer ${row % 1000}` },
    });
    cells.push({
      rowOffset: row,
      colOffset: 3,
      value: { kind: "literal" as const, value: (row * 37) % 1000 },
    });
  }
  const pivot: PivotDefinition = {
    id: "p",
    name: "P",
    source: { range: { sheet: "data", start: { row: 0, col: 0 }, end: { row: ROWS, col: 3 } } },
    anchor: { row: 2, col: 0 },
    rows: [rows_field],
    columns: [1],
    values: [{ field: 3, aggregation: "SUM" }],
  };
  const columns = (count: number) =>
    Array.from({ length: count }, (_, col) => ({
      key: `c${col}`,
      header: `c${col}`,
      width: 64,
      type: "general" as const,
    }));
  return {
    schemaVersion: 1,
    workbook: { activeSheet: "report" },
    sheets: [
      {
        id: "data",
        name: "Data",
        order: 0,
        rowCount: ROWS + 1,
        columns: columns(4),
        cells: [{ startRow: 0, startCol: 0, rowCount: ROWS + 1, colCount: 4, cells }],
      },
      {
        id: "report",
        name: "Report",
        order: 1,
        rowCount: 1100,
        columns: columns(70),
        pivots: [pivot],
        cells: [],
      },
    ],
  } as WorkbookSnapshot;
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)]!;
}

function run(label: string, rows_field: number): void {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const grid: Grid = createGridFromSnapshot(host, snapshot(rows_field));
  const result = grid.getPivotResult("report", "p");
  const times: Record<string, number[]> = { a: [], b: [] };
  let aggregation: "SUM" | "AVERAGE" = "SUM";
  for (let round = 0; round < ROUNDS * 2 + 4; round++) {
    const side = round % 2 === 0 ? "a" : "b";
    const autofit = side === "b" && VARIANT === "ab";
    const pivot = grid.getPivots("report")[0]!;
    aggregation = aggregation === "SUM" ? "AVERAGE" : "SUM";
    const next = {
      ...pivot,
      autofitColumns: autofit,
      values: [{ field: 3, aggregation }],
    } as PivotDefinition;
    const start = performance.now();
    updatePivot(grid, "report", next);
    const elapsed = performance.now() - start;
    if (round >= 4) times[side]!.push(elapsed);
  }
  const a = median(times.a!);
  const b = median(times.b!);
  console.log(
    `${label} [${VARIANT}] output ${result?.rows}x${result?.cols}: A median ${a.toFixed(2)} ms, B median ${b.toFixed(2)} ms, B/A ${(b / a).toFixed(3)}`,
  );
  const range = pivotOutputRange(grid, "report", "p")!;
  const cols = Array.from(
    { length: range.end.col - range.start.col + 1 },
    (_, i) => range.start.col + i,
  );
  const rws = { start: range.start.row, end: range.end.row + 1 };
  const t: number[] = [],
    f: number[] = [];
  const ctx = document.createElement("canvas").getContext("2d")!;
  const cache = new Map<string, number>();
  const sheet = grid.store.getWorkbook().sheets.find((s) => s.id === "report")!;
  for (let i = 0; i < 20; i++) {
    const s0 = performance.now();
    const view = grid.store.getVisibleWindow("report", rws, cols);
    const s1 = performance.now();
    fittedWidths(
      view,
      cols.map((c) => sheet.columns[c]!),
      { context: ctx, fontOf: () => "12px sans-serif", padding: 12, cache },
    );
    const s2 = performance.now();
    t.push(s1 - s0);
    f.push(s2 - s1);
    const s3 = performance.now();
    grid.store.getDataWindow?.("report", rws, cols);
    const s4 = performance.now();
    grid.getPivotResult("report", "p");
    const s5 = performance.now();
    (globalThis as any).dw ??= [];
    (globalThis as any).dw.push(s4 - s3);
    (globalThis as any).pr ??= [];
    (globalThis as any).pr.push(s5 - s4);
  }
  console.log(
    `${label}: window median ${median(t).toFixed(2)} ms, fittedWidths median ${median(f).toFixed(2)} ms, dataWindow ${median((globalThis as any).dw).toFixed(2)}, pivotResult ${median((globalThis as any).pr).toFixed(2)}`,
  );
  (globalThis as any).dw = [];
  (globalThis as any).pr = [];
  grid.destroy();
}

it("pivot edit with autofit off and on", () => {
  run("wide short (12 x 61)", 0);
  run("wide tall (1000 x 61)", 2);
}, 600_000);
