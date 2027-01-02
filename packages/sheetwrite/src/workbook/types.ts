// Written by a test of crates/document from its records.

export interface EditOptions {
  readonly onRefusedCell?: OnRefusedCell;
  readonly permissions?: readonly string[];
  readonly ignoreValidation?: boolean;
  readonly expectedVersion?: string;
  readonly completes?: string;
}

export type OnRefusedCell = "rejectBatch" | "skip";

export interface UndoOptions {
  readonly onRefusedCell?: OnRefusedCell;
  readonly permissions?: readonly string[];
  readonly expectedVersion?: string;
}

export interface Style {
  readonly numberFormat?: NumberFormat;
  readonly font?: Font;
  readonly fill?: Fill;
  readonly borders?: Borders;
  readonly alignment?: Alignment;
  readonly protection?: CellProtection;
}

export type NumberFormat = { readonly builtIn: number } | { readonly code: string };

export interface Font {
  readonly name?: string;
  readonly size?: number;
  readonly color?: Color;
  readonly bold?: boolean;
  readonly italic?: boolean;
  readonly underline?: Underline;
  readonly strikethrough?: boolean;
  readonly position?: TextPosition;
  readonly outline?: boolean;
  readonly shadow?: boolean;
  readonly condense?: boolean;
  readonly extend?: boolean;
  readonly themeFont?: ThemeFont;
  readonly family?: FontFamily;
  readonly characterSet?: number;
}

export type Color =
  | `#${string}`
  | { readonly automatic: true }
  | { readonly indexed: number; readonly tint?: number }
  | { readonly rgb: `#${string}`; readonly tint?: number }
  | { readonly theme: ThemeColor; readonly tint?: number };

export type ThemeColor =
  | "background1"
  | "text1"
  | "background2"
  | "text2"
  | "accent1"
  | "accent2"
  | "accent3"
  | "accent4"
  | "accent5"
  | "accent6"
  | "hyperlink"
  | "followedHyperlink";

export type Underline = "none" | "single" | "double" | "singleAccounting" | "doubleAccounting";

export type TextPosition = "baseline" | "superscript" | "subscript";

export type ThemeFont = "none" | "headings" | "body";

export type FontFamily = "notApplicable" | "roman" | "swiss" | "modern" | "script" | "decorative";

export type Fill =
  | { readonly none: true }
  | { readonly solid: Color }
  | { readonly pattern: PatternFill }
  | { readonly gradient: Gradient };

export interface PatternFill {
  readonly style?: Pattern;
  readonly lineColor?: Color;
  readonly backgroundColor?: Color;
}

export type Pattern =
  | "darkGray"
  | "mediumGray"
  | "lightGray"
  | "gray125"
  | "gray0625"
  | "darkHorizontal"
  | "darkVertical"
  | "darkDown"
  | "darkUp"
  | "darkGrid"
  | "darkTrellis"
  | "lightHorizontal"
  | "lightVertical"
  | "lightDown"
  | "lightUp"
  | "lightGrid"
  | "lightTrellis";

export interface Gradient {
  readonly shape: GradientShape;
  readonly stops: readonly GradientStop[];
}

export type GradientShape = { readonly angle: number } | { readonly from: InnerRectangle };

export interface InnerRectangle {
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
}

export interface GradientStop {
  readonly position: number;
  readonly color: Color;
}

export interface Borders {
  readonly left?: Border;
  readonly right?: Border;
  readonly top?: Border;
  readonly bottom?: Border;
  readonly diagonal?: DiagonalBorder;
  readonly innerVertical?: Border;
  readonly innerHorizontal?: Border;
}

export type Border =
  | { readonly style: "none" }
  | { readonly style: LineStyle; readonly color?: Color };

export type LineStyle =
  | "hair"
  | "thin"
  | "medium"
  | "thick"
  | "double"
  | "dotted"
  | "dashed"
  | "dashDot"
  | "dashDotDot"
  | "mediumDashed"
  | "mediumDashDot"
  | "mediumDashDotDot"
  | "slantDashDot";

export interface DiagonalBorder {
  readonly line?: Border;
  readonly up?: boolean;
  readonly down?: boolean;
}

export interface Alignment {
  readonly horizontal?: HorizontalAlignment;
  readonly vertical?: VerticalAlignment;
  readonly rotation?: TextRotation;
  readonly wrapText?: boolean;
  readonly shrinkToFit?: boolean;
  readonly indent?: number;
  readonly relativeIndent?: number;
  readonly justifyLastLine?: boolean;
  readonly readingOrder?: ReadingOrder;
}

export type HorizontalAlignment =
  | "general"
  | "left"
  | "center"
  | "right"
  | "fill"
  | "justify"
  | "centerAcrossSelection"
  | "distributed";

export type VerticalAlignment = "top" | "center" | "bottom" | "justify" | "distributed";

export type TextRotation =
  | { readonly degrees: number }
  | { readonly stacked: true }
  | { readonly byContext: true };

export type ReadingOrder = "byContext" | "leftToRight" | "rightToLeft";

export interface CellProtection {
  readonly locked?: boolean;
  readonly formulaHidden?: boolean;
}

export interface EditResult {
  readonly status: EditStatus;
  readonly version: string;
  readonly writtenCells: readonly string[];
  readonly movedCells: readonly NewPlace[];
  readonly changedSettings: readonly string[];
  readonly problems: readonly Problem[];
}

export type EditStatus = "changed" | "unchanged" | "refused";

export interface NewPlace {
  readonly source: string;
  readonly target: string;
}

export interface Problem {
  readonly code: ProblemCode;
  readonly severity: ProblemSeverity;
  readonly editIndex?: number;
  readonly location?: string;
  readonly count: number;
  readonly places?: readonly string[];
  readonly object?: ProblemObject;
  readonly lossy?: boolean;
  readonly excelDiffers?: boolean;
  readonly message: string;
  readonly hint: string;
}

export type ProblemCode =
  | "file-access"
  | "not-a-workbook"
  | "old-or-locked-workbook"
  | "damaged-file"
  | "invalid-workbook"
  | "invalid-document"
  | "newer-document"
  | "object-left-out"
  | "object-lost-sheet"
  | "pivot-source-gone"
  | "file-too-large"
  | "too-large-to-save"
  | "invalid-address"
  | "sheet-not-found"
  | "too-many-cells"
  | "not-calculated"
  | "formula-syntax"
  | "unknown-name"
  | "cell-error"
  | "circular-reference"
  | "saved-result-differs"
  | "no-saved-result"
  | "unknown-edit"
  | "edit-not-supported"
  | "invalid-edit"
  | "unknown-field"
  | "outside-sheet"
  | "protected"
  | "locked"
  | "protected-sheet"
  | "protected-workbook"
  | "pivot-output"
  | "splits-spill"
  | "changed-by-other"
  | "splits-merge"
  | "splits-table"
  | "not-loaded"
  | "code-not-loaded"
  | "no-room"
  | "internal-fault"
  | "no-change"
  | "not-checked"
  | "file-exists"
  | "file-changed"
  | "workbook-changed"
  | "validation"
  | "validation-alert"
  | "repaired"
  | "not-found"
  | "cell-has-note"
  | "cell-has-sparkline"
  | "overlaps-merge"
  | "under-merge"
  | "overlaps-table"
  | "removes-table-header"
  | "removes-table-rows"
  | "table-doesnt-fit-its-area"
  | "formula-too-long"
  | "parts-cells-from-lock"
  | "too-many-areas"
  | "too-many-objects"
  | "too-many-entries"
  | "name-taken"
  | "relates-table-to-itself"
  | "columns-already-related"
  | "tables-already-related"
  | "closes-relationship-cycle"
  | "output-table-taken"
  | "joins-missing-query"
  | "joins-itself"
  | "pivot-has-problem"
  | "pivots-read-different-sources"
  | "overlaps-dashboard-item"
  | "wrong-kind-of-sheet"
  | "sheet-without-cells"
  | "image-not-found"
  | "last-visible-sheet"
  | "too-many-sheets"
  | "lost-digits"
  | "calculated-like-a-sum"
  | "rich-text"
  | "phonetic-text"
  | "date-text"
  | "unknown-error-value"
  | "data-table"
  | "unknown-format"
  | "simplified-format"
  | "named-style"
  | "apostrophe"
  | "macro-name"
  | "program-link"
  | "overlapping-array"
  | "unknown-total"
  | "name-not-loaded"
  | "table-not-loaded"
  | "model-object-not-loaded"
  | "model-not-written"
  | "model-part-lost"
  | "linked-workbook-not-loaded"
  | "linked-values-not-loaded"
  | "spill-needs-room"
  | "formula-not-loaded"
  | "outside-formula-not-loaded"
  | "refused-formula"
  | "live-data-formula"
  | "getting-data"
  | "content-not-read"
  | "calculation-content-not-read"
  | "hidden-rows-not-read"
  | "pivot-table-not-read"
  | "excel-name-not-read"
  | "damaged-password"
  | "password-needed"
  | "wrong-password"
  | "unsupported-password"
  | "edit-rules-not-read";

export type ProblemSeverity = "error" | "warning" | "info";

export interface ProblemObject {
  readonly type: ObjectType;
  readonly id: string;
  readonly name?: string;
}

export type ObjectType =
  | "note"
  | "link"
  | "merge"
  | "protectedRange"
  | "spillHolder"
  | "table"
  | "name"
  | "validationRule"
  | "conditionalFormat"
  | "namedView"
  | "picture"
  | "sparklineGroup"
  | "chart"
  | "slicer"
  | "timeline"
  | "dashboardItem"
  | "relationship"
  | "measure"
  | "calculatedColumn"
  | "dateTable"
  | "hierarchy"
  | "storedTable"
  | "savedQuery"
  | "pivot";

export interface OpenResult {
  readonly status: OpenStatus;
  readonly version?: string;
  readonly savedResultsHold: boolean;
  readonly sheets: readonly OpenedSheet[];
  readonly problems: readonly Problem[];
}

export type OpenStatus = "unfinished" | "opened" | "refused";

export interface OpenedSheet {
  readonly sheetId: string;
  readonly name: string;
  readonly sheet: number;
  readonly usedRows: number;
  readonly usedColumns: number;
}
