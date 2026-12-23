import { isRowEdit, movedCellBounds, type RowEditOp } from "./operation-facts.js";
import { areasAfter, reachOf } from "./others-cells.js";
import { moveRemap, normalizedRange, rangesIntersect } from "./store/ranges.js";
import {
  onUnconfirmedChange,
  type UnconfirmedCommit,
  unconfirmedCommits,
  unconfirmedRowChanges,
} from "./transaction-admission.js";
import type { CellAddress, Range, SheetId } from "./types/coordinates.js";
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

/** Rows that lie one after another on the server, too. */
export interface ServerRows {
  /** `null` for rows that the server doesn't have. */
  readonly start: number | null;
  readonly count: number;
}

/** What an answer of the data source may not contain yet: edits that the server hasn't confirmed. */
export class UnconfirmedEdits {
  /** Row changes that were sent at least once. The server can have them although a send failed. */
  private readonly sent = new WeakSet<UnconfirmedCommit>();

  constructor(private readonly grid: Grid) {}

  onChange(listener: () => void): void {
    onUnconfirmedChange(this.grid, () => {
      for (const commit of unconfirmedRowChanges(this.grid)) {
        if (commit.status === "sending") this.sent.add(commit);
      }
      listener();
    });
  }

  /** The cells near `range` that they wrote, where those are now. */
  areasIn(range: Range): readonly Range[] {
    const lists = unconfirmedCommits(this.grid).map(({ operations }) => operations);
    const is_near = (area: Range) => rangesIntersect(area, range);
    if (lists.every((operations) => reachOf(operations).moving.length === 0)) {
      return lists.flatMap((operations) => areas_of(operations).filter(is_near));
    }

    let areas: Range[] = [];
    for (const operation of lists.flat()) {
      const moved = areasAfter(areas, operation);
      if (moved !== areas) areas = [...moved];
      areas.push(...edited_areas(operation));
    }
    return areas.filter(is_near);
  }

  /**
   * What the server knows of the row changes: nothing (`unsent`), perhaps all while one is on its
   * way (`sending`), or perhaps all after a send failed (`unsure`).
   */
  rowChanges(sheet: SheetId): "none" | "unsent" | "sending" | "unsure" {
    let state: "none" | "unsent" | "unsure" = "none";
    for (const commit of unconfirmedRowChanges(this.grid)) {
      if (row_edits_of(commit, sheet).length === 0) continue;
      if (commit.status === "sending") return "sending";
      if (this.sent.has(commit)) state = "unsure";
      else if (state === "none") state = "unsent";
    }
    return state;
  }

  rowEditCount(sheet: SheetId): number {
    return row_edits(this.grid, sheet).length;
  }

  /** Where the server has `row`, for as many of the `count` rows from it as lie together there. */
  serverRows(sheet: SheetId, row: number, count: number): ServerRows {
    let start = row;
    let together = count;
    for (const edit of row_edits(this.grid, sheet).toReversed()) {
      const before = before_edit(edit, start);
      together = Math.min(together, before.count);
      if (before.start === null) return { start: null, count: together };
      start = before.start;
    }
    return { start, count: together };
  }
}

function row_edits(grid: Grid, sheet: SheetId): RowEditOp[] {
  return unconfirmedRowChanges(grid).flatMap((commit) => row_edits_of(commit, sheet));
}

function row_edits_of({ operations }: UnconfirmedCommit, sheet: SheetId): RowEditOp[] {
  return operations.filter(isRowEdit).filter((edit) => edit.sheet === sheet);
}

/** Where `row` was before `edit`, and how many rows from it on were in the same order there. */
function before_edit(edit: RowEditOp, row: number): ServerRows {
  const { count } = edit;
  const rest = Number.POSITIVE_INFINITY;
  if (edit.op === "addRows") {
    if (row < edit.at) return { start: row, count: edit.at - row };
    if (row < edit.at + count) return { start: null, count: edit.at + count - row };
    return { start: row - count, count: rest };
  }
  if (edit.op === "removeRows") {
    return row < edit.at
      ? { start: row, count: edit.at - row }
      : { start: row + count, count: rest };
  }

  const { from } = edit;
  const landed = moveRemap(from, count, edit.to)(from);
  if (row >= landed && row < landed + count) {
    return { start: from + row - landed, count: landed + count - row };
  }

  // Without the moved rows, the others kept their order; `from` is where the gap was.
  const among_others = row < landed ? row : row - count;
  const until_landed = row < landed ? landed - row : rest;
  if (among_others < from) {
    return { start: among_others, count: Math.min(until_landed, from - among_others) };
  }
  return { start: among_others + count, count: until_landed };
}

const areas_by_list = new WeakMap<readonly DocumentOp[], readonly Range[]>();

/** Kept for each list, because every page asks again. */
function areas_of(operations: readonly DocumentOp[]): readonly Range[] {
  let areas = areas_by_list.get(operations);
  if (!areas) areas_by_list.set(operations, (areas = operations.flatMap(edited_areas)));
  return areas;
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
