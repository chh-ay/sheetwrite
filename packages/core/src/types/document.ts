// Workbook, view, validation, protection, snapshot, and operation contracts.
// No runtime values live here.

import type {
  CellErrorCode,
  CellHyperlink,
  CellScalar,
  CellValue,
  Column,
  ColumnFilter,
  ConditionalFormatRule,
} from "./cell.js";
import type { ChartDefinition } from "./chart.js";
import type { CellAddress, MergeRange, Range, SheetId } from "./coordinates.js";
import type { Dashboard, DashboardItem, SheetKind } from "./dashboard.js";
import type {
  CalculatedColumn,
  ModelHierarchy,
  DataModel,
  Measure,
  TableColumnRef,
  TableRelationship,
} from "./data-model.js";
import type { ExternalLink } from "./external-link.js";
import type { SheetPicture, WorkbookMedia } from "./picture.js";
import type { PivotDefinition } from "./pivot.js";
import type { SavedQuery } from "./query.js";
import type { SheetSlicer } from "./slicer.js";
import type { Style } from "./style.js";
import type { WorkbookTable, WorkbookTablePatch, WorkbookTableXmlElement } from "./table.js";

/** Stable reason codes returned by worksheet-name validation. */
export type SheetNameIssueCode =
  | "blank"
  | "too-long"
  | "forbidden-character"
  | "edge-apostrophe"
  | "reserved"
  | "duplicate";

/** The name in its standard form, or why it is not valid. */
export type SheetNameValidationResult =
  | {
      readonly ok: true;
      readonly name: string;
      readonly key: string;
    }
  | {
      readonly ok: false;
      readonly code: SheetNameIssueCode;
      readonly name: string;
      readonly key: string;
    };

/** Native worksheet visibility preserved across workbook snapshots and tab rendering. */
export type SheetVisibility = "visible" | "hidden" | "veryHidden";

/**
 * Excel's Split of a sheet's window into panes, as Excel saves it: where each
 * split bar sits, and the first cell the pane right of and below them shows.
 */
export interface SheetSplit {
  /**
   * Position of the vertical split bar (Excel's `xSplit`), in CSS pixels from
   * the window's left edge, the row headers included, as Excel measures it;
   * 0 for none.
   */
  x: number;
  /**
   * Position of the horizontal split bar (Excel's `ySplit`), in CSS pixels
   * from the window's top edge, the column headers included; 0 for none.
   */
  y: number;
  /** The first row and column of the pane right of and below the split bars. */
  topLeftCell?: { row: number; col: number };
}

/** Workbook sheet schema used when creating a live grid. */
export interface Sheet {
  /** Stable identifier, unique within the workbook and used by every cell address. */
  id: SheetId;
  /** User-facing sheet name shown in tabs and workbook exports. */
  name: string;
  /** A dashboard holds items and no cells; absent means a worksheet. */
  kind?: SheetKind;
  /** Items of a dashboard sheet; only on `kind: "dashboard"`. */
  dashboard?: Dashboard;
  /** Hidden worksheets remain addressable but are omitted from the tab strip. */
  visibility?: SheetVisibility;
  /**
   * The tab's color, as `#RRGGBB` (Excel's Tab Color); absent shows the
   * default tab.
   */
  tabColor?: string;
  /** The columns from left to right; the first one is `col` 0. */
  columns: Column[];
  /** How many rows the sheet has, also when a datasource loads them later. */
  rowCount: number;
  /** Sparse per-row height overrides; default comes from the theme. */
  rowHeights?: Map<number, number>;
  /** Persisted hidden data rows; runtime form is sparse and non-JSON. */
  hiddenRows?: Set<number>;
  /** Persisted collapsible row groups. */
  rowGroups?: RowGroup[];
  /** Conditional styles folded into the bulk render-window style dictionary. */
  conditionalFormats?: ConditionalFormatRule[];
  /** Stable, serializable range hyperlinks; external URLs pass the shared safety policy. */
  hyperlinks?: CellHyperlink[];
  /** Serializable data-entry rules evaluated at the local mutation barrier. */
  validationRules?: DataValidationRule[];
  /** The sheet's locked ranges. They hold in the browser only; your server must check edits itself. */
  protectedRanges?: ProtectedRange[];
  /** See {@link SheetSnapshot.spillHolders}. */
  spillHolders?: SpillHolder[];
  /** Simple cell notes. Discussion threads live outside the document model. */
  notes?: CellNote[];
  /** Persisted sort keys for the sheet's view. */
  sortKeys?: SortKey[];
  /**
   * The worksheet `sortState` of an imported XLSX file. Excel writes it after
   * a sort whose cells it already moved, so Sheetwrite keeps it for export and
   * does not apply it. Export writes it while its references lie inside the
   * sheet; a view sort (`sortKeys`) replaces it.
   */
  sortState?: WorkbookTableXmlElement;
  /** Persisted column filters as JSON-safe index/value tuples. */
  filters?: Array<[col: number, filter: ColumnFilter]>;
  /**
   * Excel's AutoFilter: the range whose header row shows filter buttons. With
   * it, `filters` hide only the range's rows below its header.
   */
  autoFilter?: AutoFilter;
  /** Persisted merged-cell regions; covered cells render/export from the anchor. */
  merges?: MergeRange[];
  /** Leading view rows pinned above the scrolling body (0/undefined = none). */
  frozenRows?: number;
  /** Leading columns pinned left of the scrolling body (0/undefined = none). */
  frozenCols?: number;
  /**
   * The cell that was active when the workbook was saved (Excel's
   * `<selection activeCell>`), as a sheet row and column. The grid opens the
   * sheet on it; without it, on the top-left cell. It is view state: moving
   * the selection never changes it through an operation, and a grid writes
   * its own active cell only when it saves (`exportSnapshot`, XLSX export).
   */
  activeCell?: { row: number; col: number };
  /**
   * Excel's Zoom for the sheet, from 0.1 (10 %) to 4 (400 %); absent is 1.
   * It is view state, saved with the sheet as `activeCell` is.
   */
  zoom?: number;
  /**
   * Excel's Sheet Right-to-Left: column A sits at the right edge and the
   * columns run leftward. It is view state, saved with the sheet.
   */
  rightToLeft?: boolean;
  /**
   * Excel's Split: the window divided into panes that scroll on their own.
   * Frozen panes take its place when the sheet has both. It is view state,
   * saved with the sheet.
   */
  split?: SheetSplit;
  /** Native workbook tables anchored to this stable worksheet identity. */
  tables?: WorkbookTable[];
  /** Charts anchored to this sheet; series sources use stable sheet IDs. */
  charts?: ChartDefinition[];

  /** Pivot tables anchored on this sheet; IDs are unique in the workbook. */
  pivots?: PivotDefinition[];
  /** Slicers and timelines anchored on this sheet; IDs are unique in the workbook. */
  slicers?: SheetSlicer[];
  /** Pictures on this sheet, in drawing order: a later one draws over an earlier one. */
  pictures?: SheetPicture[];
}

/** One key of a multi-column sort, applied in array order (first = primary). */
export interface SortKey {
  /** Zero-based index of the column to sort by. */
  col: number;
  /** `true` sorts smallest first (A to Z for text); `false` the reverse. */
  ascending: boolean;
  /**
   * Sort by this list's order, as Excel's Sort dialog does with Order ›
   * Custom List…. Text equal to an entry, ignoring case, sorts in the
   * list's order before every other value, which then sorts as usual;
   * `ascending: false` reverses both, so the entries come last, in reverse.
   * Blank cells stay last either way.
   */
  customList?: readonly string[];
}

/** Excel's AutoFilter on a sheet: filter buttons on the first row of `range`. */
export interface AutoFilter {
  /**
   * The filtered range, on the sheet that holds it. Its first row is the
   * header: it shows the buttons and is never filtered.
   */
  range: Range;
  /**
   * The `sortState` inside the `autoFilter` of an imported XLSX file, where
   * Excel keeps a sort made with the filter's buttons. Like `Sheet.sortState`,
   * it is kept for export and not applied.
   */
  sortState?: WorkbookTableXmlElement;
}

/** A collapsible row group, as Excel's Data › Group makes (data-row range, end-inclusive). */
export interface RowGroup {
  /** Zero-based first row of the group. */
  start: number;
  /** Zero-based last row of the group, included. */
  end: number;
  /** `true` hides the group's rows behind its collapse control. */
  collapsed: boolean;
}

/**
 * Workbook calculation options, mirroring Excel's "Enable iterative calculation".
 * A workbook without this record uses the defaults.
 */
export interface CalculationSettings {
  /** Recalculate circular references iteratively instead of showing 0; Excel default `false`. */
  iterate: boolean;
  /** Most passes over each circular reference; an integer from 1 to 32,767, Excel default 100. */
  maxIterations: number;
  /** Iteration stops once no value changes by more than this; finite and >= 0, Excel default 0.001. */
  maxChange: number;
}

/**
 * The workbook's default font: the font of Excel's Normal cell style. Cells
 * without their own font family or size use it, on screen and in XLSX files.
 * A workbook without one paints those cells in `Theme.font` and saves them
 * as Calibri 11.
 */
export interface WorkbookFont {
  /** Family name, such as `"Aptos Narrow"`; at most 128 letters, digits, spaces, `.`, `_` or `-`. */
  fontFamily: string;
  /** Size in CSS pixels: 11pt is `11 * 96 / 72`. */
  fontSize: number;
}

/**
 * The workbook theme's colors (Page Layout › Colors in Excel), each
 * `#rrggbb`. Charts draw their automatic series colors from the accents,
 * as Excel does. A workbook without them uses Excel's default Office theme.
 */
export interface WorkbookThemeColors {
  /** Text/Background - Dark 1. */
  dark1: string;
  /** Text/Background - Light 1. */
  light1: string;
  /** Text/Background - Dark 2. */
  dark2: string;
  /** Text/Background - Light 2. */
  light2: string;
  accent1: string;
  accent2: string;
  accent3: string;
  accent4: string;
  accent5: string;
  accent6: string;
  hyperlink: string;
  followedHyperlink: string;
}

/** Live workbook schema containing ordered sheets and the active sheet ID. */
export interface Workbook {
  /** Sheets in display/tab order. */
  sheets: Sheet[];
  /** Active sheet ID and initial tab presented when the grid is created. */
  activeSheet: SheetId;
  /** Formula names shared by the workbook or shadowed within a sheet scope. */
  namedRanges?: NamedRangeSnapshot[];
  /** OOXML parts from an imported file, kept as they are; edits drop the parts that depend on them. */
  xlsxSource?: XlsxSourceSnapshot;
  /** Iterative calculation options; absent means the defaults. */
  calculation?: CalculationSettings;
  /** Font of cells without their own family or size; absent means `Theme.font`. */
  defaultFont?: WorkbookFont;
  /**
   * What a cell looks like when neither it nor its column has a format, as Excel's Normal
   * style. Absent means Excel's defaults, with the text at the bottom.
   */
  plainStyle?: Style;
  /** Colors of the workbook theme; absent means Excel's default Office theme. */
  themeColors?: WorkbookThemeColors;
  /** Relationships between workbook tables; absent means none. */
  dataModel?: DataModel;
  /** Saved refreshable queries; absent means none. */
  queries?: SavedQuery[];
  /** Saved values of linked workbooks; absent means none. */
  externalLinks?: ExternalLink[];
  /** The images that pictures show, each once; absent means none. */
  media?: WorkbookMedia[];
}

/** The sheet that `addSheet` adds: its name, and optionally its ID, kind, size, columns and tab position. */
export interface AddSheetInput {
  /**
   * The sheet's stable ID. Absent, the grid makes one up that no sheet of the
   * grid has had, removed sheets included.
   *
   * The ID of a removed sheet means that sheet: it brings the sheet's
   * identity back, as undoing its removal does, so what still refers to the
   * removed sheet, such as a conditional format on another sheet, reads the
   * added one. Pass a removed sheet's ID only to add that sheet back.
   */
  id?: SheetId;
  name: string;
  /** `"dashboard"` adds a dashboard, which ignores `rowCount` and `columns`. */
  kind?: SheetKind;
  rowCount?: number;
  columns?: Column[];
  /** Zero-based tab position of the new sheet; absent adds it after the last tab. */
  index?: number;
}

/**
 * A defined name: a workbook-global or sheet-scoped name that formulas use.
 * It refers to one rectangular range, or holds a formula such as a constant,
 * an expression or a `LAMBDA`.
 */
export type NamedRangeSnapshot = NamedReferenceSnapshot | NamedFormulaSnapshot;

/** A defined name that refers to one rectangular range. */
interface NamedReferenceSnapshot {
  name: string;
  /** Formula-context sheet whose local definition shadows the workbook definition. */
  scope?: SheetId;
  range: Range;
  formula?: never;
}

/**
 * A defined name that holds a formula, written with its leading `=`.
 * Relative references in it are relative to cell A1, as in an XLSX file: a
 * formula that uses the name at C5 reads them two columns right and four
 * rows down. A `LAMBDA` name is called like a function (`=MYFN(A1)`).
 */
interface NamedFormulaSnapshot {
  name: string;
  /** Formula-context sheet whose local definition shadows the workbook definition. */
  scope?: SheetId;
  formula: string;
  range?: never;
}

/** What happens to a value that fails a data-validation rule: `reject` refuses it, `warn` accepts it after a warning, and `allow` accepts it without an alert. */
export type ValidationPolicy = "reject" | "warn" | "allow";

/**
 * The style of Excel's error alert for a value a rule rejects, chosen in Data
 * Validation › Error Alert. `stop` refuses the value (Retry, Cancel);
 * `warning` asks whether to keep it (Yes, No, Cancel); `information` tells
 * the user and keeps it (OK, Cancel).
 */
export type ValidationErrorStyle = "stop" | "warning" | "information";

/**
 * One bound of a validation comparison. It is a number, or a formula with its
 * leading `=`, such as `"=B1"` or `"=TODAY()"`, as Excel's Minimum and Maximum
 * boxes take. A formula's relative references are relative to the top-left cell
 * of the rule's range; each checked cell reads them shifted to itself, as Excel
 * does.
 */
export type DataValidationOperand = number | string;

/**
 * Native comparison semantics for numeric, date-serial, and text-length validation.
 * Interval operands are inclusive; `notBetween` accepts values outside that interval.
 */
export type DataValidationComparison =
  | {
      operator: "between" | "notBetween";
      min: DataValidationOperand;
      max: DataValidationOperand;
    }
  | {
      operator:
        | "equal"
        | "notEqual"
        | "greaterThan"
        | "lessThan"
        | "greaterThanOrEqual"
        | "lessThanOrEqual";
      value: DataValidationOperand;
    };

/**
 * Serializable condition enforced by a data-validation rule.
 *
 * A number, date, time or text-length condition without a `comparison` takes
 * any value of its kind. Formulas (`source`, `formula`, formula operands) are relative to the
 * top-left cell of the rule's range, as in Excel.
 */
export type DataValidationCondition =
  /** Excel's "Any value": every value passes; the rule carries an input message. */
  | { kind: "any" }
  | { kind: "list"; values: readonly CellScalar[]; allowCustom?: boolean }
  /**
   * A list whose items are the cells of a range or a defined name, written
   * as Excel's Source box takes it: `"=$H$2:$H$5"`, `"=Lists!$A$1:$A$9"` or
   * `"=Regions"`. The list follows edits to those cells.
   */
  | { kind: "list"; source: string; allowCustom?: boolean }
  | { kind: "number"; integer?: boolean; comparison?: DataValidationComparison }
  | { kind: "date"; comparison?: DataValidationComparison }
  /** A time of day as a fraction of a day: 0.5 is 12:00. */
  | { kind: "time"; comparison?: DataValidationComparison }
  | { kind: "textLength"; comparison?: DataValidationComparison }
  /**
   * Excel's Custom: a value passes when `formula` (with its leading `=`) is
   * TRUE or a non-zero number in its cell with the value in it, as in
   * `"=COUNTIF($A:$A,A1)=1"`.
   */
  | { kind: "custom"; formula: string }
  | {
      kind: "checkbox";
      checkedValue?: CellScalar;
      uncheckedValue?: CellScalar;
    };

/** One stable, range-scoped data-entry rule. Blank cells are allowed unless disabled. */
export interface DataValidationRule {
  /** Stable ID, unique on the sheet; validation issues report it as `ruleId`. */
  id: string;
  /** Cells the rule checks. */
  range: Range;
  /** What a value must satisfy, such as a list of choices or a number range. */
  condition: DataValidationCondition;
  /**
   * `reject` refuses a failing value, `warn` accepts it with a warning, `allow`
   * skips the check. In the grid, `reject` shows a Stop alert, `warn` a Warning
   * or Information alert ({@link DataValidationRule.errorStyle}), and `allow`
   * no alert (Excel's "Show error alert" turned off).
   */
  policy: ValidationPolicy;
  /** Whether clearing a cell passes the rule; defaults to `true`. */
  allowBlank?: boolean;
  /**
   * Whether a list rule shows its dropdown arrow and list (Excel's "In-cell
   * dropdown"); defaults to `true`. Other kinds ignore it.
   */
  inCellDropdown?: boolean;
  /**
   * The error alert's message, shown when a value fails. Without it, the grid
   * shows Excel's default text and `MutationIssue.message` is built from the
   * condition. At most 255 characters.
   */
  helpText?: string;
  /** The error alert's title; without it, "Data Validation". At most 32 characters. */
  errorTitle?: string;
  /**
   * The error alert's style. Must agree with `policy`: `stop` (the default)
   * for `reject`; `warning` (the default) or `information` for `warn`. With
   * `allow` it keeps the style chosen while the alert is off; default `stop`.
   */
  errorStyle?: ValidationErrorStyle;
  /** Whether the input message shows when a cell of the rule is selected; defaults to `true`. */
  showInputMessage?: boolean;
  /** The input message's title. At most 32 characters. */
  inputTitle?: string;
  /** The input message, shown beside a selected cell of the rule. At most 255 characters. */
  inputMessage?: string;
}

/** A range protected in the browser, saved with the workbook. Your resolver decides whether a local edit may proceed. */
export interface ProtectedRange {
  /** Your name for this lock, unique on the sheet; with it you change or remove the lock later. */
  id: string;
  /**
   * Cells the protection covers: 1 to 1,024 ranges that don't overlap. They follow
   * their cells, so moving a part of them away leaves several.
   */
  ranges: Range[];
  /** Name to show users, such as "Totals"; not used for decisions. */
  label?: string;
  /** Your key for the permission your `ProtectionResolver` checks; Sheetwrite only passes it on. */
  permissionKey?: string;
}

/** Serializable plain-text note anchored to a cell. */
export interface CellNote {
  /** Cell the note is attached to. */
  addr: CellAddress;
  /** The note's plain text. */
  text: string;
  /**
   * Whether the note stays shown beside its cell (Excel's Show/Hide Note,
   * saved in XLSX as the note's `<x:Visible/>`). Hidden by default: the note
   * shows while the pointer rests on its cell.
   */
  visible?: boolean;
}

/** Atomic or partial handling for locally denied operations. */
export type MutationPolicyMode = "atomic" | "partial";

/**
 * The gesture/operation that produced a committed transaction. Consumers
 * switching on reasons MUST keep a default branch — the union grows with new
 * mutation features.
 */
export type CommitReason =
  | "edit-blur"
  | "edit-enter"
  | "edit-tab"
  | "edit-programmatic"
  | "paste"
  /** Never emitted: a cut changes nothing, and its paste commits as `"paste"`. */
  | "cut"
  | "clear"
  | "fill"
  /** Row/column insert/delete/resize. */
  | "structure"
  /** Style, merge, and format actions. */
  | "style"
  /** Find-and-replace. */
  | "replace"
  /** In-place sort that moves the rows of a range. */
  | "sort"
  | "undo"
  | "redo"
  /** Restore of a history version. */
  | "restore"
  /** `store.applyTransaction` from your code, or anything unclassified. */
  | "api";

/** The local operation and the protected range it touches, passed to your resolver. */
export interface ProtectionRequest {
  /** The protected range the operation touches. */
  protectedRange: Readonly<ProtectedRange>;
  /** The local operation waiting for your answer. */
  operation: Readonly<DocumentOp>;
  /** The user action or API call that produced the operation, such as `"paste"`. */
  commitReason: CommitReason;
}

/** Your callback that allows or denies a local edit to a protected range. It runs in the browser only. */
export type ProtectionResolver = (request: ProtectionRequest) => "allow" | "deny";

/** Stable lifecycle rejection codes suitable for inline sheet-management UI. */
export type SheetLifecycleIssueCode =
  | SheetNameIssueCode
  | "duplicate-sheet-id"
  | "sheet-not-found"
  | "invalid-sheet"
  | "invalid-position"
  | "last-visible-sheet";

/** Structured warning or rejection produced while applying an operation. */
export type MutationIssue =
  | {
      kind: "validation";
      severity: "error" | "warning";
      ruleId: string;
      addr: CellAddress;
      value: CellValue;
      message: string;
      operationIndex: number;
    }
  | {
      kind: "protection";
      severity: "error";
      protectedRangeId: string;
      range: Range;
      operationIndex: number;
      message: string;
    }
  | {
      kind: "invalid-operation";
      severity: "error";
      operationIndex: number;
      message: string;
    }
  | {
      kind: "resource-limit";
      severity: "error";
      /**
       * Resource dimension exceeded by the transaction, its server versions,
       * or the durable pending queue; or the document limit a row or column
       * insert would pass (`sheet-rows` and `sheet-columns`); or
       * `filled-cells`, the cells of the workbook that would have content or a
       * format of their own; or `validation-checks`, the work a transaction's data validation may
       * take, counted in rule tests, list cells read and formula results.
       */
      resource:
        | "operations"
        | "encoded-bytes"
        | "batch-versions"
        | "pending-commits"
        | "pending-operations"
        | "pending-encoded-bytes"
        | "paged-dirty-cells"
        | "sheet-rows"
        | "sheet-columns"
        | "filled-cells"
        | "validation-checks";
      /** Count or incrementally observed encoded bytes at rejection. */
      actual: number;
      /** Configured inclusive ceiling for the resource. */
      max: number;
      message: string;
    }
  | {
      kind: "sheet-lifecycle";
      severity: "error";
      code: SheetLifecycleIssueCode;
      sheet?: SheetId;
      operationIndex: number;
      message: string;
    }
  /**
   * An edit that needs cells the datasource has not delivered yet: it reads
   * them, or its undo could not put them back. Load `ranges`, then apply the
   * edit again.
   */
  | {
      kind: "incomplete-data";
      severity: "error";
      /** Where the cells are; at most 64 ranges are named. */
      ranges: Range[];
      operationIndex: number;
      message: string;
    }
  /** A local write into cells a pivot table's output owns. */
  | {
      kind: "pivot-output";
      severity: "error";
      pivotId: string;
      range: Range;
      operationIndex: number;
      message: string;
    };

/** Persistent display and grouping metadata for one document row. */
export interface RowMetadata {
  /** Row height in CSS pixels; absent uses the theme's row height. */
  height?: number;
  /** `true` hides the row; it keeps its data and formulas. */
  hidden?: boolean;
}

/** Serializable cell value and optional style inside a snapshot block. */
export interface SnapshotCell {
  /** Row of the cell, counted from the block's first row (0 is that row). */
  rowOffset: number;
  /** Column of the cell, counted from the block's first column. */
  colOffset: number;
  /** The cell's content: a literal value, a typed error, a formula, or a reference. */
  value: CellValue;
  /** The cell's own format; without one it shows that of its column. */
  style?: Style | null;
  /**
   * For a formula, the value a file saved as its result. While a circular
   * reference keeps the formula from calculating, the cell shows this value,
   * as Excel does when it opens the file, until an edit reaches the loop;
   * otherwise the formula's own result replaces it. XLSX import keeps it for
   * the formulas the file marks as calculated always, among them every
   * circular reference.
   */
  saved?: Extract<CellValue, { kind: "literal" | "error" }>;
}
/**
 * Dense row-major mutation payload. Primitive arrays keep large paste/fill
 * operations JSON-safe without allocating one operation object per cell.
 * Formulas and typed errors are sparse exceptions keyed by row-major offset.
 */
export interface PackedCellBlock {
  /** Rows in the block; `values` holds `rowCount * colCount` entries. */
  rowCount: number;
  /** Columns in the block: the length of one row in `values`. */
  colCount: number;
  /** One value per cell, row by row: cell (r, c) is at `r * colCount + c`. */
  values: CellScalar[];
  /** Cells that hold a formula, as row-major offset and source text such as `=A1*2`. */
  formulas?: Array<[offset: number, source: string]>;
  /**
   * Cells that hold a typed error constant, such as `#N/A`, as row-major
   * offset and the error. Its entry in `values` is the error's text.
   */
  errors?: Array<[offset: number, error: CellErrorCode]>;
  /** The distinct styles the block uses; `styleIds` points into it. */
  styleTable?: (Style | null)[];
  /** One index into `styleTable` per cell, in the same order as `values`. */
  styleIds?: number[];
}

/** Sparse row-major cells bounded by one rectangular block. */
export interface CellBlock {
  /** Zero-based sheet row of the block's first row. */
  startRow: number;
  /** Zero-based sheet column of the block's first column. */
  startCol: number;
  /** Rows the block spans, down from `startRow`. */
  rowCount: number;
  /** Columns the block spans, right from `startCol`. */
  colCount: number;
  /** The block's stored cells, placed by offsets from its first row and column. */
  cells: SnapshotCell[];
}

/** The cell of a formula that keeps the cells it spills into, see `SheetSnapshot.spillHolders`. */
export interface SpillHolder {
  row: number;
  col: number;
}

/** A change to whether a formula keeps the cells it spills into, see `setSpillHolders`. */
export interface SpillHolderChange extends SpillHolder {
  /** `false` when another formula may take the cells. */
  holds: boolean;
}

/** Serializable complete state for one workbook sheet. */
export interface SheetSnapshot {
  /** Stable identifier, unique within the workbook and used by every cell address. */
  id: SheetId;
  /** User-facing sheet name shown in tabs and workbook exports. */
  name: string;
  /** Zero-based position of the sheet's tab. */
  order: number;
  /** A dashboard holds items and no cells; absent means a worksheet. */
  kind?: SheetKind;
  /** Items of a dashboard sheet; only on `kind: "dashboard"`. */
  dashboard?: Dashboard;
  /** Hidden worksheets remain in the workbook and retain formulas/references. */
  visibility?: SheetVisibility;
  /** See `Sheet.tabColor`. */
  tabColor?: string;
  /** Rows in the sheet, empty rows after the last stored cell included. */
  rowCount: number;
  /** Keys are stable, unique document column identities as well as datasource keys. */
  columns: Column[];
  /** Leading rows pinned above the scrolling body; absent or 0 means none. */
  frozenRows?: number;
  /** Leading columns pinned left of the scrolling body; absent or 0 means none. */
  frozenCols?: number;
  /** See `Sheet.activeCell`. */
  activeCell?: { row: number; col: number };
  /** See `Sheet.zoom`. */
  zoom?: number;
  /** See `Sheet.rightToLeft`. */
  rightToLeft?: boolean;
  /** See `Sheet.split`. */
  split?: SheetSplit;
  /** Height and hidden state of rows that differ from the default, as `[row, metadata]` pairs. */
  rowMeta?: Array<[row: number, meta: RowMetadata]>;
  /** Merged-cell regions; covered cells render and export from the top-left cell. */
  merges?: MergeRange[];
  /** Conditional styles, in precedence order. */
  conditionalFormats?: ConditionalFormatRule[];
  /** Hyperlinks attached to ranges of the sheet. */
  hyperlinks?: CellHyperlink[];
  /** Data-entry rules checked when a value is written. */
  validationRules?: DataValidationRule[];
  /** Ranges whose edits go through your `ProtectionResolver`. */
  protectedRanges?: ProtectedRange[];
  /**
   * Formulas that keep the cells they spill into, although another formula that
   * wants them starts earlier in the sheet. As in Excel, the one that held the
   * cells first keeps them.
   */
  spillHolders?: SpillHolder[];
  /** Plain-text notes attached to cells. */
  notes?: CellNote[];
  /** Sort keys of the sheet's view, primary first. */
  sortKeys?: SortKey[];
  /** See `Sheet.sortState`. */
  sortState?: WorkbookTableXmlElement;
  /** Column filters of the sheet's view, as `[column index, filter]` pairs. */
  filters?: Array<[col: number, filter: ColumnFilter]>;
  /** See `Sheet.autoFilter`. */
  autoFilter?: AutoFilter;
  /** Collapsible row groups. */
  rowGroups?: RowGroup[];
  /** Workbook tables anchored on this sheet. */
  tables?: WorkbookTable[];
  /** Charts anchored on this sheet. */
  charts?: ChartDefinition[];
  /** Pivot tables anchored on this sheet. */
  pivots?: PivotDefinition[];
  /** Slicers and timelines anchored on this sheet. */
  slicers?: SheetSlicer[];
  /** Pictures on this sheet, in drawing order. */
  pictures?: SheetPicture[];
  /** The sheet's non-empty cells, in rectangular blocks. */
  cells: CellBlock[];
}

/**
 * One OOXML part kept from the imported file. It is kept as its original
 * compressed ZIP payload so a save copies it without inflating or
 * recompressing. Runtime copies are frozen.
 */
export interface XlsxSourcePart {
  /** Path of the part inside the `.xlsx` file, such as `xl/media/image1.png`. */
  readonly name: string;
  /** The part's MIME content type from the package's `[Content_Types].xml`. */
  readonly contentType: string;
  /** ZIP compression method of `data`: 0 for stored, 8 for deflate. */
  readonly method: 0 | 8;
  /** CRC-32 checksum of the uncompressed part, as the ZIP entry records it. */
  readonly crc32: number;
  /** Size of the part in bytes once uncompressed. */
  readonly uncompressedSize: number;
  /** Base64 of the compressed payload. */
  readonly data: string;
}

/** What a kept group of parts reads; any change to it drops the group on save. */
export interface XlsxSourceDependency {
  /** Stable ID of the sheet the graph reads. */
  readonly sheetId: SheetId;
  /** Sheet name at import; OOXML formulas inside the graph refer to sheets by name. */
  readonly name: string;
  /** `layout` graphs (images) only follow row/column structure; `values` graphs (charts, pivots) read cells. */
  readonly scope: "layout" | "values";
  /**
   * 64-bit hex fingerprint of the sheet at import, for snapshots that are exported without a
   * Store. A `values` graph has none when its file was opened straight into a Store; exporting
   * a snapshot without a Store then drops the graph.
   */
  readonly digest?: string;
}

/**
 * Workbook objects that a kept part names by the numbers Excel gave them. A
 * save writes the numbers they have in the new file, and drops the part once
 * one of them is gone.
 */
export interface XlsxSourceLinks {
  /** `WorkbookTable.id` of the table the part belongs to or filters. */
  readonly table?: string;
  /**
   * Column IDs of `table`, in the order the part names them: the columns a
   * query table fills, or the column a table slicer lists.
   */
  readonly columns?: readonly string[];
  /** Sheets in the order the part names them, such as those of the PivotTables a slicer filters. */
  readonly sheets?: readonly SheetId[];
}

/** One relationship from the package, workbook, or a sheet to a retained part graph. */
export interface XlsxSourceGraph {
  /** Which part holds the relationship: the package root, the workbook, or a sheet. */
  readonly owner: "root" | "workbook" | "sheet";
  /** Stable ID of the owning sheet when `owner` is `"sheet"`. */
  readonly sheetId?: SheetId;
  /** OPC relationship type URI. */
  readonly type: string;
  /** Relationship target part. */
  readonly target: string;
  /** Pivot cache id written into `<pivotCaches>`. */
  readonly cacheId?: string;
  /**
   * A digest of the workbook's queries at import. It is the 64-bit hex digest
   * of `workbook.queries`, for graphs that hold saved query definitions (the
   * DataMashup and its connections). Any query change makes the graph stale, so
   * it is dropped.
   */
  readonly queries?: string;
  /**
   * 64-bit hex digest of the `workbook.externalLinks` entry that an external
   * link part holds, at import. When that link's values change, the part is
   * stale: it is dropped and the link is written from the model.
   */
  readonly externalLink?: string;
  /**
   * Power Query members of a kept DataMashup that no saved query represents,
   * with the codec's reason. They leave with the graph, so a list never names
   * a member that the next XLSX save would drop.
   */
  readonly unsupportedQueries?: readonly XlsxUnsupportedQuery[];
  /** Tables, columns and sheets that the kept parts name by Excel's numbers. */
  readonly links?: XlsxSourceLinks;
  /**
   * Excel's data model, on the graph of its model part. The part is written
   * back byte for byte while the workbook's data model and its queries are as
   * imported and its pivots need nothing new. Changed cells are no reason to
   * write it anew: Excel leaves it as it is too, until the next Refresh All.
   */
  readonly dataModel?: XlsxSourceDataModel;
  /** Every retained part reached from `target`, including `.rels` parts. */
  readonly parts: readonly string[];
  /** Sheets the graph reads; a change to any of them drops the graph on save. */
  readonly dependencies: readonly XlsxSourceDependency[];
}

/**
 * What a kept Excel data model needs from the workbook part, and what it was
 * kept for. A save that finds the model changed writes Sheetwrite's model
 * instead and reports the tables only Excel's model held (`model-loss`).
 */
export interface XlsxSourceDataModel {
  /** 64-bit hex digest of `workbook.dataModel` and `workbook.queries` at import. */
  readonly digest: string;
  /** The model's tables, as the workbook lists them. */
  readonly tables: readonly XlsxSourceModelTable[];
  /** The model's active relationships, as the workbook lists them, by Excel's names. */
  readonly relationships: readonly XlsxSourceModelRelationship[];
  /** The hidden names that name each worksheet table the model loads (`_xlcn.` names). */
  readonly names: readonly XlsxSourceDefinedName[];
  /**
   * The names at import of the columns of each `worksheetTable`. Excel's model keeps the table of
   * a deleted sheet, and nothing else knows its columns then. A column of the model that isn't
   * here is only in the model.
   */
  readonly columns: readonly {
    readonly table: string;
    readonly column: string;
    readonly name: string;
  }[];
  /**
   * The columns of the model, and their summaries such as `SUM`, that its pivots needed at import.
   * While they need no others, Excel's model has everything.
   */
  readonly needs: readonly {
    readonly table: string;
    readonly column: string;
    readonly name?: string;
    readonly summary?: string;
  }[];
  /** The PivotTables over the model that the file held. */
  readonly pivots: readonly { readonly id: string }[];
}

/** One table of a kept Excel data model. */
export interface XlsxSourceModelTable {
  /** Excel's ID of the table. */
  readonly id: string;
  /** The table's name in the model, which DAX uses. */
  readonly name: string;
  /** Name of the connection that loads it. */
  readonly connection: string;
  /** Whether only Excel's model holds its rows: no worksheet table of the workbook has them. */
  readonly modelOnly?: boolean;
  /**
   * ID of the worksheet table with the same rows, which can have another name. A pivot over the
   * model is written with the model's name.
   */
  readonly worksheetTable?: string;
  /** The name of `worksheetTable` at import. After a rename, formulas are compared under this name. */
  readonly worksheetTableName?: string;
}

/** One active relationship of a kept Excel data model, by model table and column names. */
export interface XlsxSourceModelRelationship {
  readonly fromTable: string;
  readonly fromColumn: string;
  readonly toTable: string;
  readonly toColumn: string;
}

/** A defined name a kept part needs, written back hidden. */
export interface XlsxSourceDefinedName {
  readonly name: string;
  /** Its formula, without `=`, such as `Regions[]`. */
  readonly formula: string;
  /**
   * ID of the worksheet table that the formula names, from which Excel's data model loads its
   * rows. The formula follows a rename.
   */
  readonly worksheetTable?: string;
}

/** A kept Power Query member and why the query engine cannot run it. */
export interface XlsxUnsupportedQuery {
  /** Section member name, at most 1,024 characters. */
  readonly member: string;
  /** The codec's reason code, at most 64 characters. */
  readonly reason: string;
}

/** Bounded, frozen record of the OOXML parts Sheetwrite does not model. */
export interface XlsxSourceSnapshot {
  /** The kept parts, each still compressed as in the original file. */
  readonly parts: readonly XlsxSourcePart[];
  /** The relationships that reach the kept parts, with what each one depends on. */
  readonly graphs: readonly XlsxSourceGraph[];
  /** Targets of graphs dropped by committed edits; undo does not restore them. */
  readonly dropped?: readonly string[];
}

/** Schema-versioned serializable workbook document. */
export interface WorkbookSnapshot {
  /** Format version of the snapshot. Sheetwrite 0.8 and older wrote `1`, which is refused. */
  schemaVersion: 2;
  /** ID of the document in your storage, kept through sync and persistence. */
  documentId?: string;
  /** Document version the snapshot was taken at, as sync and persistence count it; absent means 0. */
  version?: number;
  /** Workbook-wide state: the active sheet, named ranges, and kept XLSX parts. */
  workbook: {
    /** Stable ID of the sheet shown when the workbook opens. */
    activeSheet: SheetId;
    namedRanges?: NamedRangeSnapshot[];
    /** OOXML parts kept as they are for the next XLSX save; Sheetwrite never reads them. */
    xlsxSource?: XlsxSourceSnapshot;
    /** Iterative calculation options; omitted when every field has its default. */
    calculation?: CalculationSettings;
    /** Font of cells without their own family or size; omitted when the workbook has none. */
    defaultFont?: WorkbookFont;
    /**
     * What a cell looks like when neither it nor its column has a format. A saved workbook
     * always has it. One without it counts as saved by 0.8, whose text was in the middle.
     */
    plainStyle?: Style;
    /** Colors of the workbook theme; omitted when the workbook has none of its own. */
    themeColors?: WorkbookThemeColors;
    /** Relationships between workbook tables; omitted when there are none. */
    dataModel?: DataModel;
    /** Saved refreshable queries; omitted when there are none. */
    queries?: SavedQuery[];
    /** Saved values of linked workbooks; omitted when there are none. */
    externalLinks?: ExternalLink[];
    /** The images the sheets' pictures show; omitted when no picture shows one. */
    media?: WorkbookMedia[];
  };
  /** Every sheet of the workbook, worksheets and dashboards alike. */
  sheets: SheetSnapshot[];
}

/**
 * One change to a document, as plain data. A transaction holds a list of them,
 * and so do undo, saving and syncing.
 */
export type DocumentOp =
  /**
   * Write a cell's value, reference or formula. `style` replaces the cell's
   * style; left out, the cell keeps its style, as entering a value or formula
   * does in Excel, and `null` removes it.
   */
  | { op: "set"; addr: CellAddress; value: CellValue; style?: Style | null }
  /** Write the values, formulas and styles of a range, one entry per cell. */
  | { op: "setRange"; range: Range; cells: SnapshotCell[] }
  /** Write a range from packed lists, which is shorter than one entry per cell. */
  | { op: "setBlock"; range: Range; block: PackedCellBlock }
  /** Write a range from compressed data. */
  | {
      op: "restoreBlock";
      range: Range;
      encoding: "deflate-json-v1";
      decodedBytes: number;
      data: string;
    }
  /** Change the style of a range, or remove it with `null`. */
  | { op: "setRangeStyle"; range: Range; style: Style | null }
  /** Empty a range: its contents, its styles or both. */
  | { op: "clearRange"; range: Range; contents?: boolean; style?: boolean }
  /**
   * Move the rows of `range` by a permutation, as an in-place sort does. Target
   * row offset `i` receives the cells of source row offset `order[i]`. `order`
   * holds one little-endian `u32` per row of `range`, in base64.
   */
  | { op: "permuteRows"; range: Range; encoding: "u32le-base64-v1"; order: string }
  /**
   * Insert rows; references follow, as in Excel. With `atEnd`, the sheet only grows
   * and every formula stays as written.
   */
  | { op: "addRows"; sheet: SheetId; at: number; count: number; atEnd?: boolean }
  /**
   * Delete rows; references follow, as in Excel. With `atEnd`, the rows are the
   * last ones, and the operation is refused when one of them holds data.
   */
  | { op: "removeRows"; sheet: SheetId; at: number; count: number; atEnd?: boolean }
  /** Move rows to another place on the sheet. */
  | { op: "moveRows"; sheet: SheetId; from: number; count: number; to: number }
  /** Insert columns. `atEnd` works as for rows. */
  | { op: "addColumns"; sheet: SheetId; at: number; columns: Column[]; atEnd?: boolean }
  /** Delete columns. `atEnd` works as for rows. */
  | { op: "removeColumns"; sheet: SheetId; at: number; count: number; atEnd?: boolean }
  /** Move columns to another place on the sheet. */
  | { op: "moveColumns"; sheet: SheetId; from: number; count: number; to: number }
  /**
   * Move the cells of `range` so that its top-left cell lands on `to`, which
   * may be on another sheet, as Excel's Cut and Paste does. The cells it
   * lands on are replaced, the cells it leaves are emptied, and every
   * reference to a moved cell follows it.
   *
   * With `shift`, it is Excel's Insert or Delete with Shift cells instead:
   * `range` moves along one axis of its sheet, and references to every cell
   * of its columns (rows, for a move along a row) from where it starts or
   * lands to the sheet's edge follow the rule of inserted and deleted rows.
   * Moving down or right inserts the cells it leaves; moving up or left
   * deletes the cells between where it lands and where it started, so
   * references to them become `#REF!`.
   */
  | { op: "moveCells"; range: Range; to: CellAddress; shift?: true }
  /** Change a column's width, title, number format or other settings. */
  | { op: "setColumn"; sheet: SheetId; col: number; patch: Partial<Column> }
  /** Change a row's height or hide it. */
  | { op: "setRowMeta"; sheet: SheetId; row: number; meta: RowMetadata | null }
  /** Merge cells. */
  | { op: "addMerge"; sheet: SheetId; merge: MergeRange }
  /** Unmerge cells. */
  | { op: "removeMerge"; sheet: SheetId; merge: MergeRange }
  /** Add a sheet with everything on it. */
  | { op: "addSheet"; sheet: SheetSnapshot }
  /** Delete a sheet. */
  | { op: "removeSheet"; sheet: SheetId }
  /** Rename a sheet. */
  | { op: "renameSheet"; sheet: SheetId; name: string }
  /** Move a sheet to another place among the tabs. */
  | { op: "moveSheet"; sheet: SheetId; to: number }
  /** Show or hide a sheet. */
  | { op: "setSheetVisibility"; sheet: SheetId; visibility: SheetVisibility }
  /** Make a table. */
  | { op: "addTable"; table: WorkbookTable }
  /** Change a table. */
  | { op: "updateTable"; sheet: SheetId; tableId: string; patch: WorkbookTablePatch }
  /** Remove a table. */
  | { op: "removeTable"; sheet: SheetId; tableId: string }
  /**
   * Change what belongs to the whole sheet: frozen rows and columns, conditional
   * formats, row groups, sorting, filters, AutoFilter and the tab's color.
   */
  | {
      op: "setSheetMeta";
      sheet: SheetId;
      patch: {
        frozenRows?: number;
        frozenCols?: number;
        conditionalFormats?: ConditionalFormatRule[];
        rowGroups?: RowGroup[];
        sortKeys?: SortKey[];
        filters?: Array<[col: number, filter: ColumnFilter]>;
        /** Turn the sheet's AutoFilter on for a range, or off with `null`. */
        autoFilter?: AutoFilter | null;
        /** Color the sheet's tab (`#RRGGBB`), or show the default tab with `null`. */
        tabColor?: string | null;
      };
    }
  /** Add a data validation rule, or replace the one with the same id. */
  | { op: "setValidationRule"; sheet: SheetId; rule: DataValidationRule }
  /** Remove a data validation rule. */
  | { op: "removeValidationRule"; sheet: SheetId; id: string }
  /** Add a link, or replace the one with the same id. */
  | { op: "setHyperlink"; sheet: SheetId; hyperlink: CellHyperlink }
  /** Remove a link. */
  | { op: "removeHyperlink"; sheet: SheetId; id: string }
  /** Lock ranges, or change the lock with the same id. */
  | { op: "setProtectedRange"; sheet: SheetId; protectedRange: ProtectedRange }
  /** Remove a lock. */
  | { op: "removeProtectedRange"; sheet: SheetId; id: string }
  /** Which formulas keep the cells they spill into. An edit adds it where it is needed. */
  | { op: "setSpillHolders"; sheet: SheetId; cells: readonly SpillHolderChange[] }
  /**
   * Set, replace or (with `null` or empty text) remove a cell's note.
   * `visible` shows or hides it beside its cell, as Excel's Show/Hide Note
   * does; left out, the note keeps its visibility, and a new note is hidden.
   */
  | { op: "setNote"; addr: CellAddress; text: string | null; visible?: boolean }
  /** Give a range a name, or change what a name means. */
  | { op: "setNamedRange"; namedRange: NamedRangeSnapshot }
  /** Remove a name. */
  | { op: "removeNamedRange"; name: string; scope?: SheetId }
  /** Change how the workbook calculates, for example circular references. */
  | { op: "setCalculation"; calculation: CalculationSettings }
  /** Replace the saved values of every linked workbook; an empty list removes them. */
  | { op: "setExternalLinks"; links: ExternalLink[] }
  /** Insert or replace the relationship with `relationship.id`. */
  | { op: "setRelationship"; relationship: TableRelationship }
  /** Remove a relationship. */
  | { op: "removeRelationship"; id: string }
  /** Insert or replace a model measure by its stable identity. */
  | { op: "setMeasure"; measure: Measure }
  /** Remove a measure while keeping pivot references for undo. */
  | { op: "removeMeasure"; id: string }
  /** Mark `dateTable.table` as a date table with its date column, replacing its mark. */
  | { op: "setDateTable"; dateTable: TableColumnRef }
  /** Remove the date table mark of `table`. */
  | { op: "removeDateTable"; table: string }
  /** Insert or replace a calculated column of the data model by its stable identity. */
  | { op: "setCalculatedColumn"; column: CalculatedColumn }
  /** Remove a calculated column of the data model. */
  | { op: "removeCalculatedColumn"; id: string }
  /** Insert or replace a hierarchy of a model table by its stable identity. */
  | { op: "setHierarchy"; hierarchy: ModelHierarchy }
  /** Remove a hierarchy of a model table. */
  | { op: "removeHierarchy"; id: string }
  /** Insert or replace the saved query with `query.id`. */
  | { op: "setQuery"; query: SavedQuery }
  /** Remove a saved query; its output table and values stay. */
  | { op: "removeQuery"; id: string }
  /** Add a chart, or replace the one with the same id. */
  | { op: "setChart"; sheet: SheetId; chart: ChartDefinition }
  /** Remove a chart. */
  | { op: "removeChart"; sheet: SheetId; id: string }

  /** Insert or replace the pivot with `pivot.id` on `sheet`. */
  | { op: "setPivot"; sheet: SheetId; pivot: PivotDefinition }
  /** Remove a pivot table. */
  | { op: "removePivot"; sheet: SheetId; id: string }

  /** Insert or replace the slicer or timeline with `slicer.id` on `sheet`. */
  | { op: "setSlicer"; sheet: SheetId; slicer: SheetSlicer }
  /** Remove a slicer or timeline. */
  | { op: "removeSlicer"; sheet: SheetId; id: string }

  /** Add an image to `Workbook.media`; one with the same ID already there makes it a no-op. */
  | { op: "addMedia"; media: WorkbookMedia }
  /**
   * Insert or replace the picture with `picture.id` on `sheet`, at `index` in
   * the drawing order when given (Bring to Front, Send to Back), else in its
   * place or last. Its media must be in the workbook.
   */
  | { op: "setPicture"; sheet: SheetId; picture: SheetPicture; index?: number }
  /** Remove a picture. */
  | { op: "removePicture"; sheet: SheetId; id: string }

  /** Insert or replace the item with `item.id` on the dashboard `sheet`. */
  | { op: "setDashboardItem"; sheet: SheetId; item: DashboardItem }
  /** Remove an item from a dashboard. */
  | { op: "removeDashboardItem"; sheet: SheetId; id: string };
