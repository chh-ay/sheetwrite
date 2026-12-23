// What a store checks when it opens a document that exists. Only memory limits its size then: see
// `openingLimits`.

import type { EngineInstance } from "@sheetwrite/wasm";

import { errorMessage } from "../error-text.js";
import { SheetwriteError } from "../errors.js";
import { warnDataProblem } from "../host-data.js";
import type { WorkbookSnapshot } from "../types/document.js";
import type { Problem } from "../types/problem.js";

const MIB = 1024 * 1024;
const ENGINE_BYTES_MAX = 2 ** 32;
/** For what a workbook takes beside its cells, such as names, styles and undo steps. */
const SPARE_BYTES = 8 * MIB;

// What opening 500,000 cells of each kind made the engine's memory grow by, for each cell.
const CELL_BYTES = 40;
const TEXT_BYTES = 160;
const FORMULA_BYTES = 960;
/** For each character, or three times that beyond Latin letters. */
const CHARACTER_BYTES = 3;
const BEYOND_LATIN = /[^\0-\u00ff]/;

function text_bytes(text: string): number {
  const character = BEYOND_LATIN.test(text) ? 3 * CHARACTER_BYTES : CHARACTER_BYTES;
  return TEXT_BYTES + character * text.length;
}

/** The engine memory that the cells of `snapshot` take. With `seen`, equal texts count once. */
function engine_bytes(snapshot: WorkbookSnapshot, seen?: Set<string>): number {
  let bytes = SPARE_BYTES;
  for (const { cells: blocks } of snapshot.sheets) {
    for (const { cells } of blocks) {
      bytes += cells.length * CELL_BYTES;
      for (const { value } of cells) {
        if (value.kind === "formula") bytes += FORMULA_BYTES + CHARACTER_BYTES * value.src.length;
        if (value.kind !== "literal" || typeof value.value !== "string") continue;
        if (seen?.has(value.value)) continue;
        seen?.add(value.value);
        bytes += text_bytes(value.value);
      }
    }
  }

  return bytes;
}

export function noRoomError(cause?: unknown): SheetwriteError {
  return new SheetwriteError(
    "resource-limit",
    "snapshot-allocate",
    errorMessage(
      "snapshot-out-of-memory",
      "Sheetwrite: the workbook needs more memory than is left, so it was not opened. Close other workbooks, or open it on a page of its own.",
    ),
    { cause, context: { resource: "memory" } },
  );
}

/**
 * Throws when `engine` has no room for the cells of `snapshot`. An engine that
 * runs out of memory stops, and every open workbook with it.
 */
export function assertRoomForSnapshot(engine: EngineInstance, snapshot: WorkbookSnapshot): void {
  const left = ENGINE_BYTES_MAX - engine.getMemory().buffer.byteLength;
  if (engine_bytes(snapshot) <= left) return;

  const needed = engine_bytes(snapshot, new Set());
  // The memory in use can have free space. The engine keeps what the question makes it take, so
  // it comes last.
  if (needed <= left || engine.hasRoomFor(Math.ceil(needed / MIB))) return;

  throw noRoomError();
}

/** The workbooks opened with more filled cells than their users' edits may reach. */
const OPENED_ABOVE_LIMIT = new WeakMap<object, Problem>();

/** Tells the app that `store` opened such a workbook, now or when a grid shows it. */
export function reportOpenedAboveLimit(
  store: object,
  filled: number,
  max: number,
  tell: (problem: Problem) => void = warnDataProblem,
): void {
  const problem: Problem = {
    code: "above-cell-limit",
    severity: "warning",
    message: `The workbook has ${filled.toLocaleString("en-US")} filled cells, more than the limit of ${max.toLocaleString("en-US")} for edits.`,
    hint: "It works as usual, but an edit that adds cells is refused until enough others are cleared.",
  };
  OPENED_ABOVE_LIMIT.set(store, problem);
  tell(problem);
}

/** What {@link reportOpenedAboveLimit} told about `store`, for the listeners of its grid. */
export function openedAboveLimit(store: object): Problem | undefined {
  return OPENED_ABOVE_LIMIT.get(store);
}
