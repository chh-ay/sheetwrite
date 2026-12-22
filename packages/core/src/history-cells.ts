// An undo that wrote a cell no page had brought would send a blank to the server,
// so an inverse over one is `incomplete` and undo history never takes it.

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

export type InversePart = DocumentOp | HistoryPart;

export type CapturedInverse =
  | { readonly kind: "complete"; readonly parts: readonly InversePart[] }
  | {
      readonly kind: "incomplete";
      readonly parts: readonly InversePart[];
      readonly unread: readonly Range[];
    };

type SetOperation = Extract<DocumentOp, { op: "set" }>;
type SetRangeOperation = Extract<DocumentOp, { op: "setRange" }>;

/** A read for `"undo"` stops at the first unread cell; one for `"rollback"` keeps the loaded cells around it. */
export class HistoryCells {
  private readonly engine: StoreDataEngine | null;
  private readonly unread: Range[] = [];

  constructor(
    private readonly store: Store,
    private readonly purpose: "undo" | "rollback",
  ) {
    this.engine = storeEngine(store);
  }

  inverse(parts: readonly InversePart[]): CapturedInverse {
    return this.unread.length === 0
      ? { kind: "complete", parts }
      : { kind: "incomplete", parts, unread: this.unread };
  }

  cells(sheet: SheetId, addresses: readonly { row: number; col: number }[]): SetOperation[] {
    if (!this.engine) return addresses.map(({ row, col }) => this.scalar({ sheet, row, col }));

    const captured = this.read(this.engine.captureCells(sheet, addresses, this.partial));
    return (captured ?? []).map((cell, index) => {
      const { row, col } = addresses[index]!;
      return set_operation({ sheet, row, col }, cell);
    });
  }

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

  sheet({ id, rowCount: row_count, columns }: Sheet): SnapshotCell[] {
    if (this.engine) return this.read(this.engine.captureSheetCells(id, this.partial)) ?? [];
    if (row_count === 0 || columns.length === 0) return [];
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

  private get partial(): Range[] | undefined {
    return this.purpose === "rollback" ? this.unread : undefined;
  }

  private read<T>(captured: T | UnloadedCells): T | null {
    if (!(captured instanceof UnloadedCells)) return captured;
    this.unread.push(...captured.ranges);
    return null;
  }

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
