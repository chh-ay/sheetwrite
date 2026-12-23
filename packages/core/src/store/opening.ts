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
/** A document that needs less is opened without a question while the memory can still grow by it. */
const SMALL_BYTES = 256 * MIB;
/** For what a workbook takes beside its cells, such as names, styles and undo steps. */
const SPARE_BYTES = 8 * MIB;

/** A cell takes 13 bytes, twice while its sheet moves from pages to dense cells. */
const CELL_BYTES = 26;
/** Beside the characters, of which one takes three bytes at most. */
const TEXT_BYTES = 64;
const FORMULA_BYTES = 768;

/** The most engine memory that the cells of `snapshot` take. */
function engine_bytes(snapshot: WorkbookSnapshot): number {
  let bytes = 0;
  for (const { cells: blocks } of snapshot.sheets) {
    for (const { cells } of blocks) {
      bytes += cells.length * CELL_BYTES;
      for (const { value } of cells) {
        if (value.kind === "formula") bytes += FORMULA_BYTES + 3 * value.src.length;
        else if (value.kind === "literal" && typeof value.value === "string") {
          bytes += TEXT_BYTES + 3 * value.value.length;
        }
      }
    }
  }

  return bytes;
}

/**
 * Throws when `engine` has no room for the cells of `snapshot`. An engine that
 * runs out of memory stops, and every open workbook with it.
 */
export function assertRoomForSnapshot(engine: EngineInstance, snapshot: WorkbookSnapshot): void {
  const needed = engine_bytes(snapshot) + SPARE_BYTES;
  const used = engine.getMemory().buffer.byteLength;
  if (needed < SMALL_BYTES && used + needed <= ENGINE_BYTES_MAX) return;
  if (engine.hasRoomFor(Math.ceil(needed / MIB))) return;

  throw new SheetwriteError(
    "resource-limit",
    "snapshot-allocate",
    errorMessage(
      "snapshot-out-of-memory",
      "Sheetwrite: the workbook needs more memory than is left, so it was not opened. Close other workbooks, or open it on a page of its own.",
    ),
    { context: { resource: "memory" } },
  );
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
