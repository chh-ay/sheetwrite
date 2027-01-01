import type {
  CellHyperlink,
  Column,
  ConditionalFormatRule,
  DataValidationRule,
  MergeRange,
  SheetSnapshot,
  SheetSplit,
  SnapshotCell,
  SpillHolder,
  WorkbookTable,
  WorkbookTableXmlElement,
} from "@sheetwrite/core";

import type { CellRect } from "./cell-reference.js";
import { type OpcRelationship } from "./opc.js";
import type { ParsedAutoFilter, ParsedFilterColumn } from "./reader-autofilter.js";
import type { SheetRoom } from "./sheet-room.js";

/** One `<dataValidation>` range as a rule without its ID and sheet. */
export type ParsedValidation = Omit<DataValidationRule, "id" | "range"> & {
  readonly range: Omit<DataValidationRule["range"], "sheet">;
};

type HyperlinkCells = Omit<CellHyperlink["ranges"][number], "sheet">;

/** One `<hyperlink>`: a link of several ranges has an element for each of them. */
export interface ParsedHyperlink {
  readonly range: HyperlinkCells;
  readonly target:
    | { readonly kind: "external"; readonly url: string }
    | { readonly kind: "internal"; readonly sheetName: string; readonly range: HyperlinkCells }
    | { readonly kind: "broken" };
  readonly display?: string;
}

export interface ParsedSheet {
  readonly name: string;
  readonly state: string | undefined;
  readonly part: string;
  /** The sheet's place in the file. */
  readonly place: number;
  readonly cellCount: number;
  /** The values in an area, row by row. The engine has the cells. */
  readonly valuesIn: (area: CellRect) => SnapshotCell[];
  readonly rowCount: number;
  readonly columnCount: number;
  /** The part of the size that has content: a sheet can't do without it. */
  readonly content: SheetRoom;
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
  /** The spills that held cells which an earlier one, saved as `#SPILL!`, may want too. */
  readonly spillHolders: readonly SpillHolder[];
  readonly hasRowOutlines: boolean;
  readonly hasUnsupportedValidation: boolean;
  readonly hasConditionalFormatting: boolean;
  readonly hasProtection: boolean;
  readonly hasValidationCollection: boolean;
  readonly hasComments: boolean;
  readonly hasHyperlinks: boolean;
  /** The part begins as Sheetwrite's own hidden sheet does. */
  readonly beginsAsMetadata: boolean;
}

export interface WorkbookSheetReference {
  readonly name: string;
  readonly state: string | undefined;
  readonly relationship: OpcRelationship;
}

export interface ReaderResourceUsage {
  merges: number;
}
