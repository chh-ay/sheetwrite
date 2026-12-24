// Grid configuration, events, actions, search, and imperative API contracts.
// No runtime values live here.

import type { EngineFamily, EngineOptions, EngineSource } from "../engine.js";
import type { SheetwriteError } from "../errors.js";
import type { ResolvedHyperlinkTarget } from "../hyperlink.js";
import type { IconName } from "../icons/icon-names.js";
import type {
  RuntimeMemoryObservation,
  RuntimeResourceOperation,
  RuntimeResourcePhase,
  RuntimeResourceSnapshot,
} from "../resource-accounting.js";
import type { SnapshotResourceLimits } from "../snapshot-limits.js";
import type { SheetwriteAddon } from "./addon.js";
import type {
  CellAlign,
  CellHyperlink,
  CellScalar,
  CellStyle,
  CellTextRotation,
  CellValue,
  CellVerticalAlign,
  Column,
  ColumnFilter,
  ConditionalFormatRule,
} from "./cell.js";
import type { ChartDefinition, ChartRef } from "./chart.js";
import type {
  CellAddress,
  HighlightRange,
  PresenceOverlay,
  Range,
  Selection,
  SheetId,
} from "./coordinates.js";
import type { CsvExportOptions, CsvExportReport } from "./csv.js";
import type {
  AggregateOp,
  ColumnarData,
  DataSource,
  DataSourceErrorEvent,
  DataSourceStorageOptions,
} from "./data.js";
import type {
  AddSheetInput,
  AutoFilter,
  DataValidationRule,
  DocumentOp,
  MutationIssue,
  MutationPolicyMode,
  ProtectedRange,
  ProtectionResolver,
  RowGroup,
  SheetVisibility,
  SortKey,
  Workbook,
  WorkbookSnapshot,
} from "./document.js";
import type {
  Notice,
  NoticeOptions,
  ProgressOptions,
  ProgressPresentation,
  ProgressTask,
} from "./notice.js";
import type { PictureRef, SheetPicture } from "./picture.js";
import type { PivotDefinition, PivotResultView, PivotSourceField } from "./pivot.js";
import type { Problem } from "./problem.js";
import type { CellRenderer, Theme } from "./render.js";
import type { SheetSlicer } from "./slicer.js";
import type { Store } from "./store.js";
import type {
  ApplyTransactionResult,
  ChangeEvent,
  GridTransaction,
  RemoteOperationOptions,
  TransactionResourceLimits,
} from "./transaction.js";
import type { GridViewState, ScrollPosition } from "./view-state.js";
import type { XlsxWorkbookWarning } from "./xlsx.js";

/** One side panel that `Grid.openPanel` shows on the grid's right edge. */
export interface GridPanel {
  /** Text in the panel header; it also names the panel for assistive technology. */
  title: string;
  /** Fill `body`, then return a function that releases what `render` set up. */
  render(body: HTMLElement): () => void;
  /**
   * Move keyboard focus into the panel when it opens. Default `true`. Use
   * `false` for a panel that opens on cell selection, so arrow keys keep moving
   * the cell cursor.
   */
  focus?: boolean;
  /** Drop what the panel can build again; `Grid.trimMemory` calls it on the open panel. */
  trimMemory?(): void;
}

/** Selection movement applied after a successful editor commit. */
export type CellEditorNavigation = "down" | "right" | "left" | "none";

/**
 * Excel's cell mode, which its status bar names. It is `ready` while no cell is
 * edited, `enter` when typing opened the cell editor (arrow keys commit),
 * `edit` after F2 or a double-click (arrow keys move the caret), and `point`
 * while an arrow key or the pointer has just picked a reference for a formula.
 * A custom editor is `edit`; a list rule's list is `ready`.
 */
export type CellMode = "ready" | "enter" | "edit" | "point";

/** Viewport-relative geometry of the cell currently owned by an editor. */
export interface CellEditorRect {
  /** Left edge of the cell in CSS pixels, from the grid's left edge. */
  readonly x: number;
  /** Top edge of the cell in CSS pixels, from the grid's top edge. */
  readonly y: number;
  /** Width of the cell in CSS pixels. */
  readonly width: number;
  /** Height of the cell in CSS pixels. */
  readonly height: number;
}

/** Immutable state and guarded completion callbacks for one mounted editor. */
export interface CellEditorContext {
  /** The grid that opened the editor. */
  readonly grid: Grid;
  /** Data address of the cell being edited. */
  readonly address: Readonly<CellAddress>;
  /** Position of the cell as displayed, after sorting and filtering. */
  readonly viewAddress: Readonly<CellAddress>;
  /** The cell's column, with its type and number format. */
  readonly column: Readonly<Column>;
  /** The cell's current value. */
  readonly value: CellScalar;
  /** The cell's current text as the user would edit it, such as a formula's source. */
  readonly text: string;
  /** The character that opened the editor by typing; `undefined` for F2 or a double-click. */
  readonly initialInput: string | undefined;
  /** Whether the editor should select its whole text when it opens. */
  readonly selectAll: boolean;
  /** Accessible name of the cell, for the editor's `aria-label`. */
  readonly label: string;
  /** Aborts when the edit ends, by commit, cancel or teardown. */
  readonly signal: AbortSignal;
  /** Ends the edit and writes `value` as if typed, then moves the selection by `navigation`. */
  commit(value: string, navigation?: CellEditorNavigation): void;
  /** Ends the edit without changing the cell. */
  cancel(): void;
}

/** Retained lifecycle returned by a custom editor's mount method. */
export interface CellEditorInstance {
  /** Called with a new context when the cell or grid changes while the editor is open. */
  update(context: CellEditorContext): void;
  /** Called when the cell moves on screen, for example on scroll or resize. */
  reposition(rect: CellEditorRect): void;
  /**
   * Called on Enter, Tab or focus loss to get the text to write. Return
   * `undefined` to cancel; a promise keeps the editor open until it settles.
   */
  commit(navigation: CellEditorNavigation): string | undefined | Promise<string | undefined>;
  /** Called on Escape or when the grid ends the edit without writing. */
  cancel(): void;
  /** Called last: remove listeners and DOM, since the editor's element is removed next. */
  destroy(): void;
}

/** The settings of the row selection column ({@link GridOptions.rowSelection}). */
export interface RowSelectionOptions {
  /**
   * What the select-all box checks while a filter or hidden rows leave rows
   * out of view: the rows in view (`"visible"`, the default, as Excel's
   * commands on a filtered list act on its visible rows) or every row (`"all"`).
   */
  selectAll?: "visible" | "all";
}

/** The settings of the built-in date and time picker ({@link GridOptions.datePicker}). */
export interface DatePickerOptions {
  /**
   * Shows the number of each week before its days; without it there are none.
   * - `"iso"`: ISO 8601. Weeks start on Monday, also in the calendar, and
   *   week 1 is the one with the year's first Thursday.
   * - `"locale"`: the way of the column's locale. Weeks start on its first day,
   *   and week 1 is the first with four days in the new year, or the one with
   *   January 1, whichever its region uses.
   */
  weekNumbers?: "iso" | "locale";
}

/** The rows the row selection column has checked, after a change (`row-selection-change`). */
export interface RowSelectionChange {
  readonly sheet: SheetId;
  /** Every checked row, as zero-based sheet rows, ascending. */
  readonly rows: readonly number[];
  /** The rows this change checked. */
  readonly added: readonly number[];
  /** The rows this change unchecked. */
  readonly removed: readonly number[];
}

/** Framework-neutral named editor definition registered through GridOptions.editors. */
export interface CellEditor {
  /** Builds the editor inside `host`, an element placed over the cell, and returns its lifecycle. */
  mount(host: HTMLElement, context: CellEditorContext): CellEditorInstance;
}

/**
 * How a clipboard action ended. Permission failures are OUTCOMES, not
 * exceptions: the returned promise never rejects.
 * - `"done"` — the action completed.
 * - `"unsupported"` — the Clipboard API (or the needed method) is absent,
 *   e.g. a non-secure context or Firefox `readText`.
 * - `"blocked"` — the browser rejected the request, typically a permissions
 *   policy or missing user activation.
 * - `"empty"` — nothing to act on (no focused selection, empty clipboard, or
 *   a read-only grid on paste), or the action stopped without a change to the
 *   grid because a newer action of the same kind (copy or cut, paste) started
 *   or the grid was destroyed first.
 * - `"rejected"` — the grid refused the paste's change, so nothing was
 *   pasted: a protected range, your app's paste check, a document limit, or a
 *   clipboard with more rows, columns, cells or text than a paste may have.
 *   The grid says why, beside the `mutation-rejected` event for a change.
 */
export type ClipboardOutcome = "done" | "unsupported" | "blocked" | "empty" | "rejected";

/**
 * What Paste Special pastes, as Excel's Paste choices (`Range.PasteSpecial`'s
 * `XlPasteType`): everything, only formulas or values, only formats, only
 * notes, only data validation, everything using the source theme (the same
 * as everything here), everything but borders, only column widths,
 * formulas or values with their number formats, or everything with the
 * target's conditional formats kept beside the copied ones.
 */
export type PasteSpecialKind =
  | "all"
  | "formulas"
  | "values"
  | "formats"
  | "comments"
  | "validation"
  | "allUsingSourceTheme"
  | "allExceptBorders"
  | "columnWidths"
  | "formulasAndNumberFormats"
  | "valuesAndNumberFormats"
  | "allMergingConditionalFormats";

/** How Paste Special combines a copied number with the target cell's, as Excel's Operation. */
export type PasteSpecialOperation = "none" | "add" | "subtract" | "multiply" | "divide";

/**
 * Excel's Paste Special choices. Without options, Paste Special pastes as
 * Paste does.
 *
 * @example
 * ```ts
 * import type { Grid } from "@sheetwrite/core";
 *
 * // Add the copied numbers to the selected cells, leaving their formats.
 * export async function addCopiedNumbers(grid: Grid) {
 *   return grid.actions.pasteSpecial({ paste: "values", operation: "add" });
 * }
 * ```
 */
export interface PasteSpecialOptions {
  /** What to paste; `"all"` by default. */
  paste?: PasteSpecialKind;
  /** Combine copied numbers with the target cells' numbers; `"none"` by default. */
  operation?: PasteSpecialOperation;
  /** Leave a target cell as it is where the copied cell is blank. */
  skipBlanks?: boolean;
  /** Paste the copied rows as columns and the columns as rows. */
  transpose?: boolean;
  /** Paste Link: formulas that refer to the copied cells instead of their contents. */
  link?: boolean;
  /** Open Excel's Paste Special dialog (Ctrl+Alt+V) and paste what the user chooses there. */
  ask?: boolean;
}

/** Header semantics used by the retained canvas and accessibility mirror. */
export type GridPresentation = "spreadsheet" | "data-grid";

/** The commands the toolbar and context menu run; also exposed as `Grid.actions`. */
export interface GridActions {
  /** Open the version history panel. Requires the history add-on for this grid. */
  versionHistory(): void;
  /** Open the named-version form. Requires the history add-on for this grid. */
  saveVersion(): void;
  /** Add a dashboard sheet named `DashboardN` and show it, as Insert › New Dashboard does. */
  newDashboard(): void;
  /** Turn bold on or off for the selection, based on the focus cell. */
  toggleBold(): void;
  /** Turn italic on or off for the selection, based on the focus cell. */
  toggleItalic(): void;
  /** Turn underline on or off for the selection, based on the focus cell. */
  toggleUnderline(): void;
  /** Turn strikethrough on or off for the selection, based on the focus cell. */
  toggleStrikethrough(): void;
  /** Set the selection's horizontal text alignment. */
  setAlign(align: CellAlign): void;
  /** Set the selection's text color; null returns it to automatic (the theme color). */
  setTextColor(color: string | null): void;
  /**
   * Set the selection's solid fill, in place of any pattern or gradient fill;
   * null removes them all (Excel's "No Fill").
   */
  setFillColor(color: string | null): void;
  /** Add a thin border on every side of the selected cells, or remove it when the focus cell has one. */
  toggleBorder(): void;
  /**
   * Apply an Excel border preset to the selection. Edge presets (`top`,
   * `bottom`, `left`, `right`, `outside`, `thickOutside`) touch only the
   * selection's outer cells and keep each cell's other sides.
   */
  setBorders(preset: BorderPreset): void;
  /** Set the selection's font family; null returns it to the column/theme font. */
  setFontFamily(family: string | null): void;
  /** Set the selection's font size in CSS pixels; null returns it to the default. */
  setFontSize(size: number | null): void;
  /** Step the focus cell's font size to the next larger (1) or smaller (-1) standard size. */
  stepFontSize(direction: 1 | -1): void;
  /** Set the selection's vertical text alignment. */
  setVerticalAlign(align: CellVerticalAlign): void;
  /**
   * Move the selection's text one indent level in (1) or out (-1) from the
   * focus cell's level, as Excel's Increase Indent and Decrease Indent do.
   * Increase Indent keeps a right or distributed alignment and makes any
   * other one Left (Indent). Does nothing below level 0 or above 250.
   */
  stepIndent(direction: 1 | -1): void;
  /**
   * Set the selection's text orientation: an angle from -90 to 90 degrees, or
   * `"vertical"` for stacked letters; null returns it to horizontal text.
   */
  setTextRotation(rotation: CellTextRotation | null): void;
  /** Turn text wrapping on or off for the selection, based on the focus cell. */
  toggleWrap(): void;
  /** Set the selection's number format; null returns it to the column's format. */
  setNumberFormat(code: string | null): void;
  /** Show one more (1) or one fewer (-1) decimal place than the focus cell does. */
  stepDecimals(direction: 1 | -1): void;
  /**
   * Merge the selection and center its text, as one undoable step. Like
   * {@link GridActions.merge}, it applies before the call returns, or with
   * `ask: true` asks first when more than one cell holds a value.
   */
  mergeAndCenter(options?: { ask?: boolean }): void;
  /** Clear the selection's contents and formatting, as one undoable step. */
  clearAll(): void;
  /**
   * Put a `=SUM(...)` total in the focus cell. It sums the contiguous numbers
   * directly above it, or to its left when there are none above.
   */
  autoSum(): void;
  /**
   * Open the built-in find bar when it is enabled. The find bar is in its own
   * chunk: the first call loads it, and the bar shows when the chunk arrives.
   */
  find(): void;
  /**
   * Freeze rows above and columns left of the focus cell in view coordinates.
   * Does nothing without a selection; focusing A1 unfreezes both axes. Over
   * a split, it freezes at the split, as Excel does, and the split goes.
   */
  freezePanes(): void;
  /**
   * Excel's View › Split: split the window above and left of the active cell
   * into panes that scroll on their own, or remove the split. A cell in the
   * window's first row or column splits only the other way; the top-left
   * cell splits the window into four equal panes. Frozen panes give way. The
   * split is view state: saves write it, but it records no undo step. Its
   * command state is `split`.
   */
  toggleSplit(): void;
  /** Remove the selection's cell formatting, keeping the contents. */
  clearFormat(): void;
  /**
   * Merge the selected range into one cell, keeping only its upper-left
   * value; does nothing unless a range is selected. The merge applies before
   * the call returns, as Excel's `Range.Merge` does with
   * `DisplayAlerts = False`. With `ask: true`, as the toolbar, the ribbon and
   * the context menu pass, a range in which more than one cell holds a value
   * asks first, as Excel's Merge does: a dialog warns that only the
   * upper-left value stays, the merge happens after OK, and Cancel or Escape
   * leaves the cells as they were.
   */
  merge(options?: { ask?: boolean }): void;
  /** Split merged cells in the selection back into single cells. */
  unmerge(): void;
  /** Quick sort of the cells around the focus cell by its column (`Grid.sortBy`). */
  sort(ascending: boolean): void;
  /** Sort the displayed rows by the focus column without moving cells. */
  sortView(ascending: boolean): void;
  /**
   * Open Excel's modal Sort dialog (Data › Sort) for the selection or the
   * current region: sort levels, a header row, and a view-only option.
   */
  customSort(): void;
  /** Insert an empty row above the focus cell. */
  insertRowAbove(): void;
  /** Insert an empty row below the focus cell. */
  insertRowBelow(): void;
  /** Delete the focus cell's row. */
  deleteRow(): void;
  /** Insert an empty column left of the focus cell. */
  insertColumnLeft(): void;
  /** Insert an empty column right of the focus cell. */
  insertColumnRight(): void;
  /** Delete the focus cell's column. */
  deleteColumn(): void;
  /**
   * Move the selected rows up past the shown row above them, as one undo step.
   * Formulas follow the moved cells, as with Excel's Cut and Insert Cut Cells.
   * Nothing moves, and the grid says why, while the view is sorted, with
   * several ranges selected, or with hidden rows inside the selection.
   */
  moveRowUp(): void;
  /** Move the selected rows down past the shown row below them; see {@link GridActions.moveRowUp}. */
  moveRowDown(): void;
  /**
   * Move the selected columns past the shown column to their left on screen,
   * under the rules of {@link GridActions.moveRowUp}.
   */
  moveColumnLeft(): void;
  /** Move the selected columns past the shown column to their right on screen; see {@link GridActions.moveRowUp}. */
  moveColumnRight(): void;
  /**
   * Insert cells, rows or columns, as Ctrl++ does in Excel. With whole rows
   * selected, it inserts as many rows above them; with whole columns, as many
   * columns to their left. For any other range it inserts the entire rows
   * (`entire: "row"`) or columns (`entire: "column"`) of the range, or shifts
   * the cells from the range on right (`shift: "right"`) or down (`shift:
   * "down"`), with the references to them following, as Excel's Shift cells
   * does. An insert that would push cells that are not blank off the sheet does
   * nothing and says so. Without either, it inserts rows for a range at least
   * as wide as it is tall and columns for a taller one. The change applies
   * before the call returns. With `ask: true` and neither, as the Ctrl++ key
   * passes, Excel's Insert dialog asks first, starting on Shift cells down for
   * a wide range and Shift cells right for a tall one.
   */
  insertCells(options?: {
    entire?: "row" | "column";
    shift?: "right" | "down";
    ask?: boolean;
  }): void;
  /**
   * Delete cells, rows or columns, as Ctrl+- does in Excel. It deletes the
   * selected whole rows or columns, or, for any other range, its entire rows or
   * columns, or the range's cells with the cells right of it (`shift: "right"`)
   * or below it (`shift: "down"`) moving left or up over them; references to
   * deleted cells become `#REF!`. The choice without options is as
   * {@link GridActions.insertCells} makes it. The change applies before the
   * call returns; with `ask: true` and neither, as the Ctrl+- key passes,
   * Excel's Delete dialog asks first.
   */
  deleteCells(options?: {
    entire?: "row" | "column";
    shift?: "right" | "down";
    ask?: boolean;
  }): void;
  /**
   * Ctrl+1, Format Cells. With `format.style` or `format.border`, merge
   * `format.style` into the style of every selected cell and apply the
   * border preset `format.border`, as one undoable step that applies before
   * the call returns, as the dialog's OK does. Without them, open the Format
   * Cells dialog for the selection, with Number, Alignment, Font, Border and
   * Fill tabs, on `format.tab` (Number by default), showing the active cell's
   * format; OK applies what changed. The dialog's code loads the first time it
   * opens. Does nothing on a read-only grid.
   */
  formatCells(format?: {
    style?: Partial<CellStyle>;
    border?: BorderPreset;
    tab?: FormatCellsTab;
  }): void;
  /**
   * Open the Data Validation dialog for the selection (Data › Data Validation).
   * As in Excel, its Settings, Input Message and Error Alert tabs show the
   * active cell's rule. OK gives the selected cells the rule, or removes it
   * after Clear All, as one undoable step. When the selection holds several
   * kinds of rule, or cells with and without one, Excel's question comes first.
   * The dialog's code loads the first time it opens. Does nothing on a
   * read-only grid.
   */
  dataValidation(): void;
  /**
   * Open Excel's Create Table dialog (Insert › Table, Ctrl+T or Ctrl+L, and
   * Home › Format as Table). It starts on the selected range, or the current
   * region around the active cell, with "My table has headers" checked when
   * the first row looks like headers. OK makes the range a workbook table
   * named Table1, Table2 and so on, in `style` (one of Excel's built-in
   * names, `TableStyleMedium2` by default) with banded rows, as one undoable
   * step: header cells become the column names, merged cells in the range
   * are unmerged, and without headers a header row of Column1, Column2… is
   * inserted above the data. A range that overlaps another table is refused
   * with Excel's message. The dialog's code loads the first time it opens.
   * Does nothing on a read-only grid.
   */
  createTable(options?: { style?: string }): void;
  /** Hide the given zero-based rows, or the focus cell's row when none are given. */
  hideRows(rows?: readonly number[]): void;
  /** Show the given zero-based rows again, or every hidden row when none are given. */
  showRows(rows?: readonly number[]): void;
  /** Fit the focus cell's row height to its tallest content. */
  autoFitRows(): void;
  /** Hide the given columns, or the focus cell's column; the last visible column stays shown. */
  hideColumns(cols?: readonly number[]): void;
  /** Show the given columns again, or every hidden column when none are given. */
  showColumns(cols?: readonly number[]): void;
  /** Fit the given columns' widths to their content, or every column when none are given. */
  autoFitColumns(cols?: readonly number[]): void;
  /**
   * Remove the filter on the given column, or on the focus cell's column: the
   * column of the table at the focus cell, else of the sheet's AutoFilter.
   */
  clearFilter(col?: number): void;
  /**
   * Turn the AutoFilter on or off, as Data › Filter (Ctrl+Shift+L) does. In a
   * table it turns the table's own AutoFilter on or off. Elsewhere it turns
   * off when the sheet has one; else it turns on for the selected range or
   * the current region around the focus cell, whose first row becomes the
   * header.
   */
  toggleAutoFilter(): void;
  /**
   * Data › Clear: remove every column filter of the table at the focus cell,
   * else of the sheet; the filter buttons stay.
   */
  clearFilters(): void;
  /**
   * Data › Reapply: filter the table at the focus cell, else the sheet, again,
   * after edits changed which rows match.
   */
  reapplyFilter(): void;
  /**
   * Filter the focus cell's column to the focus cell's value. This is Excel's
   * "Filter by Selected Cell's Value"; it turns the AutoFilter on first if
   * needed.
   */
  filterBySelection(): void;
  /**
   * Copy the focused rectangle to the system clipboard, or the selected
   * picture as a PNG image. Never rejects.
   */
  copy(): Promise<ClipboardOutcome>;
  /**
   * Copy the focused rectangle and mark it with a moving border; the next
   * paste moves its cells, as in Excel. Esc or another edit ends the cut.
   * With a picture selected, copy the picture and remove it. Never rejects.
   */
  cut(): Promise<ClipboardOutcome>;
  /**
   * Paste at the focus cell. An image on the clipboard, with no cells
   * copied beside it, becomes a picture there. Never rejects.
   */
  paste(): Promise<ClipboardOutcome>;
  /**
   * Insert › Pictures: open the browser's file picker and insert each chosen
   * image as a picture at the active cell, as `insertPicture` does. Call it
   * from a click or key handler, which the picker needs. Does nothing on a
   * read-only grid.
   */
  insertPictures(): void;
  /** Paste keeping only resolved values — no formulas, no styles (Ctrl+Shift+V). Never rejects. */
  pasteValues(): Promise<ClipboardOutcome>;
  /**
   * Open Excel's Paste Special for the copied cells. It can paste parts of the
   * copied cells, combine their numbers with the target's, skip blanks,
   * transpose or link. With `{ ask: true }` the Paste Special dialog chooses
   * first (Ctrl+Alt+V). Not available while a cut waits, as in Excel. Never
   * rejects.
   */
  pasteSpecial(options?: PasteSpecialOptions): Promise<ClipboardOutcome>;
  /**
   * Paste into visible rows only. As in Excel, a pasted block writes into
   * consecutive sheet rows, the rows a filter or Hide Rows hides included.
   * When the last change is such a paste, this pastes the same cells again on
   * the shown rows only, as one undo step; otherwise it does nothing. See
   * {@link Grid.canPasteVisibleRows}.
   */
  pasteVisibleRows(): void;
  /** Clear the selected cells' contents, keeping their formatting; does nothing when read-only. */
  clearContents(): void;
  /**
   * Download the active sheet as CSV. Resolves when the download starts and never
   * rejects; a failure emits `export-error`.
   */
  downloadCsv(filename?: string): Promise<void>;
  /**
   * Download the active sheet as XLSX. Resolves when the download starts and never
   * rejects; a failure emits `export-error`.
   */
  exportXlsx(filename?: string): Promise<void>;
  /** Pick an XLSX file and replace the open document. */
  importXlsx(): Promise<void>;
  /**
   * Pick a CSV, TSV or text file, check a preview of it, and replace the open
   * document. Resolves without a change when the user cancels.
   */
  importCsv(): Promise<void>;
  /**
   * Open the note editor on the focus cell, with its note or empty for a new
   * one. Ctrl or Cmd+Enter and leaving the editor save; Escape cancels. Does
   * nothing on a read-only grid.
   */
  editNote(): void;
  /**
   * Excel's Insert Function (Shift+F3): ask for a function, then for its
   * arguments in a side panel, where a click on cells fills the argument in
   * use. In a call it goes straight to that call's arguments. Does nothing on
   * a read-only grid.
   */
  insertFunction(): void;
  /**
   * Remove the focus cell's note as one undoable step. Does nothing when it has
   * none. Does nothing on a read-only grid.
   */
  deleteNote(): void;
  /**
   * Excel's Previous Note: select the note before the active cell, in sheet
   * order and then by rows, wrapping from the first note to the last, and
   * open its editor; a read-only grid shows the note. Hidden sheets are
   * skipped. Does nothing in a workbook without notes.
   */
  previousNote(): void;
  /** Excel's Next Note: as {@link GridActions.previousNote}, forwards. */
  nextNote(): void;
  /**
   * Excel's Show/Hide Note: keep the focus cell's note on screen beside its
   * cell, or stop keeping it there, as one undoable step. The note's
   * `visible` is saved in the workbook and in XLSX, as Excel saves it. Does
   * nothing on a cell without a note or on a read-only grid. Its command
   * state is `showHideNote`.
   */
  showHideNote(): void;
  /**
   * Excel's Show All Notes: show every note beside its cell, on every sheet,
   * or only the notes shown with {@link GridActions.showHideNote}. Like
   * Excel's, it is a display setting until the page closes, not saved in the
   * workbook. Its command state is `showAllNotes`.
   */
  showAllNotes(): void;
  /**
   * Excel's Page Layout › Sheet Right-to-Left: show the active sheet right
   * to left, column A at the right edge, or back left to right. Like the
   * sheet's zoom, it is view state saved with the sheet (`Sheet.rightToLeft`)
   * and takes no undo step. Its command state is `sheetRightToLeft`.
   */
  sheetRightToLeft(): void;
  /**
   * Open a list of the column's entries under the focus cell, as Alt+Down does.
   * This is Excel's Pick From Drop-down List: the text entries of the column
   * above and below the cell, sorted. Does nothing when there are none, or on a
   * read-only grid.
   */
  pickFromList(): void;
  /**
   * Open the field list of the pivot table whose output holds the focus cell.
   * Does nothing when the focus cell is outside every pivot. Does nothing on a
   * read-only grid.
   */
  showPivotFields(): void;
  /** Undo the last change made through this grid. */
  undo(): void;
  /** Redo the last undone change. */
  redo(): void;
}

/** Built-in action names accepted by custom toolbar items. */
export type ToolbarActionName =
  | "bold"
  | "italic"
  | "underline"
  | "strikethrough"
  | "alignLeft"
  | "alignCenter"
  | "alignRight"
  | "alignTop"
  | "alignMiddle"
  | "alignBottom"
  | "wrap"
  | "textColor"
  | "fillColor"
  | "border"
  | "clearFormat"
  | "merge"
  | "unmerge"
  | "sortAsc"
  | "sortDesc"
  | "filter"
  | "downloadCsv"
  | "exportXlsx"
  | "importXlsx"
  | "importCsv"
  | "versionHistory"
  | "saveVersion"
  | "newDashboard"
  | "showHideNote"
  | "showAllNotes"
  | "sheetRightToLeft"
  | "split"
  | "undo"
  | "redo"
  | "separator";

/** Built-in command names accepted by state queries and change events. */
export type GridCommandName = Exclude<ToolbarActionName, "separator">;

/** Observable availability and selection-derived activity for one command. */
export interface GridCommandState {
  /** `true` when the command cannot run now, for example on a read-only grid. */
  readonly disabled: boolean;
  /** For toggles: `active` when the whole selection has it, `mixed` when part does. */
  readonly activity: "inactive" | "active" | "mixed";
}

/** Complete command-state snapshot emitted whenever availability or activity can change. */
export interface GridCommandStateChangeEvent {
  /** The state of every built-in command, by name. */
  readonly states: Readonly<Record<GridCommandName, GridCommandState>>;
}

/**
 * Totals over the selected cells the user can see, like Excel's status bar.
 * Rows a filter hides are left out. Overlapping ranges count once per range,
 * as in Excel.
 */
export interface SelectionSummary {
  /** Cells that hold any value, including text and errors. */
  readonly count: number;
  /** Cells that hold a number (dates are numbers too). */
  readonly numericCount: number;
  /**
   * Cells that hold an error value, such as `#DIV/0!` from a formula or a
   * typed `#N/A`. While any is selected, Excel's status bar shows only the
   * counts, with no Sum, Average, Min or Max.
   */
  readonly errorCount: number;
  readonly sum: number;
  /** Mean of the numeric cells; null when there are none. */
  readonly average: number | null;
  readonly min: number | null;
  readonly max: number | null;
}

/** Excel border presets accepted by {@link GridActions.setBorders}. */
export type BorderPreset =
  | "all"
  | "outside"
  | "thickOutside"
  | "top"
  | "bottom"
  | "left"
  | "right"
  | "none";

/** A tab of the Format Cells dialog. */
export type FormatCellsTab = "number" | "alignment" | "font" | "border" | "fill";

/** Text, DOM node, or node factory used as toolbar icon content. */
export type ToolbarIcon = string | Node | (() => Node);

/**
 * Per-glyph icon overrides, keyed by the names on the command icon sheet
 * (`ICON_NAMES`). One override applies wherever the glyph shows: the flat
 * toolbar, the ribbon and ribbon menus, the context menu, the sheet tab menu
 * and Unhide button, and the AutoFilter dropdown. Strings render
 * as plain text; DOM nodes and node factories support SVG or HTML icons. To
 * replace every glyph at once, set the `--sheetwrite-icon-sheet` CSS property
 * to a sheet drawn on the layout in `@sheetwrite/core/icons.json`.
 * The AutoFilter header buttons draw `filterArrow` and `filterActive` from the
 * sheet itself, so only a replacement sheet changes them.
 */
export type IconOverrides = Partial<Record<IconName, ToolbarIcon>>;

/**
 * Built-in, separator, or custom callback item in the grid toolbar. A built-in
 * `action` renders the same command, glyph and state as the ribbon.
 */
export interface ToolbarItem {
  /** Built-in action to bind (or "separator"). Omit when supplying `onClick`. */
  action?: ToolbarActionName;
  /** Custom click handler; receives the grid handle. Overrides `action`. */
  onClick?: (grid: Grid) => void;
  /**
   * Button icon/content. Strings render as plain text; pass a DOM `Node` or a
   * factory returning one for SVG/HTML icons without using `innerHTML`.
   */
  icon?: ToolbarIcon;
  /** Accessible name and tooltip; replaces the built-in command's label. */
  title?: string;
}

/** Layout of the Excel-style ribbon. `auto` chooses compact below the configured width. */
export type RibbonMode = "full" | "compact" | "auto";

/** Initial layout settings for the built-in or composable ribbon. */
export interface RibbonConfig {
  /** Initial layout (default `full`). The ribbon's layout button changes it at run time. */
  mode?: RibbonMode;
  /** Width in CSS pixels below which `auto` uses compact (default 768). */
  compactWidth?: number;
}

/**
 * The `GridConfig` switches that choose built-in commands. They apply to every
 * renderer of the command model: the toolbar, the full ribbon and the compact
 * ribbon. Each defaults to true, except `export` and `keyboardSettings`, which
 * your app turns on.
 */
export type CommandFlags = Pick<
  GridConfig,
  | "undo"
  | "bold"
  | "italic"
  | "align"
  | "textColor"
  | "fillColor"
  | "border"
  | "clearFormat"
  | "merge"
  | "sort"
  | "export"
  | "keyboardSettings"
>;

/** Built-in action names accepted by custom context-menu rows. */
export type ContextMenuActionName =
  | "cut"
  | "copy"
  | "paste"
  | "pasteValues"
  | "pasteFormulas"
  | "pasteFormatting"
  | "pasteTranspose"
  | "pasteLink"
  | "pasteVisibleRows"
  | "pasteSpecial"
  | "clearContents"
  | "merge"
  | "unmerge"
  | "insertRowAbove"
  | "insertRowBelow"
  | "deleteRow"
  | "insertColumnLeft"
  | "insertColumnRight"
  | "deleteColumn"
  | "moveRowUp"
  | "moveRowDown"
  | "moveColumnLeft"
  | "moveColumnRight"
  | "hideRow"
  | "showAllRows"
  | "autoFitRow"
  | "hideColumn"
  | "showAllColumns"
  | "autoFitColumn"
  | "clearFilter"
  | "filterBySelection"
  | "reapplyFilter"
  | "sortAscending"
  | "sortDescending"
  | "sortViewAscending"
  | "sortViewDescending"
  | "downloadCsv"
  | "exportXlsx"
  | "editNote"
  | "deleteNote"
  | "showHideNote"
  | "pivotFields"
  | "insertCells"
  | "deleteCells"
  | "formatCells"
  | "pickFromList"
  | "separator";

/** Cell and viewport coordinates resolved for one bundled context-menu opening. */
export interface ContextMenuContext {
  /** Right-clicked cell, or null when the pointer is outside the cell body. */
  readonly cell: CellAddress | null;
  /** Pointer position in CSS pixels from the viewport's left edge. */
  readonly clientX: number;
  /** Pointer position in CSS pixels from the viewport's top edge. */
  readonly clientY: number;
}

/**
 * A compact modified key combination or a key object. Modifiers may appear in
 * any order before the final key, for example "Mod+Shift+K" or "Ctrl+Alt+Delete".
 * `Mod`/`mod` means Command on macOS and Control elsewhere; Ctrl and Meta are literal.
 * The parser rejects unknown/repeated modifiers and missing keys.
 */
export type KeyShortcut =
  | `${"Mod" | "Ctrl" | "Meta" | "Alt" | "Shift"}+${string}`
  | {
      key: string;
      mod?: boolean;
      ctrl?: boolean;
      meta?: boolean;
      shift?: boolean;
      alt?: boolean;
    };

/** Built-in actions that can be rebound without replacing navigation. */
export type KeyboardAction =
  | "copy"
  | "cut"
  | "paste"
  | "pasteValues"
  | "pasteSpecial"
  | "undo"
  | "redo"
  | "find"
  | "replace"
  | "clearContents"
  | "editNote"
  | "insertFunction"
  | "bold"
  | "italic"
  | "underline"
  | "strikethrough"
  | "insertDate"
  | "insertTime"
  | "selectAll"
  | "fillDown"
  | "fillRight"
  | "nextSheet"
  | "previousSheet"
  | "insertSheet"
  | "toggleFilter"
  | "formatGeneral"
  | "formatNumber"
  | "formatTime"
  | "formatDate"
  | "formatCurrency"
  | "formatPercent"
  | "formatScientific"
  | "hideRows"
  | "unhideRows"
  | "hideColumns"
  | "unhideColumns"
  | "moveRowUp"
  | "moveRowDown"
  | "moveColumnLeft"
  | "moveColumnRight"
  | "insertCells"
  | "deleteCells"
  | "formatCells"
  | "createTable";

/** Overrides replace all default keys for an action; null disables that action's keys. */
export interface KeyboardOptions {
  /** Shortcut overrides by action name; actions you leave out keep their default keys. */
  bindings?: Partial<Record<KeyboardAction, KeyShortcut | readonly KeyShortcut[] | null>>;
}

/**
 * The user's key bindings: the actions whose keys differ from Excel's
 * defaults, as `KeyboardOptions.bindings` takes them. `null` means the user
 * removed every key of that action.
 */
export type KeyBindings = NonNullable<KeyboardOptions["bindings"]>;

/**
 * The Keyboard shortcuts dialog, where the user rebinds the built-in actions.
 * Shortcuts are a user preference, not part of the workbook: the grid emits
 * `key-bindings-change` after each change, and your app stores the bindings
 * and passes them back through `config.keyboard.bindings`.
 *
 * @example
 * ```ts
 * import type { GridConfig } from "@sheetwrite/core";
 *
 * const config: GridConfig = { keyboardSettings: { locked: ["copy", "paste"] } };
 * ```
 */
export interface KeyboardSettingsOptions {
  /** Actions the dialog shows read-only. A swap or a replace never changes them either. */
  locked?: readonly KeyboardAction[];
}

/**
 * Built-in, separator, or custom callback row in the right-click menu.
 *
 * @example
 * ```ts
 * import type { ContextMenuItem, GridConfig } from "@sheetwrite/core";
 *
 * const total: ContextMenuItem = {
 *   id: "total",
 *   label: "Show total",
 *   onClick(grid) { window.alert(String(grid.aggregate(0, "sum"))); },
 * };
 * const config: GridConfig = { contextMenu: [total, { action: "separator" }, { action: "copy" }] };
 * ```
 * @see ContextMenuItems
 * @see GridConfig.contextMenu
 */
export interface ContextMenuItem {
  /** Stable identifier you choose, exposed as `data-context-menu-item`. */
  id?: string;
  /** Built-in action to bind (or "separator"). Omit when supplying `onClick`. */
  action?: ContextMenuActionName;
  /** Custom click handler; receives the grid and the right-clicked cell (null if none). */
  onClick?: (grid: Grid, cell: CellAddress | null) => void;
  /** Menu row text. Defaults per action. */
  label?: string;
  /**
   * A bound action name or a custom key combination. An explicit combination
   * registers `onClick` as a keyboard command; action names only reference the
   * existing built-in binding. Both forms display platform-aware labels.
   * For example, `shortcut: "copy"` follows the configured Copy binding, while
   * `shortcut: "Mod+Shift+K"` binds this item's `onClick` callback.
   * See {@link KeyboardOptions} for built-in action overrides.
   */
  shortcut?: KeyboardAction | KeyShortcut;
  /** Static or request-aware visibility. Hidden separators are normalized. */
  visible?: boolean | ((context: ContextMenuContext) => boolean);
  /** Static or context-aware disabled state. */
  disabled?: boolean | ((context: ContextMenuContext) => boolean);
  /**
   * Show the row as an option that is on or off, as Excel's Subtotal "Field"
   * and Summarize Values By rows: a check mark when on, and the menu item
   * checkbox role for assistive technology.
   */
  checked?: boolean | ((context: ContextMenuContext) => boolean);
  /** Glyph shown before the label. Built-in actions have one by default; `config.icons` overrides apply. */
  icon?: IconName;
  /** Rows of a submenu. The row opens it on click, hover or the Right Arrow key and runs nothing itself. */
  items?: readonly ContextMenuItem[];
  /**
   * Show `items` as a row of icon buttons instead of a submenu. The buttons sit
   * inside this row, labelled by their tooltips, as Excel's "Paste Options:"
   * row. The Left and Right Arrow keys move between the buttons.
   */
  inline?: boolean;
}

/** Static rows or a context-aware factory evaluated each time the menu opens. */
export type ContextMenuItems =
  | readonly ContextMenuItem[]
  | ((context: ContextMenuContext) => readonly ContextMenuItem[]);

/**
 * Which built-in toolbar, ribbon and commands the grid shows. When `config` is set, the
 * built-in toolbar is shown; control flags default to `true` except the opt-in `export` and
 * `keyboardSettings` flags.
 *
 * @example
 * ```ts
 * import type { GridConfig } from "@sheetwrite/core";
 *
 * const config: GridConfig = {
 *   toolbar: true,
 *   contextMenu: [{ action: "copy" }, { action: "paste" }],
 *   keyboard(event, grid) {
 *     if (event.altKey && event.key === "b") {
 *       grid.actions.toggleBold();
 *       return true;
 *     }
 *     return false;
 *   },
 * };
 * ```
 * @see Grid.setConfig
 * @see ContextMenuItem
 */
export interface GridConfig {
  /**
   * Show the built-in toolbar (true), hide it (false), or supply a custom item
   * list. The toolbar shows the ribbon's commands on one row, with the rest in
   * a "More commands" menu.
   */
  toolbar?: boolean | ToolbarItem[];
  /** Show Bold, and Underline and Strikethrough with Italic (default true). See {@link CommandFlags}. */
  bold?: boolean;
  /** Show Italic, and Underline and Strikethrough with Bold (default true). */
  italic?: boolean;
  /** Show the horizontal and vertical alignment, indent and Orientation commands (default true). */
  align?: boolean;
  /** Show the Font Color command (default true). */
  textColor?: boolean;
  /** Show the Fill Color command (default true). */
  fillColor?: boolean;
  /** Show the Borders command (default true). */
  border?: boolean;
  /** Show the Clear command, which holds Clear Formats (default true). */
  clearFormat?: boolean;
  /** Show the Merge & Center command, which holds Merge and Unmerge (default true). */
  merge?: boolean;
  /** Show Sort & Filter and the sort commands (default true). */
  sort?: boolean;
  /** Show the Export CSV and Export XLSX commands (default false). */
  export?: boolean;
  /**
   * Replace the built-in toolbar with an Excel-style ribbon (Home, Insert,
   * Data and View tabs). Pass an object to choose its initial full, compact
   * or automatic layout. A custom `toolbar` item list still renders the
   * toolbar instead.
   */
  ribbon?: boolean | RibbonConfig;
  /** Replace built-in command icons by glyph name, in the toolbar, ribbon, ribbon menus, context menu and sheet tab menu. See {@link IconOverrides}. */
  icons?: IconOverrides;
  /** Built-in menu, disabled menu, static rows, or a request-aware row factory. */
  contextMenu?: boolean | ContextMenuItems;
  /** Show Undo and Redo (default true). */
  undo?: boolean;
  /** Built-in Ctrl+F find widget: enabled (true, default) or disabled (false). */
  find?: boolean;
  /**
   * Complete typed text from the column's entries (default true). This is
   * Excel's AutoComplete for cell values: typing a text entry completes it from
   * the entries above and below in the column. `false` turns it off, as Excel's
   * "Enable AutoComplete for cell values" does.
   */
  autoComplete?: boolean;
  /**
   * Generate GetPivotData (default true): pointing at one PivotTable value
   * while entering a formula inserts `GETPIVOTDATA(...)` for it instead of
   * its cell reference, as Excel does. `false` inserts the plain reference,
   * as Excel's "Use GetPivotData functions for PivotTable references" off does.
   */
  generateGetPivotData?: boolean;
  /** How a paste treats the cells it lands on. */
  paste?: {
    /**
     * Keep the data validation rules of the cells a paste covers (default
     * false). Excel's paste, the default, gives them the copied cells' rules
     * and lands every value unchecked. With `true`, the cells keep their
     * rules, a value a `reject` rule refuses is not pasted, a value a `warn`
     * rule refuses lands, and the status bar names both kinds of cell with a
     * "Select them" button.
     */
    keepValidation?: boolean;
  };
  /** Bottom sheet-tab bar for multi-sheet workbooks (default true). */
  tabs?: boolean;
  /** The bars on the headers that a user drags to freeze rows and columns (default true). */
  freezeBars?: boolean;
  /**
   * Built-in keyboard handling. `true` (default) keeps Excel's default
   * bindings. An object replaces individual action bindings; omitted actions
   * keep their defaults, and `null` disables an action's keys.
   * For example: `{ bindings: { copy: { key: "c", mod: true, shift: true } } }`.
   * Menu hints and toolbar titles use these same bindings. `false` disables
   * all built-in keys. A function intercepts each keydown before the defaults;
   * return true to consume it, false to let the built-in handler continue.
   */
  keyboard?: boolean | KeyboardOptions | ((e: KeyboardEvent, grid: Grid) => boolean);
  /**
   * Let the user change the built-in keys in a Keyboard shortcuts dialog
   * (default false). It opens from File › Options in the ribbon, from Shortcuts
   * in the compact ribbon's tab row, and from `grid.openKeyboardSettings()`. Pass an
   * object to lock some actions. See {@link KeyboardSettingsOptions}.
   */
  keyboardSettings?: boolean | KeyboardSettingsOptions;
  /**
   * The user's custom lists, each its entries in order, as Excel keeps them
   * in File › Options › Advanced › Edit Custom Lists. AutoFill continues an
   * entry of any of them, and the Sort dialog's Order › Custom List… offers
   * them after Excel's built-in day and month lists. Lists the user adds,
   * edits or deletes in that dialog arrive in a `custom-lists-change` event;
   * store them and pass them back here.
   */
  customLists?: readonly (readonly string[])[];
}

/** Per-grid add-on settings, keyed by add-on name. */
export type SheetwriteAddonSettings = Readonly<Record<string, unknown>>;

/**
 * Workbook, data, rendering, policy, and built-in UI options used to create a Grid.
 *
 * @example
 * ```ts
 * import type { GridOptions } from "@sheetwrite/core";
 *
 * const options: GridOptions = {
 *   workbook: { activeSheet: "sheet1", sheets: [
 *     { id: "sheet1", name: "Sheet 1", rowCount: 1,
 *       columns: [{ key: "name", header: "Name", width: 120 }] },
 *   ] },
 *   data: { rowCount: 1, columns: { name: ["Ada"] } },
 *   config: { toolbar: true, contextMenu: true, keyboard: true },
 * };
 * ```
 * @see createGrid
 * @see GridConfig
 */
export interface GridOptions extends GridSettings {
  /**
   * The workbook to show: its schema, or a store, such as the one `openCsv`
   * returns. The grid makes its own store for a schema, which it adopts and
   * updates. A store stays yours: `data` and `datasourceStorage` don't apply,
   * and you call its `dispose()` after the grid's `destroy()`.
   */
  workbook: Workbook | Store;
  /** Eager column-major values loaded into `workbook.activeSheet`; use instead of `datasource`. */
  data?: ColumnarData;
}

/** What {@link createGrid} loads before the grid: the engine and the page's add-ons. */
export interface GridEngineOptions {
  /** WASM location or bytes for bundlers that miss the asset, or the whole engine compiled. */
  source?: EngineSource;
  /** Engine families to load before the grid shows, or `"all"`; the others load when needed. */
  preload?: EngineOptions["preload"];
  /**
   * Add-ons to install, in this order. They are installed once per page: a
   * name that is installed already is kept.
   */
  addons?: readonly SheetwriteAddon[];
}

/** How {@link createGrid} starts, beside what the grid shows. */
export interface GridStartOptions {
  /** The engine and add-ons of the page. Only the first grid of a page starts them. */
  engine?: GridEngineOptions;
  /**
   * Gives up the start, for example when the component goes away while the
   * engine loads. The promise then rejects with the signal's reason, and the
   * element is as it was. Without effect once the grid is there.
   */
  signal?: AbortSignal;
}

/**
 * Everything {@link createGrid} takes: a workbook with its data, or a saved
 * document as `snapshot`, never both.
 */
export type CreateGridOptions = GridStartOptions &
  (
    | (GridOptions & { snapshot?: undefined; snapshotResourceLimits?: undefined })
    | (GridSettings & {
        /**
         * A saved `WorkbookSnapshot`, as `Grid.exportSnapshot` or
         * `fromXlsxWorkbook` returns it. It is checked first: a broken one
         * rejects with a `PersistenceError` whose code is `invalid-snapshot`.
         */
        snapshot: object;
        /** Overrides the limits for reading this snapshot. */
        snapshotResourceLimits?: Partial<SnapshotResourceLimits>;
        workbook?: undefined;
        data?: undefined;
      })
  );

/** The settings of a grid, whatever it shows. */
export interface GridSettings {
  /** Lazy row provider requested for visible windows; use instead of eager `data`. */
  datasource?: DataSource;
  /** Allocation and cache policy for datasource-backed cell storage. */
  datasourceStorage?: DataSourceStorageOptions;
  /** Paint backend; defaults to main-thread `canvas` and falls back there if a worker fails. */
  renderer?: "canvas" | "worker";
  /**
   * Where work shows its progress (see {@link Grid.progress}):
   * `"statusBar"` (the default) in the spreadsheet shell's status bar, as
   * Excel shows it; `"prominent"` in a pill under the column headers. A grid
   * without a status bar always uses the pill.
   */
  progress?: ProgressPresentation;
  /**
   * URL of the worker renderer module (`renderer: "worker"`), as served to the
   * BROWSER. Usually not needed: by default the grid creates its worker as
   * `new Worker(new URL("./worker.js", import.meta.url))`, which bundlers such
   * as Vite build together with the worker's imports. Pass a URL when there
   * is no bundler, or when yours copies the file instead of building it, for
   * example a copy of `@sheetwrite/core/dist/` in your public assets (see
   * `/docs/features/worker-rendering/`). A bare specifier like
   * `new URL("@sheetwrite/core/worker", import.meta.url)` is NOT reliable: the
   * platform `Worker` constructor does not consult package exports. If the
   * worker can't be constructed or fails to load, the grid falls back to the
   * main-thread canvas renderer and emits `renderer-fallback` once.
   */
  workerUrl?: string | URL;
  /**
   * Header presentation. Spreadsheet mode (default) paints positional A/B/C
   * labels; data-grid mode paints each column's semantic `header`. Cell
   * addressing, row indices, clipboard values, formulas, and exports are
   * unchanged in both modes.
   */
  presentation?: GridPresentation;
  /** Overrides merged over the default theme and the element's CSS custom properties. */
  theme?: Partial<Theme>;
  /** Disables mutating interactions while preserving navigation and selection. */
  readOnly?: boolean;
  /**
   * What following a link does, by Ctrl+click (Cmd+click on macOS), a tap, the
   * cell menu's Open Hyperlink or `activateHyperlink`. Each emits
   * `hyperlink-activate` first; a listener that calls `preventDefault()` keeps
   * the grid from following it. `open` (default) opens a safe external target
   * (`http:`, `https:` or `mailto:`) in a new tab with `noopener,noreferrer` and goes to
   * an internal target, as Excel does. `internal-navigation` goes to internal
   * targets only; `event-only` only emits the event; `disabled` rejects every
   * activation.
   */
  hyperlinkActivation?: "open" | "event-only" | "internal-navigation" | "disabled";
  /**
   * Your check for local edits to protected ranges. Servers must independently authorize
   * every submitted operation; this resolver is not an authentication boundary.
   */
  protectionResolver?: ProtectionResolver;
  /** Atomic rejects the transaction; partial skips denied operation objects. */
  mutationPolicy?: MutationPolicyMode;
  /** Overrides inclusive operation-count and encoded-byte ceilings for every atomic mutation. */
  transactionResourceLimits?: Partial<TransactionResourceLimits>;
  /** Custom cell renderers registered up front; also see `Grid.defineCellRenderer`. */
  renderers?: Record<string, CellRenderer>;
  /** Named custom editors resolved from each column's `editor` field. */
  editors?: Record<string, CellEditor>;
  /**
   * A checkbox column at the start of the row header for picking rows (off
   * by default), with a select-all box in the corner. A right-click or long
   * press on that box offers to select the visible rows or every row. The
   * picked rows are sheet rows, so sorting, filtering and hiding keep them;
   * read them with `getSelectedRows` and the `row-selection-change` event.
   */
  rowSelection?: boolean | RowSelectionOptions;
  /**
   * The date and time picker of cells formatted as a date or time (default
   * true). It opens under the cell editor on F2, a double-click or a tap,
   * and on Alt+Down while typing; typed entry works as without it. `false`
   * turns it off; {@link DatePickerOptions} add week numbers to it; a
   * {@link CellEditor} edits those cells in its place. A column's own
   * `editor`, a formula and a list rule keep their edit.
   */
  datePicker?: boolean | DatePickerOptions | CellEditor;
  /**
   * Extra row and visible-column positions painted on each viewport edge.
   * Defaults to 6; use 0 to disable the buffer.
   */
  overscan?: number;
  /**
   * Render at least this many columns, adding empty columns past the data. A
   * spreadsheet also adds empty columns to fill the element's width; a data grid
   * adds them only through this option.
   */
  minColumns?: number;
  /** Built-in UI controls; providing an object enables the toolbar unless `toolbar` is false. */
  config?: GridConfig;
  /**
   * Settings for add-ons installed by `initSheetwrite({ addons })`, keyed by
   * add-on name. A name that was not installed rejects.
   */
  addons?: SheetwriteAddonSettings;
}

/** Case, whole-cell, Look in, sheet, and column constraints for grid search. */
export interface SearchOptions {
  /** Case-sensitive match (default false). */
  matchCase?: boolean;
  /** Match only when the whole cell text equals the query (default false: substring). */
  wholeCell?: boolean;
  /**
   * What a cell is searched by, as Excel's "Look in" sets. It is a formula
   * cell's formula text (`"formulas"`, the default) or its result (`"values"`),
   * or the cell's note (`"notes"`). Replace rewrites formula text only when
   * looking in formulas, and note text when looking in notes.
   */
  lookIn?: "formulas" | "values" | "notes";
  /**
   * Where to search, as Excel's "Within" sets. It is the sheet (`"sheet"`, the
   * default) or every visible sheet in tab order (`"workbook"`). A workbook
   * search ignores `sheet` and the selection.
   */
  within?: "sheet" | "workbook";
  /**
   * The order of matches, as in Excel's "Search": across each row (`"rows"`,
   * the default) or down each column (`"columns"`).
   */
  searchBy?: "rows" | "columns";
  /** Restrict to a sheet (defaults to the active sheet). */
  sheet?: SheetId;
  /** Restrict to these column indices (defaults to all columns). */
  columns?: number[];
}

/** Ordered matches and active index produced by a grid search. */
export interface SearchResult {
  /** Query string retained for navigation and subsequent replacement. */
  query: string;
  /** Matching cells in search order; a workbook search lists sheets in tab order. */
  matches: CellAddress[];
  /** Index of the active match within `matches`, or -1 when there are none. */
  active: number;
}

/** Replacement count and refreshed search state returned by replace-all. */
export interface ReplaceResult {
  /** How many cells were rewritten. */
  replaced: number;
  /** Search state after the replacement (matches re-scanned against the new data). */
  result: SearchResult;
}

/** One change `replaceAll` would make, as `previewReplaceAll` lists it. */
export interface ReplaceChange {
  /** The cell, or the cell the note belongs to. */
  addr: CellAddress;
  /** What is rewritten: a formula's text, a value, or a note. */
  kind: "formula" | "value" | "note";
  /** The text before the replacement: formula text, value text or note text. */
  before: string;
  /** The text after the replacement. */
  after: string;
}

/**
 * What `previewReplaceAll` returns: the first changes Replace all would make,
 * and how many it makes in all.
 */
export interface ReplacePreview {
  /** The first changes, in search order: at most the `limit` asked for. */
  changes: ReplaceChange[];
  /** How many changes Replace all makes. */
  total: number;
  /** How many of them rewrite a formula's text. */
  formulas: number;
}

/**
 * One cell as an app's own formula bar edits it. {@link Grid.getCellInput}
 * takes view coordinates; `address` is the cell's place in the data, for
 * `Grid.applyTransaction`, also under a sort or a filter.
 */
export interface CellInputSnapshot {
  /** Underlying data address, suitable for a `set` patch. */
  readonly address: CellAddress;
  /** Formula source when the cell is a formula, else the literal display text. */
  readonly text: string;
  /** The number format the cell shows, the second argument of `parseCellEntry`. */
  readonly numberFormat?: string;
  /** The locale `text` is written in, the last argument of `parseCellEntry`. */
  readonly numberLocale?: string;
}

/** Actionable transaction outcome for a stable sheet lifecycle target. */
export type SheetLifecycleResult = ApplyTransactionResult & { readonly sheet: SheetId };

/** Where `insertPicture` puts a picture, and what it calls it. */
export interface InsertPictureOptions {
  /** The cell of its top-left corner; default: the active cell. */
  at?: CellAddress;
  /** Distance of that corner from the cell's left edge, in CSS pixels; default 0. */
  offsetX?: number;
  /** Distance of that corner from the cell's top edge, in CSS pixels; default 0. */
  offsetY?: number;
  /** Its alt text, as Excel's Alt Text sets it. */
  altText?: string;
  /** Its name; default: the next free "Picture N" of its sheet. */
  name?: string;
}

/** The outcome of `insertPicture`, with the picture it added when it applied. */
export type InsertPictureResult = ApplyTransactionResult & { readonly picture: PictureRef };

/** A link the user followed, emitted only after its target has been checked. */
interface HyperlinkActivationEvent {
  readonly address: CellAddress;
  readonly hyperlink: CellHyperlink;
  readonly target: ResolvedHyperlinkTarget;
  /** True once a listener called `preventDefault()`. */
  readonly defaultPrevented: boolean;
  /** Keep the grid from opening or going to the target; your app follows it, or not. */
  preventDefault(): void;
}

/** Payload map for events emitted by a Grid. */
export interface GridEvents {
  /** A transaction committed, from a user edit, the API, undo, or a remote source. */
  change: ChangeEvent;
  /**
   * The selection changed; `null` when nothing is selected. `selection` is in
   * view rows; `sheetFocus` is its focus cell in sheet rows, which differ
   * under a filter, hidden rows or a view sort. Use the sheet address to
   * store or look up data. After `goToCell` on a row the view hides,
   * `selection` is null and `sheetFocus` is that cell.
   */
  selection: { selection: Selection | null; sheetFocus: CellAddress | null };
  /** The grid scrolled; reports the scroll offsets in CSS pixels and the visible rows and columns. */
  scroll: {
    scrollTop: number;
    firstRow: number;
    lastRow: number;
    scrollLeft: number;
    firstVisibleColumn: number | null;
    lastVisibleColumn: number | null;
  };
  /**
   * A cell editor is about to open on `addr`, in view rows; `sheetAddress` is
   * the same cell in sheet rows. Use the sheet address to store or look up data.
   */
  "edit-begin": { addr: CellAddress; sheetAddress: CellAddress };
  /**
   * An in-cell edit wrote `value` to `addr`, in view rows; `sheetAddress` is
   * the same cell in sheet rows. Use the sheet address to store or look up data.
   */
  "edit-commit": { addr: CellAddress; sheetAddress: CellAddress; value: CellValue };
  /** The cell mode changed, for example from `ready` to `enter` when typing opens the editor. */
  "cell-mode": { mode: CellMode };
  /** A search ran or moved to another match. */
  search: SearchResult;
  /** Command availability or formatting activity changed. */
  "command-state-change": GridCommandStateChangeEvent;
  /** A local change was refused, for example by validation or protection; `issues` says why. */
  "mutation-rejected": { issues: MutationIssue[] };
  /** Emitted after the visible sheet changes (direct call or cross-sheet scroll). */
  "active-sheet": { sheet: SheetId };
  /**
   * An undo or redo applied `step`, named as in Excel's undo list ("Typing", "Paste").
   * `range` spans the cells it changed on the sheet it shows, in sheet rows; null for none.
   * `shortened`: someone else deleted cells of the step, so it left those out.
   * `spared`: how many cells it left alone, because someone else has changed them since.
   */
  "history-step": {
    direction: "undo" | "redo";
    step: string;
    range: Range | null;
    shortened: boolean;
    spared: number;
  };
  /** The user followed a hyperlink in a cell. */
  "hyperlink-activate": HyperlinkActivationEvent;
  /** Emitted after `setTheme` or `replaceTheme` changes the base theme. Holds a copy. */
  "theme-change": { theme: Theme };
  /**
   * Emitted once when the grid falls back to the main-thread canvas renderer.
   * That happens when the worker renderer could not start or stopped.
   * `error.context.failure` is `spawn`, `crash`, `protocol`, `timeout` or
   * `fatal`.
   */
  "renderer-fallback": { requested: "worker"; error: SheetwriteError };
  /** A `DataSource.getRows` call failed. Fires for each failed try. */
  "datasource-error": DataSourceErrorEvent;
  /** Your data has texts that don't fit a column, or the workbook more cells than edits may reach. */
  "data-problem": Problem;
  /**
   * The rows the grid shows started (`waiting: true`) or stopped waiting on
   * `DataSource.getRows`. Fires once per change, a microtask after it, so a
   * listener added right after `createGrid` hears the first wait. `sheet` is
   * the sheet whose rows were awaited, also when the wait ends after a switch
   * to another sheet. While it waits, the grid's `role="grid"` element is
   * `aria-busy`.
   */
  "loading-change": { sheet: SheetId; waiting: boolean };
  /** Built-in toolbar/context-menu export failed after its action was dispatched. */
  "export-error": { format: "csv" | "xlsx"; error: SheetwriteError };
  /** A chart object on the active sheet was selected; `null` when no object is selected. */
  "chart-select": ChartRef | null;
  /** The user pressed Enter on a selected chart, for example to open its editor. */
  "chart-activate": ChartRef;
  /** A picture on the active sheet was selected; `null` when no picture is selected. */
  "picture-select": PictureRef | null;
  /**
   * Emitted once when the engine stopped after a WASM trap, or when an edit of this grid
   * could be neither applied nor taken back; `error.message` names the reason. `error.code`
   * is `engine-failed`. The grid keeps its last frame, is read-only and does not read its
   * store again; `setReadOnly(false)` does not undo this. To continue, destroy the grid,
   * `await initSheetwrite()` and create a new grid from a saved document.
   */
  "engine-failed": { error: SheetwriteError };
  /**
   * Engine families that cells wait for can't be loaded, for example without a
   * network: `error.cause` tells why. Emitted once per outage, after a few
   * tries; until then and after it the formulas that need them are
   * `#GETTING_DATA`. Sheetwrite tries again when the browser is back online and
   * at the next edit, and the formulas then calculate by themselves.
   */
  "engine-family-error": { families: readonly EngineFamily[]; error: SheetwriteError };
  /**
   * The user changed keys in the Keyboard shortcuts dialog. `bindings` holds
   * every action whose keys differ from Excel's defaults (`{}` after Reset
   * all); store it and pass it back as `config.keyboard.bindings`.
   */
  "key-bindings-change": { bindings: KeyBindings };
  /**
   * The user added, edited or deleted a list in the Custom Lists dialog.
   * `lists` holds every list of the user's, Excel's built-in lists left out;
   * store it and pass it back as `config.customLists`.
   */
  "custom-lists-change": { lists: string[][] };
  /** The row selection column's rows changed, by the user or the API. */
  "row-selection-change": RowSelectionChange;
  /**
   * A change closed a new circular reference while iterative calculation is
   * off: a formula now reads its own cell, directly or through other
   * formulas, and shows 0, as in Excel. `cell` is the cell Excel's status bar
   * names, as {@link Grid.getCircularReference} returns it; `loops` holds
   * every loop's cells, as `Store.circularReferences` returns them. The
   * grid warns once, after the first such edit, as Excel does.
   */
  "circular-reference": {
    cell: CellAddress;
    loops: readonly (readonly CellAddress[])[];
  };
}

/**
 * What {@link Grid.importWorkbook} shows: a saved workbook, a filled
 * `SheetwriteStore` such as the one `openCsv` gives, or a function that loads
 * one of them.
 */
export type WorkbookSource =
  | WorkbookSnapshot
  | Store
  | ((signal: AbortSignal) => Promise<WorkbookSnapshot | Store>);

/**
 * The grid that `createGrid` returns: document commands, events, rendering and teardown.
 *
 * @example
 * ```ts
 * import type { Grid } from "@sheetwrite/core";
 *
 * function updateTotal(grid: Grid) {
 *   const sheet = grid.getActiveSheet();
 *   const result = grid.applyTransaction({
 *     patches: [{ op: "set", addr: { sheet, row: 0, col: 0 }, value: { kind: "literal", value: 42 } }],
 *   });
 *   if (result.status === "applied") grid.scrollToCell({ sheet, row: 0, col: 0 });
 *   return grid.aggregate(0, "sum");
 * }
 * ```
 * @see createGrid
 * @see Grid.applyTransaction
 */
export interface Grid extends Disposable {
  /** The store holding this grid's workbook data; shared with other views of it. */
  readonly store: Store;
  /** The commands the built-in toolbar and menus run; call them from your own controls. */
  readonly actions: GridActions;
  /**
   * Versioned coarse runtime ownership snapshot, including datasource state.
   * It waits for the engine's memory family on the first call; never await
   * it on an input or render path.
   */
  getRuntimeResourceSnapshot(
    operation: RuntimeResourceOperation,
    phase: RuntimeResourcePhase,
    runtime?: RuntimeMemoryObservation,
  ): Promise<RuntimeResourceSnapshot>;
  /** Query undo/redo availability and formatting active/mixed/disabled state. */
  getCommandState(command: GridCommandName): GridCommandState;
  /**
   * The style the focus cell shows. It is the cell's own style over its
   * column's `cellStyle`, with the column's `numberFormat` when neither sets
   * one. Empty when nothing is selected.
   */
  getFocusCellStyle(): CellStyle;
  /**
   * Totals for the current selection, for a status bar. Large selections are
   * read in chunks between frames, so the page stays responsive; abort
   * `signal` to stop early, which rejects with the signal's reason.
   * `destroy()` stops every running summary the same way, with an
   * `AbortError`. Resolves null when nothing is selected.
   */
  summarizeSelection(signal?: AbortSignal): Promise<SelectionSummary | null>;
  /** Show the sheet `id`. Hidden sheets and unknown ids are ignored. */
  setActiveSheet(id: SheetId): void;
  /**
   * Scroll `addr` into view, switching to its sheet first when needed. Like a
   * keyboard move, it scrolls by whole columns and rows: going right or down
   * it stops where the first column and row on screen start at their
   * gridlines. A cell wider or taller than the view shows from its own edge.
   */
  scrollToCell(addr: CellAddress): void;
  /**
   * Resolve browser viewport coordinates to an active-sheet cell for your own
   * menus and interactions. Returns null outside the cell body.
   */
  getCellAtPoint(clientX: number, clientY: number): CellAddress | null;
  /** Id of the currently visible sheet. */
  getActiveSheet(): SheetId;
  /**
   * Editable snapshot of the cell at a view position on the active sheet, or
   * null when out of bounds. See {@link CellInputSnapshot}.
   */
  getCellInput(row: number, col: number): CellInputSnapshot | null;
  /**
   * Editable snapshot of the active cell, also when its row is hidden (see
   * {@link goToCell}); null without an active cell.
   */
  getActiveCellInput(): CellInputSnapshot | null;
  /**
   * Make the cell at sheet address `addr` the active cell, as Excel's Name Box
   * and Go To do. A cell whose row shows is selected and scrolled into view.
   * A cell on a row a filter or Hide Rows hides becomes the active cell with
   * nothing selected on screen: {@link getSelection} returns null, the
   * `selection` event reports it as `sheetFocus`, Copy, Cut and Delete act on
   * it, Up and Down move to the nearest row that shows, and Left and Right
   * stay on its row. Typing, F2 and Backspace edit it in the spreadsheet
   * shell's formula bar; a grid without a formula bar does nothing on them,
   * as the cell has no place on screen for its editor. A spreadsheet accepts
   * any column up to Excel's XFD and widens to it, however narrow the grid,
   * and any row up to Excel's 1,048,576: rows past the sheet's last row are
   * added as one undoable change, which a read-only grid or the store's row
   * limit refuses. A data grid accepts only its own rows and columns. Returns
   * false, changing nothing, for a cell outside the sheet.
   */
  goToCell(addr: CellAddress): boolean;
  /**
   * The active cell, in sheet rows. It is the selection's active cell, or the
   * cell {@link goToCell} made active on a hidden row; null without one.
   */
  getActiveSheetCell(): CellAddress | null;
  /**
   * The text a cell shows: its value through the cell's or the column's number
   * format, as the grid paints it. `addr` is a data address on any sheet.
   */
  getCellText(addr: CellAddress): string;
  /** The current selection, or null when nothing is selected. */
  getSelection(): Selection | null;
  /** Excel's cell mode now: `ready`, `enter`, `edit` or `point`. See {@link CellMode}. */
  getCellMode(): CellMode;
  /**
   * The circular-reference cell Excel's status bar names, as in "Circular
   * References: A1": the cell of a loop that was entered last, kept while
   * its loop lasts. Null while the workbook has no circular reference.
   */
  getCircularReference(): CellAddress | null;
  /** Select `sel`, or clear the selection with null. */
  setSelection(sel: Selection | null): void;
  /**
   * Show a notice over the grid's cells: what happened, with an optional
   * button such as Undo. It does not take the focus, stays clear of the
   * active cell, clears itself after its duration, which stops while the
   * pointer is over it or the focus is in it, and is read once by screen
   * readers, a warning or an error at once. At most three show; a newer one
   * takes the oldest one's place. F6 in the spreadsheet shell reaches them,
   * and Escape dismisses the focused one.
   */
  notify(options: NoticeOptions): Notice;
  /**
   * Show that work is running, after a short delay so fast work never
   * flashes: in the shell's status bar, as Excel shows Calculating, or in a
   * pill under the column headers (see {@link GridOptions.progress}). A
   * screen reader hears it once when it shows and once when it ends.
   */
  progress(options: ProgressOptions): ProgressTask;
  /** Resolved base theme, before zoom scaling. The returned object is a copy. */
  getTheme(): Theme;
  /** Platform-aware label for a bound action, or an empty string when disabled. */
  getShortcutLabel(action: KeyboardAction): string;
  /**
   * Open the Keyboard shortcuts dialog, for your own menu. Does nothing
   * unless `config.keyboardSettings` is set. The dialog's code loads on first
   * use; focus returns to the element that had it when the dialog closes.
   */
  openKeyboardSettings(): void;
  /** Change part of the theme: merge `theme` into the current base theme. */
  setTheme(theme: Partial<Theme>): void;
  /**
   * Replace the theme option with a new partial theme. It re-runs the
   * construction-time resolution (`DEFAULT_THEME < CSS custom properties <
   * theme`) with the new partial. `undefined` restores the CSS-variable/default
   * resolution. Adapters call this for their declarative `theme` prop;
   * changing part of the theme stays on {@link setTheme}.
   */
  replaceTheme(theme: Partial<Theme> | undefined): void;
  /** The effective (post-zoom) theme the renderer is currently painting with. */
  getEffectiveTheme(): Theme;
  /**
   * Turn editing on or off without replacing the Grid or clearing its selection.
   * Has no effect after `engine-failed`: that grid stays read-only.
   */
  setReadOnly(readOnly: boolean): void;
  /**
   * Change the built-in toolbar, ribbon, menus and keys without replacing the
   * Grid or clearing selection/history. Construction-bound GridOptions are not
   * accepted here.
   */
  setConfig(config: GridConfig | undefined): void;
  /**
   * Apply patches as one change the user can undo. No-op when read-only. Use
   * `Store.applyTransaction` only for low-level writes that intentionally
   * bypass Grid history and policy.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function setFirstCell(grid: Grid) {
   *   return grid.applyTransaction({ patches: [
   *     { op: "set", addr: { sheet: grid.getActiveSheet(), row: 0, col: 0 },
   *       value: { kind: "literal", value: 42 } },
   *   ] });
   * }
   * ```
   * @see Transaction
   */
  applyTransaction(transaction: GridTransaction): ApplyTransactionResult;
  /** Export the whole workbook document, complete, and the same for the same workbook every time. */
  exportSnapshot(): WorkbookSnapshot;
  /**
   * Apply changes from your server, such as a collaborator's edits. They do not
   * join the undo history or mark outgoing dirty state. The resulting change
   * event has `source: "remote"`.
   */
  applyRemoteOperations(
    operations: readonly DocumentOp[],
    options?: RemoteOperationOptions,
  ): ApplyTransactionResult;
  /**
   * Register `renderer` under `name`; columns that name it in their `renderer`
   * field draw their cells with it. Redefining a name replaces the renderer.
   */
  defineCellRenderer(name: string, renderer: CellRenderer): void;
  /**
   * Column aggregate over the active sheet's data.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function total(grid: Grid) {
   *   return grid.aggregate(1, "sum");
   * }
   * ```
   * @see SheetwriteStore.aggregate
   */
  aggregate(col: number, op: AggregateOp): number;
  /**
   * Sort by column `col`, as Excel's quick sort does. It sorts the cells of the
   * table body that holds the focus cell, or else of the selected range, or
   * else of the current region around the focus cell. A first row of text over
   * other values stays as a header.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function largestFirst(grid: Grid) {
   *   grid.sortBy(1, false);
   * }
   * ```
   * @see Grid.sortRange
   */
  sortBy(col: number, ascending?: boolean): ApplyTransactionResult;
  /**
   * Filter the displayed rows to those whose column text contains `needle`.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function showOpenRows(grid: Grid) {
   *   grid.filterBy(0, "Open");
   * }
   * ```
   * @see Grid.clearView
   */
  filterBy(col: number, needle: string): void;
  /**
   * Set or clear (null) one column's filter. All column filters AND together
   * and compose with the active sort and hidden rows.
   */
  setColumnFilter(col: number, filter: ColumnFilter | null): void;
  /**
   * Sort the rows shown on the active sheet without moving any cell. Rows sort
   * by `keys` (first key primary; stable); an empty list clears the view sort.
   * The keys are saved with the sheet and export to XLSX as `sortState`.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function showLargestFirst(grid: Grid) {
   *   grid.setViewSort([{ col: 1, ascending: false }]);
   * }
   * ```
   * @see Grid.clearView
   */
  setViewSort(keys: readonly SortKey[]): ApplyTransactionResult;
  /**
   * Sort the cells of `range` in place, as Excel's Sort does. It is one
   * undoable change that collaborators receive as one transaction. With
   * `hasHeader` the first row stays. Merged cells of different sizes reject the
   * sort and emit `mutation-rejected`.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function sortOrders(grid: Grid) {
   *   grid.sortRange(
   *     { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 99, col: 3 } },
   *     [{ col: 2, ascending: false }],
   *     { hasHeader: true },
   *   );
   * }
   * ```
   */
  sortRange(
    range: Range,
    keys: readonly SortKey[],
    options?: { hasHeader?: boolean },
  ): ApplyTransactionResult;
  /** Active column filters on the active sheet, keyed by column index. */
  getColumnFilters(): ReadonlyMap<number, ColumnFilter>;
  /**
   * Turn Excel's AutoFilter on for `range`, whose first row is the header, or
   * off with `null`. The header row shows filter buttons and is never
   * filtered; column filters then hide only the range's rows below it. Either
   * way the column filters are cleared, as Excel's Data › Filter does. One
   * undo step, saved with the sheet and exported to XLSX as `autoFilter`.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function filterOrders(grid: Grid) {
   *   grid.setAutoFilter({ sheet: "orders", start: { row: 0, col: 0 }, end: { row: 99, col: 3 } });
   *   grid.setColumnFilter(2, {
   *     kind: "custom",
   *     join: "and",
   *     conditions: [{ op: "gt", value: 100 }],
   *   });
   * }
   * ```
   */
  setAutoFilter(range: Range | null): ApplyTransactionResult;
  /** The active sheet's AutoFilter, or `null` when it has none. */
  getAutoFilter(): AutoFilter | null;
  /**
   * Filter again with the current column filters, as Excel's Reapply does. Rows
   * whose values changed since the filter was set show or hide. Edits do not
   * re-filter on their own, as in Excel. One undo step; a no-op without
   * filters.
   */
  reapplyFilter(): ApplyTransactionResult;
  /**
   * Distinct resolved values of a column in first-seen order. Defaults to
   * 1,000 values for bounded filter menus; pass 0 to request an uncapped scan.
   */
  distinctValues(col: number, limit?: number): CellScalar[];
  /** Hide the given data rows (composes with filters/sort). */
  hideRows(rows: readonly number[]): void;
  /** Show the given data rows again, or every hidden row when omitted. */
  showRows(rows?: readonly number[]): void;
  /** Currently hidden data rows on the active sheet. */
  hiddenRows(): readonly number[];
  /**
   * The rows the row selection column has checked on `sheet` (the active
   * sheet by default), as zero-based sheet rows, ascending. Empty while
   * `rowSelection` is off.
   */
  getSelectedRows(sheet?: SheetId): number[];
  /** Check `rows` (sheet rows) on `sheet` and uncheck the rest; nothing while `rowSelection` is off. */
  setSelectedRows(rows: readonly number[], sheet?: SheetId): void;
  /**
   * Check the active sheet's rows, as the select-all box does: with
   * `visibleOnly`, only the rows a filter or hiding leaves in view. Without
   * options, `rowSelection.selectAll` decides.
   */
  selectAllRows(options?: { visibleOnly?: boolean }): void;
  /** Uncheck every row of the active sheet. */
  clearRowSelection(): void;
  /**
   * Whether the last paste can be redone on the shown rows only. True when the
   * last change is a paste on the active sheet that wrote into hidden rows,
   * which `actions.pasteVisibleRows()` can paste on the shown rows only.
   */
  canPasteVisibleRows(): boolean;
  /**
   * The sheet row, zero-based, that view row `viewRow` shows on the active
   * sheet. Selections, `scrollToCell` and the selection events count rows in
   * the view; a filter, hidden rows or a view sort make view rows differ
   * from sheet rows, which A1 references and the row headers use. `null`
   * when the view has no such row. Constant time.
   *
   * Columns need no mapping: hidden columns keep their sheet indices.
   */
  sheetRowOf(viewRow: number): number | null;
  /**
   * The view row that shows sheet row `sheetRow` on the active sheet, the
   * inverse of {@link sheetRowOf}. `null` while a filter or the user hides
   * the row, or when the sheet has no such row. Constant time once the view
   * has indexed its rows, which it does once per filter, sort or hide.
   */
  viewRowOf(sheetRow: number): number | null;
  /** Hide columns through one bulk-safe metadata transaction. */
  hideColumns(cols?: readonly number[]): void;
  /** Show columns through one bulk-safe metadata transaction. */
  showColumns(cols?: readonly number[]): void;
  /** Currently hidden columns on the active sheet. */
  hiddenColumns(): readonly number[];
  /** Define a collapsible row group over a data-row range (end-inclusive). */
  groupRows(start: number, end: number): void;
  /** Remove a row group (rows become visible if the group was collapsed). */
  ungroupRows(start: number, end: number): void;
  /** Collapse/expand a row group; collapsing hides its rows. */
  setGroupCollapsed(start: number, collapsed: boolean): void;
  /** Row groups on the active sheet. */
  rowGroups(): readonly RowGroup[];
  /** Clear any active sort/filter view. */
  clearView(): void;
  /**
   * Undo the last change made through this grid. If the restored data is
   * above the transaction resource limits, nothing changes: the Grid emits
   * `mutation-rejected` and removes that entry, so older edits stay undoable.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function undoAndRestore(grid: Grid) {
   *   grid.undo();
   *   grid.redo();
   * }
   * ```
   * @see Grid.redo
   */
  undo(): void;
  /** Redo the last undone change. */
  redo(): void;
  /**
   * Download the active sheet as CSV, as `exportCsv` writes it. A data grid
   * writes its columns' names as the first row, unless `headerRow` says otherwise.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * async function downloadCsv(grid: Grid) {
   *   const { dataRowCount, omittedByView } = await grid.downloadCsv("sales.csv");
   *   console.log(`${dataRowCount} rows written, ${omittedByView.rowCount} hidden ones left out`);
   * }
   * ```
   * @see CsvExportOptions
   */
  downloadCsv(filename: string, options?: CsvExportOptions): Promise<CsvExportReport>;
  /**
   * Download the active sheet through the installed XLSX add-on.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * // Requires `initSheetwrite({ addons: [xlsxAddon()] })` from `@sheetwrite/xlsx`.
   * async function downloadXlsx(grid: Grid) {
   *   await grid.exportXlsx("sales.xlsx");
   * }
   * ```
   * @see toXlsxWorkbook
   */
  exportXlsx(filename: string): Promise<void>;
  /**
   * Ask the user whether to write a workbook file whose export loses data
   * the opened file held, as Excel's compatibility checker asks before a
   * save: `warnings` are those {@link toXlsxWorkbook} reported, and each one
   * with `lost` is listed. Resolves `true` for Export, or at once when none
   * loses data, and `false` for Cancel. An app that skips it writes the file
   * anyway; the loss is then reported only through `onWarning`.
   *
   * @example
   * ```ts
   * import { downloadBytes, type Grid, toXlsxWorkbook, type XlsxWorkbookWarning } from "@sheetwrite/core";
   *
   * async function saveWorkbook(grid: Grid) {
   *   const warnings: XlsxWorkbookWarning[] = [];
   *   const bytes = await toXlsxWorkbook(grid, { onWarning: (warning) => warnings.push(warning) });
   *   if (!(await grid.confirmXlsxExport(warnings))) return;
   *   downloadBytes(bytes, "book.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet");
   * }
   * ```
   */
  confirmXlsxExport(warnings: readonly XlsxWorkbookWarning[]): Promise<boolean>;
  /**
   * Replace the document without recreating the grid or its toolbar. A new import
   * aborts the previous loader. Failure keeps the document and history; success
   * clears undo and redo. Import is not undoable, like Excel Open.
   * Injected stores, datasource grids and attached collaboration sessions reject.
   *
   * A store given here belongs to the grid, which also frees it when the import
   * fails. Don't use it afterwards; read and change the workbook through the grid.
   *
   * @example
   * ```ts
   * import { type Grid, openCsv } from "@sheetwrite/core";
   *
   * async function openFile(grid: Grid, file: File) {
   *   await grid.importWorkbook(async (signal) => (await openCsv(file, { signal })).workbook);
   * }
   * ```
   */
  importWorkbook(source: WorkbookSource, options?: { signal?: AbortSignal }): Promise<void>;
  /**
   * Find cells matching `query`, with Excel's wildcards (`*`, `?`, `~`). It
   * highlights matches, selects the first, emits `search`, returns the result.
   * On the active sheet a selection of more than one cell limits the search to
   * it, as in Excel; the selection stays and the active cell moves to the
   * match.
   */
  search(query: string, opts?: SearchOptions): SearchResult;
  /** Move the active match to the next match and scroll it into view. */
  findNext(): SearchResult;
  /** Move the active match to the previous match and scroll it into view. */
  findPrev(): SearchResult;
  /**
   * Go to match `index` of the current search. It becomes the active match,
   * selected and scrolled to, with its sheet shown, as clicking a Find All
   * result does.
   */
  selectMatch(index: number): SearchResult;
  /** Clear the current search and its highlights. */
  clearSearch(): void;
  /**
   * Replace the active match with `replacement`, then advance to the next match
   * (re-scanning against the new data). Formula text is rewritten unless
   * `lookIn` is `"values"`, and note text when it is `"notes"`; formulas the
   * new text would break are skipped. Honors the active
   * {@link SearchOptions} (matchCase; `wholeCell` swaps the entire cell). The
   * write is one undoable step. No-op when read-only or when there is no
   * active match.
   */
  replaceCurrent(replacement: string): SearchResult;
  /**
   * Replace every current match in a single undoable transaction (one
   * `undo()` restores them all), then re-scan. Formula text is rewritten
   * unless `lookIn` is `"values"`; formulas the new text would break are
   * skipped and not counted. No-op when read-only.
   */
  replaceAll(replacement: string): ReplaceResult;
  /**
   * List the changes `replaceAll(replacement)` would make, without writing. It
   * gives the first `limit` (default 1,000), in search order: each cell or note
   * with its text before and after, and how many changes it makes in all. It
   * comes from the same plan as `replaceAll`, so it lists exactly what that
   * writes. Empty when read-only.
   */
  previewReplaceAll(replacement: string, limit?: number): ReplacePreview;
  /** Insert `count` (default 1) empty rows at row `at` of the active sheet, as one undo step. */
  insertRows(at: number, count?: number): void;
  /** Remove `count` (default 1) rows from row `at` of the active sheet, as one undo step. */
  removeRows(at: number, count?: number): void;
  /** Insert `count` (default 1) empty columns at column `at` of the active sheet, as one undo step. */
  insertColumns(at: number, count?: number): void;
  /**
   * Remove `count` (default 1) columns from column `at` of the active sheet, as
   * one undo step. The last column is never removed.
   */
  removeColumns(at: number, count?: number): void;
  /** Add a sheet with a stable ID (see `AddSheetInput.id`). Returns the transaction's outcome, which your code can act on. */
  addSheet(input: AddSheetInput): SheetLifecycleResult;
  /** Remove a sheet, without asking first; one visible worksheet always stays. */
  removeSheet(id: SheetId): SheetLifecycleResult;
  /** Rename a sheet; the result reports names that are invalid or already taken. */
  renameSheet(id: SheetId, name: string): SheetLifecycleResult;
  /** Move a sheet to position `toIndex` in the sheet order. */
  moveSheet(id: SheetId, toIndex: number): SheetLifecycleResult;
  /**
   * Copy a sheet, as Excel's Move or Copy with "Create a copy" does. The copy
   * gets its cells, formats, rules, tables, charts and pivots, and its
   * sheet-scoped names. The copy is named like `Sales (2)` unless `name` is
   * given, and goes to tab position `index` (default: right after the sheet).
   * In the copy, references to the sheet itself refer to the copy, and its
   * tables get new names. `sheet` in the result is the copy's ID.
   */
  copySheet(id: SheetId, options?: { index?: number; name?: string }): SheetLifecycleResult;
  /**
   * Color a sheet's tab with `#RRGGBB`, or restore the default tab with
   * `null`, as Excel's Tab Color does.
   */
  setSheetTabColor(id: SheetId, color: string | null): SheetLifecycleResult;
  /** Show or hide a sheet; the built-in UI never offers `veryHidden`. */
  setSheetVisibility(id: SheetId, visibility: SheetVisibility): SheetLifecycleResult;
  /** Replace every conditional format rule of the active sheet with `rules`, as one undo step. */
  setConditionalFormats(rules: readonly ConditionalFormatRule[]): void;
  /** Add a hyperlink on the active sheet, or replace the one with the same id. */
  setHyperlink(hyperlink: CellHyperlink): ApplyTransactionResult;
  /** Remove the active sheet's hyperlink with this id. */
  removeHyperlink(id: string): ApplyTransactionResult;
  /** The hyperlink covering `addr`, or null. */
  getHyperlink(addr: CellAddress): CellHyperlink | null;
  /**
   * Follow the link covering `addr` under `hyperlinkActivation`: emit
   * `hyperlink-activate` with the revalidated target, then, unless a listener
   * prevented it, open or go to it. False when no link covers `addr` or
   * activation is disabled.
   */
  activateHyperlink(addr: CellAddress): boolean;
  /** Add a data validation rule on the active sheet, or replace the one with the same id. */
  setValidationRule(rule: DataValidationRule): ApplyTransactionResult;
  /** Remove the active sheet's data validation rule with this id. */
  removeValidationRule(id: string): ApplyTransactionResult;
  /** Add a protected range on the active sheet, or replace the one with the same id. */
  setProtectedRange(protectedRange: ProtectedRange): ApplyTransactionResult;
  /** Remove the active sheet's protected range with this id. */
  removeProtectedRange(id: string): ApplyTransactionResult;
  /** Clones of the pivot definitions on `sheet`, or on every sheet; no engine is needed. */
  getPivots(sheet?: SheetId): PivotDefinition[];
  /**
   * Insert or replace a pivot as one undo entry. `sheet` defaults to the sheet
   * that holds the pivot's ID, then to the active sheet. The pivot's
   * `savedOutput` is removed, because it does not match a changed definition.
   */
  setPivot(pivot: PivotDefinition, sheet?: SheetId): ApplyTransactionResult;
  /** Remove a pivot from `sheet` (default: the sheet that holds it) as one undo entry. */
  removePivot(id: string, sheet?: SheetId): ApplyTransactionResult;
  /** Source fields for the field list; empty until the engine's pivot family loads. */
  getPivotFields(sheet: SheetId, id: string): PivotSourceField[];
  /**
   * Plain-JSON output of one pivot: `unavailable` until the engine's pivot
   * family loads. Null when `sheet` holds no pivot with `id`.
   */
  getPivotResult(sheet: SheetId, id: string): PivotResultView | null;
  /** Clones of the chart definitions on `sheet` (default: the active sheet). */
  getCharts(sheet?: SheetId): readonly ChartDefinition[];
  /**
   * Insert or replace the chart with `chart.id` as one undo entry. `sheet`
   * defaults to the active sheet; chart IDs are unique only within a sheet.
   */
  setChart(chart: ChartDefinition, sheet?: SheetId): ApplyTransactionResult;
  /** Remove a chart from `sheet` (default: the first sheet that holds it) as one undo entry. */
  removeChart(id: string, sheet?: SheetId): ApplyTransactionResult;
  /**
   * Select the chart object `id` on `sheet` (default: the active sheet), or
   * deselect with `null`. Selecting a chart on another sheet activates that
   * sheet first. Emits `chart-select`.
   */
  selectChart(id: string | null, sheet?: SheetId): void;
  /** The selected chart object on the active sheet, or `null` when none is selected. */
  getSelectedChart(): ChartRef | null;
  /** Clones of the pictures on `sheet` (default: the active sheet), in drawing order. */
  getPictures(sheet?: SheetId): readonly SheetPicture[];
  /**
   * Insert or replace the picture with `picture.id` on `sheet` (default: the
   * active sheet) as one undo entry. Its image must be in `Workbook.media`;
   * `insertPicture` adds a new image and its picture together.
   */
  setPicture(picture: SheetPicture, sheet?: SheetId): ApplyTransactionResult;
  /**
   * Bring to Front (`"front"`) or Send to Back (`"back"`): move the picture
   * with `id` to the top or the bottom of the drawing order of the pictures
   * on `sheet` (default: the active sheet), as one undo entry. Pictures draw
   * under charts and slicers either way.
   */
  arrangePicture(id: string, to: "front" | "back", sheet?: SheetId): ApplyTransactionResult;
  /**
   * Open Excel's Alt Text dialog for the picture with `id` on the active
   * sheet, or for the selected picture: its description, which screen readers
   * read, and "Mark as decorative". OK writes both as one undo entry. Does
   * nothing on a read-only grid or without such a picture; the dialog's code
   * loads the first time it opens.
   */
  editPictureAltText(id?: string): void;
  /** Remove the picture `id` from `sheet` (default: the active sheet) as one undo entry. */
  removePicture(id: string, sheet?: SheetId): ApplyTransactionResult;
  /**
   * Insert an image as a picture, as Excel's Insert › Pictures does: its
   * top-left corner at `at` (default: the active cell), at its own size,
   * scaled down to fit the visible cells, moving with its cell but keeping
   * its size (Excel's default for a picture), as one undo entry. The image
   * is checked first: a PNG, JPEG, GIF, WebP, BMP or SVG of at most 5 MB
   * and 16,384 pixels a side, sniffed from its bytes and decoded off the
   * main thread; a bitmap is stored as PNG. Rejects with a `SheetwriteError`
   * whose code is `invalid-picture` otherwise.
   */
  insertPicture(
    source: Blob | ArrayBuffer | Uint8Array,
    options?: InsertPictureOptions,
  ): Promise<InsertPictureResult>;
  /**
   * Select the picture `id` on `sheet` (default: the active sheet), or
   * deselect with `null`. Selecting a picture on another sheet activates
   * that sheet first. Emits `picture-select`.
   */
  selectPicture(id: string | null, sheet?: SheetId): void;
  /** The selected picture on the active sheet, or `null` when none is selected. */
  getSelectedPicture(): PictureRef | null;
  /** Clones of the slicers and timelines on `sheet` (default: the active sheet). */
  getSlicers(sheet?: SheetId): readonly SheetSlicer[];
  /**
   * Insert or replace the slicer or timeline with `slicer.id` as one undo
   * entry. `sheet` defaults to the active sheet. Its PivotTables must share
   * a source, and its ID and name must be unique in the workbook.
   */
  setSlicer(slicer: SheetSlicer, sheet?: SheetId): ApplyTransactionResult;
  /**
   * Remove a slicer or timeline as one undo entry. Its PivotTables keep the
   * filter it set, as in Excel.
   */
  removeSlicer(id: string): ApplyTransactionResult;
  /**
   * Select items of slicer `id` on every PivotTable it filters, or days of
   * a timeline, as one undo entry: the items to keep for a slicer, the first
   * and last day serials for a timeline, or `null` for Clear Filter.
   */
  setSlicerSelection(
    id: string,
    selection: readonly CellScalar[] | { start: number; end: number } | null,
  ): ApplyTransactionResult;
  /**
   * Show `panel` on the grid's right edge and shrink the cells to make room;
   * `null` closes the open panel. One panel shows at a time: opening a panel
   * closes the previous one. Escape and the close button close it and return
   * focus to the grid.
   */
  openPanel(panel: GridPanel | null): void;
  /**
   * Decide which local edits to protected ranges are allowed; `undefined`
   * removes the policy. `mode` chooses whether a denied operation rejects its
   * whole transaction (`"atomic"`) or only itself (`"partial"`).
   */
  setProtectionResolver(resolver: ProtectionResolver | undefined, mode?: MutationPolicyMode): void;
  /**
   * Set the plain-text note on `addr`; null or an empty string removes it. A
   * note keeps its visibility (`CellNote.visible`); a new note is hidden.
   */
  setNote(addr: CellAddress, text: string | null): ApplyTransactionResult;
  /** The note on `addr`, or null. */
  getNote(addr: CellAddress): string | null;
  /**
   * Change how far past each edge the grid paints. The overscan counts
   * row/column positions and applies at once; `undefined` restores the default
   * of 6.
   */
  setOverscan(overscan?: number): void;
  /**
   * Live-update the minimum rendered column count. Increasing the minimum
   * silently extends presentation padding; `undefined` restores the default.
   */
  setMinColumns(minColumns?: number): void;
  /**
   * Draw temporary highlights outside document history. Pass `null` to clear all
   * highlights: `grid.highlightCells(null)`. Per-range `color` wins over the call color.
   * Undo does not clear highlights; use `styleRange` for persistent cell fills.
   */
  highlightCells(ranges: readonly HighlightRange[] | null, color?: string): void;
  /** Replace ephemeral remote-presence overlays; null clears every collaborator. */
  setPresenceOverlays(overlays: readonly PresenceOverlay[] | null): void;
  /**
   * Merge `style` into every cell of `range` (null clears cell styles) as one
   * undoable transaction. Styles land in the store and paint in the canvas —
   * unlike {@link highlightCells}, which draws a translucent overlay above it.
   */
  styleRange(range: Range, style: Partial<CellStyle> | null): void;
  /** Open the cell editor at a view cell, optionally seeding text / selecting all. */
  beginEdit(row: number, col: number, initial?: string, selectAll?: boolean): void;
  /**
   * Where Ctrl+Arrow would jump from (row, col): the data-run edge on the moved
   * axis (row for vertical moves, col for horizontal), `col` when `dRow` and
   * `dCol` are both 0, or null when the store is not columnar. Under an active
   * sort/filter view, `row` is a view position and vertical moves return view
   * positions. For apps building their own keymaps (`config.keyboard`).
   */
  dataEdge(row: number, col: number, dRow: number, dCol: number): number | null;
  /** Set one row's persistent display height through document history. */
  setRowHeight(row: number, height: number): void;
  /** Set one column's width via an undoable `setColumn` patch. */
  setColumnWidth(col: number, width: number): void;
  /** Explicitly resize rows to fit wrapped content; never runs during paint. */
  autoFitRows(range?: Range): void;
  /** Explicitly resize columns from a bulk worksheet read. */
  autoFitColumns(cols?: readonly number[]): void;
  /**
   * Pin the first `rows` view rows and `cols` columns; they stay visible while
   * the body scrolls (0 = unfreeze that axis). Persisted on the active sheet.
   */
  setFrozen(rows: number, cols?: number): void;
  /**
   * Zoom the active sheet's content (0.1–4, Excel's 10 %–400 %): scales
   * row/column geometry and fonts. Each sheet keeps its own zoom, as in Excel;
   * it is view state, which a save writes as `Sheet.zoom`.
   */
  setZoom(zoom: number): void;
  /** The active sheet's zoom factor, from 0.1 to 4. */
  getZoom(): number;
  /**
   * Where the active sheet is scrolled to: the top-left cell of its scrolling
   * pane and how far into it, which holds at any zoom and in either direction.
   */
  getScrollPosition(): ScrollPosition;
  /** Scroll the active sheet to `position`, clamped to the sheet; a hidden row scrolls to the next one that shows. */
  setScrollPosition(position: ScrollPosition): void;
  /**
   * The active sheet and each sheet's selection, scroll and zoom, as plain
   * JSON to keep and give to `restoreViewState` after a reload.
   */
  getViewState(): GridViewState;
  /**
   * Show a view state that `getViewState` gave. It applies all of it or, when
   * it is not a view state, none: it throws a `SheetwriteError` with code
   * `"invalid-argument"` naming the first field that is wrong. Sheets the
   * workbook lacks or hides are skipped, and rows, columns and zoom out of
   * range are clamped. Sheets it leaves out keep their view.
   */
  restoreViewState(state: GridViewState): void;
  /**
   * Which renderer is active. It is `"worker"` when the OffscreenCanvas worker
   * constructed successfully, `"canvas"` otherwise (including after a
   * `renderer-fallback`).
   */
  rendererKind(): "canvas" | "worker";
  /** Listen for a grid event; returns the function that removes the listener. */
  on<E extends keyof GridEvents>(evt: E, fn: (e: GridEvents[E]) => void): () => void;
  /**
   * Repaint the grid now, for example after a custom renderer's inputs changed,
   * and ask the datasource again for rows it failed to load.
   */
  refresh(): void;
  /**
   * Free the memory this grid can build again. That is decoded cell strings,
   * rendered number text, compiled number formats, text measurement and unused
   * overlay nodes, in the grid and in its worker renderer, and what the open
   * side panel can build again, such as the version that version history keeps
   * rebuilt. Document data, undo history and the visible output do not change.
   * The next frame and the next use build again what they need. Call it on a
   * memory signal or when the page goes to the background; it does nothing
   * after `destroy()`.
   *
   * Number format caches are shared by all grids on the page, so a trim also
   * drops them for the other grids. WebAssembly memory does not shrink; call
   * `releaseEngineMemory()` for that.
   *
   * @example
   * ```ts
   * import type { Grid } from "@sheetwrite/core";
   *
   * function trimWhenHidden(grid: Grid) {
   *   document.addEventListener("visibilitychange", () => {
   *     if (document.visibilityState === "hidden") grid.trimMemory();
   *   });
   * }
   * ```
   */
  trimMemory(): void;
  /**
   * Free everything this grid owns: its DOM, listeners, timers, renderer,
   * worker and caches, and the store that it created. Call it when your
   * view is removed (`using` calls it at the block's end); a second call does nothing.
   */
  destroy(): void;
}
