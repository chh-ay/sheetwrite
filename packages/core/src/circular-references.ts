/**
 * The circular references a grid follows while iterative calculation is
 * off: the loops the store reports after each change, the cell Excel's
 * status bar names ("Circular References: A1"), and Excel's one-time warning.
 */

import type { CellAddress } from "./types/coordinates.js";
import type { ChangeEvent } from "./types/transaction.js";

/** The title and text of Excel's circular-reference warning. */
export const CIRCULAR_REFERENCE_TITLE = "Circular Reference Warning";
export const CIRCULAR_REFERENCE_WARNING =
  "There are one or more circular references where a formula refers to its own cell either directly or indirectly. This might cause them to calculate incorrectly. Try removing or changing these references, or moving the formulas to different cells.";

type Loops = readonly (readonly CellAddress[])[];

/** A cell's key in the sets of circular-reference cells. */
function key_of(cell: CellAddress): string {
  return `${cell.sheet}\u0000${cell.row}\u0000${cell.col}`;
}

/**
 * The loops of a packed engine list, sheet handles mapped to sheet ids:
 * per loop, its cell count, then each cell's sheet, row and column.
 */
export function circularLoopsFromPacked(
  packed: Uint32Array,
  sheetIds: readonly string[],
): CellAddress[][] {
  const loops: CellAddress[][] = [];
  for (let index = 0; index < packed.length;) {
    const count = packed[index++]!;
    const cells: CellAddress[] = [];
    for (let cell = 0; cell < count; cell++, index += 3) {
      const sheet = sheetIds[packed[index]!];
      if (sheet !== undefined)
        cells.push({ sheet, row: packed[index + 1]!, col: packed[index + 2]! });
    }
    if (cells.length > 0) loops.push(cells);
  }
  return loops;
}

/** What a change that closed a new loop reports. */
export interface ClosedLoop {
  readonly cell: CellAddress;
  readonly loops: Loops;
  /** Whether the grid warns now: the first loop a local edit closed. */
  readonly warn: boolean;
}

export class CircularReferences {
  private loops: Loops = [];
  private named: CellAddress | null = null;
  private warned = false;

  /** The loops a grid opens with; it names their first cell, without a warning. */
  constructor(loops: Loops) {
    this.loops = loops;
    this.named = loops[0]?.[0] ?? null;
  }

  /** The cell the status bar names, or null without a circular reference. */
  get cell(): CellAddress | null {
    return this.named;
  }

  /**
   * Follows the `loops` the store returns after `event`. The store returns
   * the same list until a formula starts or stops showing a circular
   * reference, so most changes stop at once. The named cell stays while its
   * loop lasts; otherwise it is the last cell the change entered on a loop,
   * as Excel names it. Returns what to report when a new loop closed.
   */
  follow(loops: Loops, event: ChangeEvent): ClosedLoop | null {
    if (loops === this.loops) return null;
    const before = new Set(this.loops.flat().map(key_of));
    this.loops = loops;
    const members = new Set(loops.flat().map(key_of));
    if (this.named === null || !members.has(key_of(this.named))) {
      let entered: CellAddress | undefined;
      for (const change of event.changes) {
        if (members.has(key_of(change.addr))) entered = change.addr;
      }
      this.named = entered ?? loops[0]?.[0] ?? null;
    }
    const cell = this.named;
    if (cell === null || [...members].every((key) => before.has(key))) return null;
    const warn = !this.warned && event.source === "local" && event.commitReason !== "api";
    if (warn) this.warned = true;
    return { cell, loops, warn };
  }
}
