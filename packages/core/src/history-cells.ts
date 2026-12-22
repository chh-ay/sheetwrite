// What history reads of cells before an edit changes them. A cell that no page
// has brought has no contents to put back, so an inverse over one is
// `incomplete`: undo history never takes it, and a rollback puts back the cells
// it could read and makes the others unread again.

import type { HistoryPart } from "./history.js";
import { packedCellValue, packedSources } from "./packed-cell.js";
import type { CapturedCell, StoreDataEngine } from "./store/data-engine.js";
import { storeEngine } from "./store/engine-registry.js";
import { normalizedRange } from "./store/ranges.js";
import { UnloadedCells } from "./store/unloaded-cells.js";
import type { CellValue } from "./types/cell.js";
import type { CellAddress, Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet, SnapshotCell } from "./types/document.js";
import type { Store } from "./types/store.js";

/** What puts one operation back, or a step of it. */
export type InversePart = DocumentOp | HistoryPart;

/** The inverse of one operation, with whether every cell it puts back was read. */
export type CapturedInverse =
  | { readonly kind: "complete"; readonly parts: readonly InversePart[] }
  | {
      readonly kind: "incomplete";
      /** Puts back the cells that were read, and leaves the others blank. Empty in a capture for undo. */
      readonly parts: readonly InversePart[];
      /** The cells no page had brought, at their address before the operation. */
      readonly unread: readonly Range[];
    };

type SetOperation = Extract<DocumentOp, { op: "set" }>;
type SetRangeOperation = Extract<DocumentOp, { op: "setRange" }>;

/**
 * Reads the cells of one operation's inverse and keeps which were never
 * loaded. For `"undo"` one such cell leaves the inverse empty, because the
 * edit is refused; for `"rollback"` the loaded cells around it are still read.
 */
export class HistoryCells {
  private readonly engine: StoreDataEngine | null;
  private readonly unread: Range[] = [];

  constructor(
    private readonly store: Store,
    private readonly purpose: "undo" | "rollback",
  ) {
    this.engine = storeEngine(store);
  }

  /** The inverse made of `parts`, once every cell it needs was read here. */
  inverse(parts: readonly InversePart[]): CapturedInverse {
    return this.unread.length === 0
      ? { kind: "complete", parts }
      : { kind: "incomplete", parts, unread: this.unread };
  }

  /** The writes that put back the cells at `addresses`, all on one sheet. */
  cells(sheet: SheetId, addresses: readonly { row: number; col: number }[]): SetOperation[] {
    // Custom stores without an engine retain their scalar snapshot contract.
    if (!this.engine) return addresses.map(({ row, col }) => this.scalar({ sheet, row, col }));

    const captured = this.read(this.engine.captureCells(sheet, addresses, this.partial));
    return (captured ?? []).map((cell, index) => {
      const { row, col } = addresses[index]!;
      return set_operation({ sheet, row, col }, cell);
    });
  }

  /**
   * The writes that put back what `sets` write on one sheet, in their order,
   * read in one batch; `null` when one of the cells was never loaded.
   */
  sets(sheet: SheetId, sets: readonly SetOperation[]): SetOperation[] | null {
    const { engine } = this;
    if (!engine) return sets.map(({ addr }) => this.scalar(addr));
    const first = sets[0];
    if (!first) return [];

    let row_start = first.addr.row;
    let row_end = row_start;
    let col_start = first.addr.col;
    let col_end = col_start;
    for (const { addr } of sets) {
      row_start = Math.min(row_start, addr.row);
      row_end = Math.max(row_end, addr.row);
      col_start = Math.min(col_start, addr.col);
      col_end = Math.max(col_end, addr.col);
    }

    const width = col_end - col_start + 1;
    const dense =
      sets.length === (row_end - row_start + 1) * width &&
      sets.every(
        ({ addr }, index) =>
          addr.row === row_start + Math.floor(index / width) &&
          addr.col === col_start + (index % width),
      );
    // Per-operation inverses retain only applied cells when a batch partially
    // succeeds; the range resource itself cannot represent that subset.
    const block = dense
      ? read_block(engine, {
          sheet,
          start: { row: row_start, col: col_start },
          end: { row: row_end, col: col_end },
        })
      : null;
    const cells =
      block ??
      engine.captureCells(
        sheet,
        sets.map(({ addr }) => addr),
      );
    if (cells instanceof UnloadedCells) {
      this.unread.push(...cells.ranges);
      return null;
    }
    return sets.map(({ addr }, index) => {
      const cell = cells[index];
      if (!cell) throw new Error("Missing captured inverse cell");
      return set_operation(addr, cell);
    });
  }

  /** The part that puts a whole range back, held in the engine when it can be. */
  range(range: Range): InversePart[] {
    const snapshot = this.engine?.captureRangeHistory(range, this.partial);
    if (!snapshot) return [range_part(range, this.cells(range.sheet, addresses_of(range)))];
    if (snapshot instanceof UnloadedCells) {
      this.unread.push(...snapshot.ranges);
      return [];
    }
    return [
      {
        kind: "rangeSnapshot",
        range: snapshot.range,
        byteLength: snapshot.byteLength,
        toPatch: (target, preparation) => snapshot.toDocumentOp(target, preparation),
        dispose: () => snapshot.dispose(),
      },
    ];
  }

  /** The part that puts back the cells a `setRange` lists. */
  listed({ range, cells }: SetRangeOperation): InversePart[] {
    const { sheet, start, end } = normalizedRange(range);
    const width = end.col - start.col + 1;
    const height = end.row - start.row + 1;
    const is_full =
      cells.length === width * height &&
      cells.every((cell) => cell.rowOffset < height && cell.colOffset < width);
    if (is_full && this.engine) {
      const block = read_block(this.engine, range, this.partial);
      if (block instanceof UnloadedCells) {
        this.unread.push(...block.ranges);
        return [];
      }
      if (block) {
        const previous = cells.map((cell) => {
          const before = block[cell.rowOffset * width + cell.colOffset];
          if (!before) throw new Error("Missing captured dense inverse cell");
          return { ...cell, value: before.value, style: before.style };
        });
        return [{ op: "setRange", range, cells: previous }];
      }
    }
    const previous = this.cells(
      sheet,
      cells.map((cell) => ({ row: start.row + cell.rowOffset, col: start.col + cell.colOffset })),
    );
    return previous.length === 0 ? [] : [range_part(range, previous)];
  }

  /** Every persisted cell of a sheet, for putting a removed sheet back. */
  sheet({ id, rowCount: row_count, columns }: Sheet): SnapshotCell[] {
    if (this.engine) return this.read(this.engine.captureSheetCells(id, this.partial)) ?? [];
    if (row_count === 0 || columns.length === 0) return [];
    // Custom stores without an engine retain their scalar snapshot contract.
    const range = {
      sheet: id,
      start: { row: 0, col: 0 },
      end: { row: row_count - 1, col: columns.length - 1 },
    };
    return range_part(range, this.cells(id, addresses_of(range))).cells.filter(
      ({ value, style }) =>
        value.kind !== "literal" || value.value !== null || Object.keys(style ?? {}).length > 0,
    );
  }

  /** Where a rollback's reads put the cells they could not read; undo's reads refuse instead. */
  private get partial(): Range[] | undefined {
    return this.purpose === "rollback" ? this.unread : undefined;
  }

  private read<T>(captured: T | UnloadedCells): T | null {
    if (!(captured instanceof UnloadedCells)) return captured;
    this.unread.push(...captured.ranges);
    return null;
  }

  /** The write that puts back one cell of a store without an engine. */
  private scalar(addr: CellAddress): SetOperation {
    const cell = this.store.getCell(addr);
    const formula = this.store.getFormula(addr);
    const ref_target = this.store.getRefTarget(addr);
    const owner = this.store.getSpillAnchor(addr);
    const is_spill_child = owner !== null && (owner.row !== addr.row || owner.col !== addr.col);
    const value: CellValue = formula
      ? { kind: "formula", src: formula }
      : ref_target
        ? { kind: "ref", target: ref_target }
        : cell.error !== undefined && !is_spill_child
          ? { kind: "error", error: cell.error }
          : { kind: "literal", value: is_spill_child ? null : cell.resolved };
    return { op: "set", addr, value, style: cell.style };
  }
}

/** `{}` clears a style the write adds; an omitted style would keep it. */
function set_operation(
  addr: CellAddress,
  cell: Pick<SnapshotCell, "value" | "style"> | CapturedCell,
): SetOperation {
  return { op: "set", addr, value: cell.value, style: cell.style ?? {} };
}

function range_part(input: Range, sets: readonly SetOperation[]): SetRangeOperation {
  const range = normalizedRange(input);
  return {
    op: "setRange",
    range,
    cells: sets.map(({ addr, value, style }) => ({
      rowOffset: addr.row - range.start.row,
      colOffset: addr.col - range.start.col,
      value,
      style,
    })),
  };
}

function addresses_of(input: Range): { row: number; col: number }[] {
  const { start, end } = normalizedRange(input);
  const addresses: { row: number; col: number }[] = [];
  for (let row = start.row; row <= end.row; row++) {
    for (let col = start.col; col <= end.col; col++) addresses.push({ row, col });
  }
  return addresses;
}

/** Every cell of a range, row by row, or `null` when it is outside its sheet. */
function read_block(
  engine: StoreDataEngine,
  range: Range,
  unread?: Range[],
): SnapshotCell[] | UnloadedCells | null {
  const snapshot = engine.captureRangeHistory(range, unread);
  if (!snapshot || snapshot instanceof UnloadedCells) return snapshot;

  let block: Extract<DocumentOp, { op: "setBlock" }>["block"];
  try {
    block = snapshot.toDocumentOp(range).block;
  } finally {
    snapshot.dispose();
  }

  const sources = packedSources(block);
  return block.values.map((_, offset) => {
    const style_id = block.styleIds?.[offset];
    return {
      rowOffset: Math.floor(offset / block.colCount),
      colOffset: offset % block.colCount,
      value: packedCellValue(block, sources, offset),
      style: style_id === undefined ? undefined : block.styleTable?.[style_id],
    };
  });
}
