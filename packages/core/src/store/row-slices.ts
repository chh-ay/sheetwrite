import type { HistoryAction, HistoryPart } from "../history.js";
import type { CellErrorCode } from "../types/cell.js";
import type { CellAddress, Range } from "../types/coordinates.js";
import type { DocumentOp } from "../types/document.js";
import { normalizedRange } from "./ranges.js";

/** A write whose rows the protection policy can apply apart from each other. */
export type RowSliceableOp = Extract<DocumentOp, { op: "setBlock" | "setRange" | "clearRange" }>;

type SparseEntries<T> = Array<[number, T]>;
type RangeCell = Extract<DocumentOp, { op: "setRange" }>["cells"][number];

const slice_sources = new WeakMap<DocumentOp, DocumentOp>();

/** Whether the protection policy can apply `op` one row at a time. */
export function isRowSliceable(op: DocumentOp): op is RowSliceableOp {
  return op.op === "setBlock" || op.op === "setRange" || op.op === "clearRange";
}

/**
 * The slices among `operations`, by the operation the protection policy cut
 * each from. History reads them to undo the rows a slice wrote, because the
 * operation it captured before the write did not commit.
 */
export function rowSlicesBySource(
  operations: readonly DocumentOp[],
): Map<DocumentOp, DocumentOp[]> {
  const by_source = new Map<DocumentOp, DocumentOp[]>();
  for (const operation of operations) {
    const source = slice_sources.get(operation);
    if (!source) continue;
    const slices = by_source.get(source);
    if (slices) slices.push(operation);
    else by_source.set(source, [operation]);
  }
  return by_source;
}

/** Record that `slice` holds some rows of `source`. */
export function markRowSlice(slice: DocumentOp, source: DocumentOp): void {
  slice_sources.set(slice, source);
}

/**
 * Cuts one write into row slices. The sparse parts of the write (formulas,
 * references, errors, or the cells of a range write) are grouped by row once,
 * so slicing every row of a write costs one pass over it.
 */
export class RowSlicer {
  /** The rows and columns of the write, start before end. */
  readonly bounds: Range;
  private readonly op: RowSliceableOp;
  private readonly cells_by_row: Map<number, RangeCell[]> | undefined;
  private readonly formulas_by_row: Map<number, SparseEntries<string>> | undefined;
  private readonly refs_by_row: Map<number, SparseEntries<CellAddress>> | undefined;
  private readonly errors_by_row: Map<number, SparseEntries<CellErrorCode>> | undefined;

  constructor(op: RowSliceableOp) {
    this.op = op;
    this.bounds = normalizedRange(op.range);
    if (op.op === "setRange") {
      this.cells_by_row = new Map();
      for (const cell of op.cells) {
        const row = this.cells_by_row.get(cell.rowOffset);
        if (row) row.push(cell);
        else this.cells_by_row.set(cell.rowOffset, [cell]);
      }
    } else if (op.op === "setBlock") {
      const width = op.block.colCount;
      this.formulas_by_row = group_by_row(op.block.formulas, width);
      this.refs_by_row = group_by_row(op.block.refs, width);
      this.errors_by_row = group_by_row(op.block.errors, width);
    }
  }

  /** Whether the write changes anything on `row`: a range write can skip rows. */
  writes(row: number): boolean {
    return this.cells_by_row ? this.cells_by_row.has(row - this.bounds.start.row) : true;
  }

  /**
   * Rows `first` to `last` of the write, as an operation of the same kind;
   * undefined when a range write has no cell on those rows.
   */
  slice(first: number, last: number): RowSliceableOp | undefined {
    const { op, bounds } = this;
    const range: Range = {
      sheet: bounds.sheet,
      start: { row: first, col: bounds.start.col },
      end: { row: last, col: bounds.end.col },
    };
    const offset = first - bounds.start.row;
    const row_count = last - first + 1;

    if (op.op === "clearRange") return { ...op, range };

    if (op.op === "setRange") {
      const cells: RangeCell[] = [];
      for (let row = offset; row < offset + row_count; row++) {
        for (const cell of this.cells_by_row?.get(row) ?? []) {
          cells.push(offset === 0 ? cell : { ...cell, rowOffset: cell.rowOffset - offset });
        }
      }
      return cells.length > 0 ? { ...op, range, cells } : undefined;
    }

    const { block } = op;
    const from = offset * block.colCount;
    const to = from + row_count * block.colCount;
    const in_rows = <T>(by_row: Map<number, SparseEntries<T>> | undefined): SparseEntries<T> => {
      const entries: SparseEntries<T> = [];
      for (let row = offset; row < offset + row_count; row++) {
        for (const [cell, value] of by_row?.get(row) ?? []) entries.push([cell - from, value]);
      }
      return entries;
    };

    return {
      ...op,
      range,
      block: {
        ...block,
        rowCount: row_count,
        values: block.values.slice(from, to),
        ...(block.formulas && { formulas: in_rows(this.formulas_by_row) }),
        ...(block.refs && { refs: in_rows(this.refs_by_row) }),
        ...(block.errors && { errors: in_rows(this.errors_by_row) }),
        ...(block.styleIds && { styleIds: block.styleIds.slice(from, to) }),
      },
    };
  }
}

function group_by_row<T>(
  entries: SparseEntries<T> | undefined,
  width: number,
): Map<number, SparseEntries<T>> | undefined {
  if (!entries || entries.length === 0) return undefined;
  const by_row = new Map<number, SparseEntries<T>>();
  for (const entry of entries) {
    const row = Math.floor(entry[0] / width);
    const group = by_row.get(row);
    if (group) group.push(entry);
    else by_row.set(row, [entry]);
  }
  return by_row;
}

/**
 * The undo of the rows that `slices` wrote, cut from `items`, which undo the
 * whole write they came from. Undo then leaves the rows protection kept.
 */
export function sliceInverse(
  items: ReadonlyArray<DocumentOp | HistoryPart>,
  slices: readonly DocumentOp[],
): HistoryAction {
  const spans = slices.flatMap((slice) => ("range" in slice ? [normalizedRange(slice.range)] : []));
  const action: HistoryAction = [];
  const add = (operation: DocumentOp): void => {
    if (!isRowSliceable(operation)) {
      action.push({ kind: "patches", patches: [operation] });
      return;
    }
    const slicer = new RowSlicer(operation);
    for (const span of spans) {
      const first = Math.max(span.start.row, slicer.bounds.start.row);
      const last = Math.min(span.end.row, slicer.bounds.end.row);
      const part = first <= last ? slicer.slice(first, last) : undefined;
      if (part) action.push({ kind: "patches", patches: [part] });
    }
  };

  for (const item of items) {
    if (!("kind" in item)) add(item);
    else if (item.kind === "rangeSnapshot") add(item.toPatch(item.range));
    else for (const operation of item.patches) add(operation);
  }
  return action;
}
