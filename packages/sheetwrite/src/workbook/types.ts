// Written by a test of crates/document from its records.

export interface EditOptions {
  readonly onRefusedCell?: OnRefusedCell;
  readonly permissions?: readonly string[];
  readonly ignoreValidation?: boolean;
  readonly expectedLocalRevision?: number;
  readonly completes?: number;
}

export type OnRefusedCell = "rejectBatch" | "skip";

export interface UndoOptions {
  readonly onRefusedCell?: OnRefusedCell;
  readonly permissions?: readonly string[];
  readonly expectedLocalRevision?: number;
}

export interface EditResult {
  readonly status: EditStatus;
  readonly localRevision: number;
  readonly writtenCells: readonly string[];
  readonly movedCells: readonly NewPlace[];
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
  | "pivot-output"
  | "splits-spill"
  | "changed-by-other"
  | "splits-merge"
  | "splits-table"
  | "not-loaded"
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
  | "image-not-found"
  | "lost-digits"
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
