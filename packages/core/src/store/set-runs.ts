import type { CellAddress, Range } from "../types/coordinates.js";
import type { DocumentOp } from "../types/document.js";

type SetOp = Extract<DocumentOp, { op: "set" }>;

/** Consecutive `set` operations that one sparse block write applies. */
export interface SetRun {
  readonly patches: readonly SetOp[];
  /** The smallest rectangle that holds every written cell. */
  readonly bounds: Range;
  /** Each cell's row-major position in `bounds`, in the order of `patches`. */
  readonly offsets: Uint32Array;
}

/** The engine reads block offsets as 32-bit integers. */
const MAX_BLOCK_CELLS = 2 ** 32;

/** Past the `set`s from `patches[start]` on one sheet, or past that one operation. */
export function endOfSets(patches: readonly DocumentOp[], start: number): number {
  const first = patches[start];
  let end = start + 1;
  if (first?.op !== "set") return end;
  for (let next = patches[end]; next?.op === "set"; next = patches[++end]) {
    if (next.addr.sheet !== first.addr.sheet) break;
  }
  return end;
}

/**
 * The run of `set` operations from `patches[start]` that one sparse block
 * write takes: on one sheet, each cell in bounds and written once. A
 * reference value runs alone, since a reference to a missing cell fails its
 * write, which would fail the block whole. Null when `patches[start]` is no
 * `set` in bounds.
 *
 * One engine write per cell, each packing its own arrays, made a one-call
 * write of 3,000 cells cost as much as 3,000 separate calls.
 */
export function setRunAt(
  patches: readonly DocumentOp[],
  start: number,
  inBounds: (addr: CellAddress) => boolean,
): SetRun | null {
  const first = patches[start];
  if (first?.op !== "set" || !inBounds(first.addr)) return null;

  const sheet = first.addr.sheet;
  let top = first.addr.row;
  let bottom = top;
  let left = first.addr.col;
  let right = left;
  const run: SetOp[] = [first];
  const written = new Set<string>([`${top}:${left}`]);
  for (let index = start + 1; first.value.kind !== "ref" && index < patches.length; index++) {
    const patch = patches[index]!;
    if (patch.op !== "set" || patch.value.kind === "ref" || patch.addr.sheet !== sheet) break;
    const { row, col } = patch.addr;
    const key = `${row}:${col}`;
    if (written.has(key) || !inBounds(patch.addr)) break;

    const rows = Math.max(bottom, row) - Math.min(top, row) + 1;
    const cols = Math.max(right, col) - Math.min(left, col) + 1;
    if (rows * cols > MAX_BLOCK_CELLS) break;

    top = Math.min(top, row);
    bottom = Math.max(bottom, row);
    left = Math.min(left, col);
    right = Math.max(right, col);
    written.add(key);
    run.push(patch);
  }

  const width = right - left + 1;
  const offsets = new Uint32Array(run.length);
  for (let index = 0; index < run.length; index++) {
    const { row, col } = run[index]!.addr;
    offsets[index] = (row - top) * width + (col - left);
  }
  return {
    patches: run,
    bounds: { sheet, start: { row: top, col: left }, end: { row: bottom, col: right } },
    offsets,
  };
}
