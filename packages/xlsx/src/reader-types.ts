import type {
  CellHyperlink,
  Column,
  ConditionalFormatRule,
  DataValidationRule,
  MergeRange,
  SheetSnapshot,
  SheetSplit,
  SnapshotCell,
  WorkbookTable,
  WorkbookTableXmlElement,
} from "@sheetwrite/core";

import { type OpcRelationship } from "./opc.js";
import type { ParsedAutoFilter, ParsedFilterColumn } from "./reader-autofilter.js";
import { type SharedFormulaGroup } from "./shared-formula.js";
import type { SheetCell } from "./sheet-rows.js";
import type { ParsedCellStyle } from "./styles.js";

/**
 * A cell's saved value as the module reader gives it: the value's kind, its
 * number or shared string index, its text and its value metadata record.
 */
export class ModuleCellValue {
  constructor(
    readonly kind: number,
    readonly number: number,
    readonly text: string,
    readonly valueMetadata: number,
  ) {}
}

/** A cell's saved value as the reader that read it can read it again. */
export type SavedCellValue = SheetCell | ModuleCellValue;

/**
 * A formula cell as the file holds it, kept so the cell can keep its saved
 * value when the engine refuses its formula, as Excel does.
 */
export interface SavedFormulaValue {
  readonly cell: SavedCellValue;
  readonly style: ParsedCellStyle;
  /** The cell's A1 reference as the file wrote it, for warnings; the cell's place without one. */
  readonly address: string | undefined;
  /**
   * Whether Excel calculates the formula always (`ca="1"`), as it marks a
   * circular reference and the formulas that read one.
   */
  readonly always: boolean;
}

/** Columns' style records, gathered as rows stream past. */
export interface ColumnCells {
  readonly styleIndices: Set<number>;
}

const INITIAL_STYLE_INDEX_CAPACITY = 1_024;
const STYLE_INDEX_GROWTH_FACTOR = 2;

/**
 * Style record index of each parsed cell, in cell order. The cell's own style
 * copy waits for its column's default format, which needs every row; four
 * bytes per cell keep that wait far below a second record per cell.
 */
export class CellStyleIndices {
  #indices = new Uint32Array(INITIAL_STYLE_INDEX_CAPACITY);
  #length = 0;

  clear(): void {
    this.#indices = new Uint32Array(INITIAL_STYLE_INDEX_CAPACITY);
    this.#length = 0;
  }

  push(styleIndex: number): void {
    if (this.#length === this.#indices.length) {
      const grown = new Uint32Array(this.#indices.length * STYLE_INDEX_GROWTH_FACTOR);
      grown.set(this.#indices);
      this.#indices = grown;
    }
    this.#indices[this.#length] = styleIndex;
    this.#length += 1;
  }

  get length(): number {
    return this.#length;
  }

  /** A recorded style index; never substitute a different style for a missing record. */
  at(cellIndex: number): number {
    const style_index = this.#indices[cellIndex];
    if (style_index === undefined || cellIndex >= this.#length) {
      throw new RangeError(`Sheetwrite: XLSX cell style record ${cellIndex} is out of range`);
    }
    return style_index;
  }
}

/** One `<dataValidation>` range as a rule without its ID and sheet. */
export type ParsedValidation = Omit<DataValidationRule, "id" | "range"> & {
  readonly range: Omit<DataValidationRule["range"], "sheet">;
};

export interface ParsedHyperlink {
  readonly range: Omit<CellHyperlink["range"], "sheet">;
  readonly target:
    | { readonly kind: "external"; readonly url: string }
    | {
        readonly kind: "internal";
        readonly sheetName: string;
        readonly range: Omit<CellHyperlink["range"], "sheet">;
      };
  readonly display?: string;
}

export interface ParsedSheet {
  readonly name: string;
  readonly state: string | undefined;
  readonly part: string;
  /**
   * Output cells, built while rows stream so no second per-cell record is
   * resident; offsets are sheet coordinates and styles are attached later.
   */
  readonly cells: SnapshotCell[];
  readonly cellStyles: CellStyleIndices;
  readonly columnCells: ReadonlyMap<number, ColumnCells>;
  /** Shared formulas, expanded by the engine once every sheet is read. */
  readonly sharedFormulas: readonly SharedFormulaGroup[];
  /**
   * The cells whose formulas the file marks as dynamic arrays. Every other
   * formula is a legacy one, which Excel reads with implicit intersection.
   */
  readonly dynamicArrays: readonly SnapshotCell[];
  /** Each formula cell's saved value, read only if the engine refuses its formula. */
  readonly savedValues: ReadonlyMap<SnapshotCell, SavedFormulaValue>;
  readonly rowCount: number;
  readonly columnCount: number;
  readonly conditionalFormats: ConditionalFormatRule[];
  /** The worksheet `sortState`, kept unapplied for export. */
  readonly sortState?: WorkbookTableXmlElement;
  /** The worksheet `autoFilter`, its value lists still in display text. */
  readonly autoFilter?: ParsedAutoFilter;
  readonly columns: Map<number, Partial<Column>>;
  readonly rowMeta: NonNullable<SheetSnapshot["rowMeta"]>;
  readonly merges: MergeRange[];
  readonly frozenRows?: number;
  readonly frozenCols?: number;
  /** The active cell of the sheet view's active pane (`<selection activeCell>`). */
  readonly activeCell?: { row: number; col: number };
  /** The sheet view's zoom, when it is not 100 %. */
  readonly zoom?: number;
  readonly rightToLeft?: boolean;
  readonly split?: SheetSplit;
  /** The sheet's tab color as `#RRGGBB`. */
  readonly tabColor?: string;
  readonly rowGroups: NonNullable<SheetSnapshot["rowGroups"]>;
  readonly validations: ParsedValidation[];
  /** `visible`: the note is saved as shown (`<x:Visible/>` in its VML shape). */
  readonly notes: { row: number; col: number; text: string; visible: boolean }[];
  readonly hyperlinks: ParsedHyperlink[];
  readonly tables: (Omit<WorkbookTable, "range"> & {
    readonly range: Omit<WorkbookTable["range"], "sheet">;
    /** The table AutoFilter's filters Sheetwrite applies, value lists still in display text. */
    readonly filterColumns: readonly ParsedFilterColumn[];
  })[];
  readonly hasRowOutlines: boolean;
  readonly hasUnsupportedValidation: boolean;
  readonly hasConditionalFormatting: boolean;
  readonly hasProtection: boolean;
  readonly hasValidationCollection: boolean;
  readonly hasComments: boolean;
  readonly hasHyperlinks: boolean;
}

export interface WorkbookSheetReference {
  readonly name: string;
  readonly state: string | undefined;
  readonly relationship: OpcRelationship;
}

export interface ReaderResourceUsage {
  cells: number;
  merges: number;
}
