import { mulberry32 } from "./dataset.js";

// The cold-start suite's fixture and the shapes its pages report. Both grids
// start from the same row arrays: a task list whose completed rows are locked
// and whose Status and Priority columns are dropdowns. The pages and the
// driver (cold-start-bench.ts) share this module.

export const COLD_START_PROTOCOL_VERSION = 1;
export const COLD_START_SEED = 0x7a5c_0001;
export const COLD_START_DEFAULT_ROWS = 2_000;
export const COLD_START_WINDOW = { width: 1_280, height: 800 } as const;

export const STATUS_VALUES = ["Open", "In progress", "Blocked", "Done"] as const;
export const PRIORITY_VALUES = ["Low", "Medium", "High", "Urgent"] as const;
/** A row whose status is this one is completed, and both grids lock it. */
export const COMPLETED_STATUS = "Done";
const COMPLETED_SHARE = 0.3;
const OWNERS = ["Avery", "Blake", "Casey", "Devon", "Emery", "Finley", "Harper", "Jordan"] as const;
const VERBS = ["Review", "Draft", "Ship", "Test", "Plan", "Audit", "Price", "Order"] as const;
const SUBJECTS = ["invoice", "contract", "release", "budget", "shipment", "survey"] as const;
const MAX_HOURS = 40;
const DUE_YEAR = 2026;
const MONTHS_PER_YEAR = 12;
const DAYS_PER_MONTH = 28;

export type ColdStartColumnType = "number" | "text" | "dropdown";

export interface ColdStartColumn {
  readonly key: string;
  readonly header: string;
  readonly width: number;
  readonly type: ColdStartColumnType;
  /** The dropdown's choices. */
  readonly source?: readonly string[];
}

export const COLD_START_COLUMNS: readonly ColdStartColumn[] = [
  { key: "id", header: "ID", width: 70, type: "number" },
  { key: "task", header: "Task", width: 200, type: "text" },
  { key: "owner", header: "Owner", width: 110, type: "text" },
  { key: "status", header: "Status", width: 110, type: "dropdown", source: STATUS_VALUES },
  { key: "priority", header: "Priority", width: 100, type: "dropdown", source: PRIORITY_VALUES },
  { key: "hours", header: "Hours", width: 80, type: "number" },
  { key: "due", header: "Due", width: 110, type: "text" },
  { key: "notes", header: "Notes", width: 240, type: "text" },
];

export const COLD_START_COL = {
  id: 0,
  task: 1,
  owner: 2,
  status: 3,
  priority: 4,
  hours: 5,
  due: 6,
  notes: 7,
} as const;

export type ColdStartCell = string | number;
export type ColdStartRow = ColdStartCell[];

function pick<T>(values: readonly T[], random: () => number): T {
  const value = values[Math.floor(random() * values.length)];
  if (value === undefined) throw new RangeError("pick needs a non-empty list");
  return value;
}

/** The row arrays both grids start from: the same `(count, seed)` gives the same rows. */
export function makeColdStartRows(count: number, seed: number = COLD_START_SEED): ColdStartRow[] {
  const random = mulberry32(seed);
  const rows: ColdStartRow[] = [];
  for (let row = 0; row < count; row++) {
    const status =
      random() < COMPLETED_SHARE ? COMPLETED_STATUS : pick(STATUS_VALUES.slice(0, -1), random);
    const month = String(1 + Math.floor(random() * MONTHS_PER_YEAR)).padStart(2, "0");
    const day = String(1 + Math.floor(random() * DAYS_PER_MONTH)).padStart(2, "0");
    rows.push([
      row + 1,
      `${pick(VERBS, random)} ${pick(SUBJECTS, random)} ${row + 1}`,
      pick(OWNERS, random),
      status,
      pick(PRIORITY_VALUES, random),
      Math.round(random() * MAX_HOURS * 4) / 4,
      `${DUE_YEAR}-${month}-${day}`,
      row % 5 === 0 ? `Follow up with ${pick(OWNERS, random)}` : "",
    ]);
  }
  return rows;
}

export function isCompletedRow(row: ColdStartRow): boolean {
  return row[COLD_START_COL.status] === COMPLETED_STATUS;
}

/** Cells the bulk write sets: Owner, Status and Hours of the first 1,000 unlocked rows. */
export const BULK_WRITE_CELLS = 3_000;
const BULK_WRITE_ROWS = 1_000;

export interface CellWrite {
  readonly row: number;
  readonly col: number;
  readonly value: ColdStartCell;
}

/**
 * The bulk write's cells. It skips locked rows, so neither grid refuses any
 * of them. Each `pass` writes other values, so a later write changes every cell
 * again instead of rewriting the values it already holds.
 */
export function bulkWriteCells(rows: readonly ColdStartRow[], pass: number): CellWrite[] {
  const writes: CellWrite[] = [];
  for (let row = 0; row < rows.length && writes.length < BULK_WRITE_CELLS; row++) {
    const cells = rows[row];
    if (cells === undefined || isCompletedRow(cells)) continue;
    writes.push(
      { row, col: COLD_START_COL.owner, value: `Owner ${row}.${pass}` },
      { row, col: COLD_START_COL.status, value: pass % 2 === 0 ? "In progress" : "Blocked" },
      { row, col: COLD_START_COL.hours, value: (row % MAX_HOURS) + pass + 0.5 },
    );
  }
  if (writes.length !== BULK_WRITE_CELLS) {
    throw new RangeError(`the bulk write needs ${BULK_WRITE_ROWS} unlocked rows`);
  }
  return writes;
}

/** Frames of the scroll measurement, and the pixels each frame scrolls down. */
export const SCROLL_FRAMES = 240;
export const SCROLL_STEP_PX = 32;
/** A frame that takes at least this many median frame intervals dropped a frame: a stutter. */
export const STUTTER_INTERVALS = 2;
/** A task that runs longer than this blocks input (the long-task threshold). */
export const LONG_TASK_MS = 50;
/** After the sheet shows, the page waits this long before reporting, so late loads count. */
export const SETTLE_MS = 1_000;

export type ColdStartGrid = "sheetwrite" | "handsontable";
/** `initial`: rules on the sheet `createGrid` gets; `after-mount`: set on the grid after it. */
export type ColdStartRules = "initial" | "after-mount";
export type ColdStartVariant = "handsontable" | "sheetwrite" | "sheetwrite-after-mount";

export const COLD_START_VARIANTS: readonly ColdStartVariant[] = [
  "handsontable",
  "sheetwrite",
  "sheetwrite-after-mount",
];

export function variantPage(variant: ColdStartVariant): string {
  if (variant === "handsontable") return "/handsontable.html";
  return variant === "sheetwrite" ? "/sheetwrite.html" : "/sheetwrite.html?rules=after-mount";
}

/** Milliseconds since navigation start; a mark's span starts and ends at once. */
export interface PhaseSpan {
  readonly name: string;
  readonly startMs: number;
  readonly endMs: number;
}

export type AssetKind = "html" | "js" | "css" | "wasm" | "other";

export interface AssetLoad {
  readonly path: string;
  readonly kind: AssetKind;
  readonly transferBytes: number;
  readonly encodedBytes: number;
  readonly decodedBytes: number;
  readonly responseEndMs: number;
}

export interface LongTask {
  readonly startMs: number;
  readonly durationMs: number;
}

/** What a page reports about its own load, once it has settled. */
export interface PageLoadReport {
  readonly grid: ColdStartGrid;
  readonly rules: ColdStartRules | null;
  readonly rows: number;
  /**
   * The first frame whose cells show real values. Sheetwrite's loading cover
   * starts to fade out in that frame; neither a skeleton nor a cover counts.
   */
  readonly firstValuesFrameMs: number;
  /** Sheetwrite: the first frame after the loading cover left the page. */
  readonly coverRemovedMs: number | null;
  readonly phases: readonly PhaseSpan[];
  readonly longTasks: readonly LongTask[];
  readonly assets: readonly AssetLoad[];
  readonly domNodes: number;
}

export interface ScrollReport {
  readonly frames: number;
  /** Time between frames: a 60 Hz screen shows 16.7 ms however little a frame costs. */
  readonly worstFrameMs: number;
  readonly medianFrameMs: number;
  /** Main-thread time from a frame's scroll event to the end of its rendering. */
  readonly worstFrameWorkMs: number;
  readonly medianFrameWorkMs: number;
  readonly stutters: number;
  readonly averageFps: number;
  readonly scrolledPx: number;
}

/** `batch`: one call writes every cell; `cells`: one call per cell, as a loop over an API does. */
export type BulkWriteMode = "batch" | "cells";

export interface BulkWriteReport {
  readonly mode: BulkWriteMode;
  readonly cells: number;
  /** From the call until the grid holds every value. */
  readonly applyMs: number;
  /** From the call until the frame after it is painted. */
  readonly paintedMs: number;
  /** Written cells that read back the value written; must equal `cells`. */
  readonly verifiedCells: number;
}

export function assetKind(path: string): AssetKind {
  if (path.endsWith(".js") || path.endsWith(".mjs")) return "js";
  if (path.endsWith(".css")) return "css";
  if (path.endsWith(".wasm")) return "wasm";
  if (path.endsWith(".html") || path.endsWith("/")) return "html";
  return "other";
}
