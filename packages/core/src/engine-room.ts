// An engine that runs out of memory stops, and every open workbook with it. A workbook that could
// take more than is left therefore opens in an engine of its own first, which may stop.

import type { EngineInstance } from "@sheetwrite/wasm";
import { createEngineFromModule } from "@sheetwrite/wasm";

import { isEngineFault, isEngineTrap } from "./engine.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";

const MIB = 1024 * 1024;
const ENGINE_BYTES_MAX = 2 ** 32;
/**
 * Twice the most engine memory that a byte of an unpacked file took in our test workbooks; small
 * formulas take the most.
 */
const ENGINE_BYTES_PER_INPUT_BYTE = 16;
const ALLOCATION_MESSAGE = /allocation|capacity|memory|resource limit|out of bounds memory access/i;

function bytes_left(engine: EngineInstance): number {
  return ENGINE_BYTES_MAX - engine.getMemory().buffer.byteLength;
}

/** Whether a workbook of `inputBytes` could need more memory than `engine` has left. */
export function couldFillEngine(engine: EngineInstance, inputBytes: number): boolean {
  return inputBytes * ENGINE_BYTES_PER_INPUT_BYTE > bytes_left(engine);
}

export function noRoomError(
  operation: "snapshot-allocate" | "xlsx-import",
  cause?: unknown,
): SheetwriteError {
  return new SheetwriteError(
    "resource-limit",
    operation,
    errorMessage(
      "workbook-out-of-memory",
      "Sheetwrite: the workbook needs more memory than is left, so it was not opened. Close other workbooks, or open it on a page of its own.",
    ),
    { cause, context: { resource: "memory" } },
  );
}

/** Whether creating or filling a store failed for want of memory. */
export function isAllocationFailure(error: unknown): boolean {
  if (isEngineFault(error)) return false;
  if (error instanceof RangeError) return true;
  if (error instanceof SheetwriteError) return error.code === "resource-limit";
  if (typeof error === "string") return ALLOCATION_MESSAGE.test(error);
  if (isEngineTrap(error)) return true;
  return error instanceof Error && ALLOCATION_MESSAGE.test(error.message);
}

/** An app's own limit has the same code, and opening the workbook gives that reason. */
function is_out_of_memory(error: unknown): boolean {
  if (isEngineTrap(error)) return true;
  if (error instanceof SheetwriteError) return error.context?.resource === "memory";
  return isAllocationFailure(error);
}

/**
 * What `open` makes a new engine grow by, or `undefined` when a whole engine is too small. Any
 * other failure is left to opening the workbook for real, which gives the reason.
 */
function rehearsed_bytes(
  engine: EngineInstance,
  open: (rehearsal: EngineInstance) => void,
): number | undefined {
  const rehearsal = createEngineFromModule(engine.getModule());
  const memory = rehearsal.getMemory();
  const bytes_before = memory.buffer.byteLength;
  try {
    open(rehearsal);
  } catch (error) {
    if (rehearsal.firstPanic() === undefined && is_out_of_memory(error)) return undefined;
  } finally {
    rehearsal.retire();
  }

  return memory.buffer.byteLength - bytes_before;
}

/**
 * Whether `engine` has room for what `open` does, which runs in another engine. `reserve` gives
 * the bytes to have ready for the bytes it took. Nothing in `engine` changes.
 */
export function hasRoomToOpen(
  engine: EngineInstance,
  open: (rehearsal: EngineInstance) => void,
  reserve: (bytes: number) => number = (bytes) => bytes,
): boolean {
  const taken = rehearsed_bytes(engine, open);
  if (taken === undefined) return false;

  const needed = reserve(taken);
  // The memory in use can have free space too, which only the engine knows.
  return needed <= bytes_left(engine) || engine.hasRoomFor(Math.ceil(needed / MIB));
}
