import type { CellStore } from "@sheetwrite/wasm";

/**
 * The engine store that core drives. The generated `@sheetwrite/wasm`
 * declarations are the contract, so a removed or changed export fails the
 * typecheck here instead of at runtime. Members that only one engine
 * exports are optional, so both engine packages satisfy this contract.
 */
export type RecomputingCellStore = Omit<CellStore, "setSavedPivots" | "setHostFunction"> &
  Partial<Pick<CellStore, "setSavedPivots">> & {
    /**
     * Full engine only: add, replace or remove (`callback` absent) a host
     * function; `recalculate` is `false` for a memory-release replacement.
     */
    setHostFunction?(
      name: string,
      callback: ((...values: never[]) => unknown) | undefined,
      volatile: boolean,
      recalculate: boolean,
    ): boolean;

    /** Full engine only: replace every pivot anchored on `sheet`, encoded by `encodePivotPayload`. */
    setPivots?(sheet: number, numbers: Float64Array, strings: string[]): boolean;

    /** Full engine only: one `pivotStatusAt` record per pivot, in the order sent to `setPivots`. */
    pivotStatus?(sheet: number): Uint32Array;

    /** Full engine only: per pivot, the exclusive `[rowEnd, colEnd]` of the output last attempted, or `[0, 0]`. */
    pivotExtents?(sheet: number): Uint32Array;

    /** Full engine only: source fields of the pivot at `index` in the sheet's payload. */
    pivotFields?(sheet: number, index: number): PivotFieldList;

    /** Full engine only: the output cells of a pivot that places none in cells, such as a dashboard pivot. */
    pivotOutput?(sheet: number, index: number): PivotOutputCells;

    /**
     * Full engine only: the axis depth of each data row `start..end` of a
     * pivot (0 the grand total, `n` the `n`th row field), counted below its
     * header rows; it names the field of each compact label.
     */
    pivotRowDepths?(sheet: number, index: number, start: number, end: number): Uint32Array;

    /**
     * Full engine only: what output cell (`row`, `col`) of a pivot, counted
     * from its anchor, is: its part of the report, value field, item paths
     * and named field (`PivotCellPath` in store/pivots.rs).
     */
    pivotCellPath?(sheet: number, index: number, row: number, col: number): PivotCellPathBuffers;

    /**
     * Full engine only: the source rows, from the first data row, behind value
     * cell (`row`, `col`) of a pivot, ascending; empty for any other cell.
     */
    pivotDetailRows?(sheet: number, index: number, row: number, col: number): Uint32Array;

    /**
     * Full engine only: a pivot's +/- buttons in its output rows `start..end`,
     * `[row, col, collapsed, depth]` each, counted from its anchor, `depth`
     * that of the item's field (from 1).
     */
    pivotExpandButtons?(sheet: number, index: number, start: number, end: number): Uint32Array;

    /**
     * Full engine only: replace every relationship and measure; five strings
     * each (`setRelationships`).
     */
    setRelationships?(strings: string[]): boolean;

    /** Full engine only: `[code, firstRow, secondRow, unmatched]`, empty for an unknown ID. */
    relationshipStatus?(id: string): Uint32Array;

    /** Full engine only: the `relationshipStatus` record of a relationship that is not saved. */
    relationshipKeyStatus?(
      from_table: string,
      from_column: string,
      to_table: string,
      to_column: string,
    ): Uint32Array;
  };

/** Dashboard pivot output in row-major order; take each buffer once, then free it. */
export interface PivotOutputCells {
  /** 0 blank, 1 number, 2 text, 3 boolean, 4 error. */
  takeKinds(): Uint8Array;
  /** `[rows, cols, headerRows, labelCols, pageRows]` of the output. */
  layout(): Uint32Array;
  /** Per cell: the number, the boolean as 0 or 1, or the error slot. */
  takeNumbers(): Float64Array;
  /** The text cells, in order. */
  takeTexts(): string[];
  free(): void;
}

/**
 * One pivot output cell's path; take each buffer once, then free it. The
 * item keys are encoded as `PivotOutputCells` encodes cells.
 */
interface PivotCellPathBuffers {
  /**
   * `[area, slot + 1, field axis, field depth, page field + 1, row items,
   * column items]`, then each item's field, row items first.
   */
  takeInfo(): Uint32Array;
  takeKinds(): Uint8Array;
  takeNumbers(): Float64Array;
  takeTexts(): string[];
  free(): void;
}

/** Source fields reported by the full engine; take each buffer once, then free it. */
interface PivotFieldList {
  takeNames(): string[];
  /** 0 blank, 1 number, 2 text, 3 boolean, 4 mixed. */
  takeTypes(): Uint8Array;
  /** Automatic date group bits per field: 4 months, 5 quarters, 6 years. */
  takeDateGroups(): Uint8Array;
  free(): void;
}
