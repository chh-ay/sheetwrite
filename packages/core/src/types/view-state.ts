import type { Selection, SheetId } from "./coordinates.js";

/**
 * Where a sheet is scrolled to: the cell at the top-left of its scrolling
 * pane, as Excel saves `topLeftCell`, and how far into that cell it is
 * scrolled. Below frozen panes or a split, it is the trailing pane's.
 */
export interface ScrollPosition {
  /** The zero-based sheet row at the top of the pane; a hidden row shows as the next row that shows. */
  readonly row: number;
  /** The zero-based column at the start of the pane (the right edge on a right-to-left sheet). */
  readonly col: number;
  /** CSS pixels of `row` scrolled past, at 100 % zoom, so it holds at any zoom. */
  readonly rowOffset: number;
  /** CSS pixels of `col` scrolled past, at 100 % zoom. */
  readonly colOffset: number;
}

/** One sheet's view in a {@link GridViewState}. */
export interface SheetViewState {
  /** The sheet's stable id. */
  readonly sheet: SheetId;
  /**
   * The sheet's selection, with sheet rows, as `getSelection` gives it on a
   * sheet without sorted or filtered views. Null on a sheet without one.
   */
  readonly selection: Selection | null;
  /** Where the sheet is scrolled to. */
  readonly scroll: ScrollPosition;
  /** The sheet's zoom, from 0.1 to 4. */
  readonly zoom: number;
}

/**
 * What a person sees of a workbook, to give it back after a reload: the
 * active sheet, and each sheet's selection, scroll and zoom. It is plain
 * JSON. Sort, filters, column widths and frozen panes are document state, in
 * the workbook rather than here.
 */
export interface GridViewState {
  /** The format's version: 1. */
  readonly version: 1;
  /** The sheet that shows. */
  readonly activeSheet: SheetId;
  /** The view of the active sheet and of each sheet shown since the workbook opened. */
  readonly sheets: readonly SheetViewState[];
}
