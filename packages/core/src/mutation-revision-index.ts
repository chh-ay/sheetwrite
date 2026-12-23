import { movedCellBounds } from "./operation-facts.js";
import { normalizedRange } from "./store/ranges.js";
import { unconfirmedEdits } from "./transaction-admission.js";
import type { CellAddress, Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { Grid } from "./types/grid.js";

interface RevisionRectangle {
  readonly range: Range;
  readonly revision: number;
}

export interface MutationRevisionStats {
  readonly points: number;
  readonly rectangles: number;
  readonly retainedRequests: number;
  readonly retainedRevisions: number;
}

/**
 * Request-scoped local-mutation index for datasource race protection.
 *
 * Mutations are retained only while a datasource request old enough to observe
 * them is in flight. Sparse operations use point records; dense operations use
 * one rectangle record regardless of addressed area.
 */
export class MutationRevisionIndex {
  private readonly points = new Map<string, number>();
  private rectangles: RevisionRectangle[] = [];
  private readonly retained = new Map<number, number>();
  private retained_requests = 0;

  retainRevision(revision: number): () => void {
    this.retained.set(revision, (this.retained.get(revision) ?? 0) + 1);
    this.retained_requests += 1;
    this.prune();

    let released = false;
    return () => {
      if (released) return;
      released = true;
      const count = this.retained.get(revision);
      if (count === undefined) return;
      if (count === 1) this.retained.delete(revision);
      else this.retained.set(revision, count - 1);
      this.retained_requests -= 1;
      this.prune();
    };
  }

  record(operations: readonly DocumentOp[], revision: number): void {
    if (this.retained_requests === 0) return;

    for (const range of operations.flatMap(edited_areas)) {
      const { sheet, start, end } = range;
      if (start.row === end.row && start.col === end.col) {
        this.record_point({ sheet, ...start }, revision);
      } else this.rectangles.push({ range, revision });
    }
    this.prune();
  }

  isNewerThan(address: CellAddress, revision: number): boolean {
    if ((this.points.get(point_key(address)) ?? -1) > revision) return true;
    for (const rectangle of this.rectangles) {
      if (rectangle.revision <= revision || rectangle.range.sheet !== address.sheet) continue;
      if (
        address.row >= rectangle.range.start.row &&
        address.row <= rectangle.range.end.row &&
        address.col >= rectangle.range.start.col &&
        address.col <= rectangle.range.end.col
      ) {
        return true;
      }
    }
    return false;
  }

  clear(): void {
    this.points.clear();
    this.rectangles = [];
    this.retained.clear();
    this.retained_requests = 0;
  }

  stats(): MutationRevisionStats {
    return {
      points: this.points.size,
      rectangles: this.rectangles.length,
      retainedRequests: this.retained_requests,
      retainedRevisions: this.retained.size,
    };
  }

  private record_point(address: CellAddress, revision: number): void {
    const key = point_key(address);
    if ((this.points.get(key) ?? -1) < revision) this.points.set(key, revision);
  }

  private prune(): void {
    if (this.retained_requests === 0) {
      this.points.clear();
      this.rectangles = [];
      return;
    }
    let oldest = Number.POSITIVE_INFINITY;
    for (const revision of this.retained.keys()) oldest = Math.min(oldest, revision);
    for (const [key, revision] of this.points) {
      if (revision <= oldest) this.points.delete(key);
    }
    this.rectangles = this.rectangles.filter((rectangle) => rectangle.revision > oldest);
  }
}

/** The cells of edits that the server may not have, as they are on the sheet now. */
export function unconfirmedAreas(grid: Grid): readonly Range[] {
  return unconfirmedEdits(grid).flatMap(edited_areas);
}

/** The cells that `operation` writes; none for one that inserts, removes or moves whole lines. */
function edited_areas(operation: DocumentOp): Range[] {
  switch (operation.op) {
    case "set": {
      const { sheet, row, col } = operation.addr;
      return [{ sheet, start: { row, col }, end: { row, col } }];
    }
    case "setRange": {
      const { sheet, start } = normalizedRange(operation.range);
      return operation.cells.map((cell) => {
        const place = { row: start.row + cell.rowOffset, col: start.col + cell.colOffset };
        return { sheet, start: place, end: place };
      });
    }
    case "setBlock":
    case "restoreBlock":
    case "permuteRows":
    case "clearRange":
    case "setRangeStyle":
      return [normalizedRange(operation.range)];
    case "moveCells":
      return movedCellBounds(operation);
    default:
      return [];
  }
}

function point_key(address: CellAddress): string {
  return `${address.sheet}:${address.row}:${address.col}`;
}
