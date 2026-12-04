import { ColumnIndex } from "./column-index.js";
import { DEFAULT_SNAPSHOT_RESOURCE_LIMITS, SnapshotResourceError } from "./document-protocol.js";
import { OffsetIndex, ScaledScroll } from "./fenwick.js";
import type { SheetwriteStore } from "./store.js";
import { visibleColumns } from "./store/ranges.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { Sheet, SheetSplit } from "./types/document.js";
import type { Theme } from "./types/render.js";
import { computeColumnWindow, computeWindow } from "./virtualization.js";

interface GeometryLayoutOptions {
  sheet: () => Sheet;
  /** The active sheet's split as the grid shows it now, which can differ from the loaded one. */
  split: () => SheetSplit | null;
  activeSheet: () => SheetId;
  loadable: SheetwriteStore | null;
  theme: () => Theme;
  zoom: () => number;
  maxElementHeight: () => number;
}

/** The width of Excel's split bar between split panes, in CSS pixels. */
export const SPLIT_BAR_SIZE = 6;

/**
 * One axis of the sheet's panes. Frozen rows or columns are a leading (top or
 * left) pane that never scrolls; Excel's Split makes a leading pane that
 * scrolls on its own, with a split bar between it and the trailing pane.
 * Extents are screen pixels from the cells' edge; scrolls are content offsets.
 * An axis with one pane has `lead` 0, and every pane paints with
 * `screen = cells' edge + content offset - paint scroll`.
 */
export interface PaneAxis {
  /** Extent of the leading pane; 0 without one. */
  lead: number;
  /** Where the trailing pane starts: `lead`, plus the split bar of a split. */
  start: number;
  /** The leading pane scrolls on its own: a split, not frozen panes. */
  split: boolean;
  /** The leading pane's paint scroll: 0 for frozen panes. */
  leadScroll: number;
  /**
   * How far past the scroller's offset the trailing pane's edge shows:
   * frozen panes' extent, as the scrolled body starts below them; 0 for a
   * split, whose trailing pane can scroll back to the first row.
   */
  shift: number;
}

/** The trailing pane's paint scroll on `axis` when the scroller is at content offset `scroll`. */
export function trailingScroll(axis: PaneAxis, scroll: number): number {
  return scroll + axis.shift - axis.start;
}

/** A split's leading-pane scrolls and its active pane, which a sheet keeps while another shows. */
export interface SplitView {
  top: number;
  left: number;
  leadRowActive: boolean;
  leadColumnActive: boolean;
}

export interface GeometryPaintWindow {
  /** The trailing pane's rows, and its columns as positions among the visible ones. */
  rows: { start: number; end: number };
  columns: { start: number; end: number };
  /** The leading panes' rows and column positions; empty on an axis with one pane. */
  leadRows: { start: number; end: number };
  leadColumns: { start: number; end: number };
  rowPanes: PaneAxis;
  columnPanes: PaneAxis;
}

const NO_PANE = { start: 0, end: 0 } as const;

function assert_geometry_dimensions(row_count: number, column_count: number): void {
  // Snapshot row ceilings govern admission, not growth of an already-admitted sheet.
  if (!Number.isSafeInteger(row_count) || row_count < 0) {
    throw new SnapshotResourceError(
      "maxRowsPerSheet",
      DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet,
      row_count,
    );
  }
  if (column_count > DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxColumnsPerSheet) {
    throw new SnapshotResourceError(
      "maxColumnsPerSheet",
      DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxColumnsPerSheet,
      column_count,
    );
  }
}

/** Owns row/column indexes, scaled scrolling, viewport windows, and frozen-pane mapping. */
export class GeometryLayoutController {
  private row_index: OffsetIndex;
  private column_index: ColumnIndex;
  private visible_column_indices: number[];
  private scroll_scale: ScaledScroll;
  private row_tops_scratch = new Float64Array(0);
  private row_heights_scratch = new Float64Array(0);
  private row_tops_view = this.row_tops_scratch;
  private row_heights_view = this.row_heights_scratch;
  private row_geometry_length = 0;
  private preview_column = -1;
  private preview_width = 0;
  /** View row whose height a resize drag previews, or -1. */
  private preview_row = -1;
  /** A split's top and left panes scroll on their own: their content offsets. */
  private split_top = 0;
  private split_left = 0;
  /** Whether a split's active pane is the top one, and the left one. */
  private lead_row_active = false;
  private lead_column_active = false;
  private pane_version = 0;
  /** Reused by `rowPanes` and `columnPanes`, which run on every paint and pointer move. */
  private readonly row_axis: PaneAxis = {
    lead: 0,
    start: 0,
    split: false,
    leadScroll: 0,
    shift: 0,
  };
  private readonly column_axis: PaneAxis = {
    lead: 0,
    start: 0,
    split: false,
    leadScroll: 0,
    shift: 0,
  };

  previewColumnWidth(column: number, width: number): void {
    this.preview_column = column;
    this.preview_width = width;
    this.column_index.setWidth(column, width * this.options.zoom());
  }

  columnWidth(column: number): number {
    return this.preview_column === column
      ? this.preview_width
      : (this.options.sheet().columns[column]?.width ?? 0);
  }

  previewRowHeight(row: number, height: number): void {
    if (this.preview_row !== -1 && this.preview_row !== row) {
      this.row_index.setHeight(this.preview_row, this.committed_row_height(this.preview_row));
    }
    this.preview_row = row;
    this.row_index.setHeight(row, height * this.options.zoom());
  }

  clearResizePreview(): void {
    if (this.preview_column !== -1) {
      const column = this.preview_column;
      this.preview_column = -1;
      this.column_index.setWidth(column, this.columnWidth(column) * this.options.zoom());
    }
    if (this.preview_row !== -1) {
      const row = this.preview_row;
      this.preview_row = -1;
      this.row_index.setHeight(row, this.committed_row_height(row));
    }
  }

  constructor(
    private readonly options: GeometryLayoutOptions,
    viewportHeight: number,
  ) {
    const sheet = options.sheet();
    assert_geometry_dimensions(sheet.rowCount, sheet.columns.length);
    this.visible_column_indices = visibleColumns(sheet);
    this.column_index = build_column_index(sheet, this.visible_column_indices, options.zoom());
    this.row_index = this.create_row_index(
      sheet,
      options.loadable?.viewRowCount(options.activeSheet()) ?? sheet.rowCount,
    );
    this.scroll_scale = new ScaledScroll(
      this.row_index.totalHeight + options.theme().headerHeight,
      viewportHeight,
      options.maxElementHeight(),
    );
  }

  get columnIndices(): number[] {
    return this.visible_column_indices;
  }

  get rowCount(): number {
    return this.row_index.count;
  }

  firstColumn(): number {
    return this.visible_column_indices[0] ?? 0;
  }

  lastColumn(): number {
    return this.visible_column_indices[this.visible_column_indices.length - 1] ?? 0;
  }

  columnLeft(column: number): number {
    return this.column_index.leftOf(column);
  }

  columnAtX(contentX: number): number {
    return this.column_index.columnAtX(contentX);
  }

  nextVisibleColumn(column: number, direction: 1 | -1): number {
    const position = this.column_index.positionOf(column);
    if (position === -1) return column;
    const next = position + direction;
    if (next < 0 || next >= this.visible_column_indices.length) return column;
    return this.visible_column_indices[next]!;
  }

  /** Visible column before `column`, or -1 when it is hidden or the first one. */
  previousVisibleColumn(column: number): number {
    const position = this.column_index.positionOf(column);
    if (position <= 0) return -1;
    return this.visible_column_indices[position - 1] ?? -1;
  }

  rowAtOffset(contentY: number): number {
    return this.row_index.rowAtOffset(contentY).row;
  }

  rowOffset(row: number): number {
    return this.row_index.offsetOf(row);
  }

  rowHeight(row: number): number {
    return this.row_index.heightOf(row);
  }

  toContent(scrollTop: number): number {
    return this.scroll_scale.toContent(scrollTop);
  }

  toScroll(contentTop: number): number {
    return this.scroll_scale.toScroll(contentTop);
  }

  toDataRow(viewRow: number): number {
    return this.options.loadable?.dataRowAt(this.options.activeSheet(), viewRow) ?? viewRow;
  }

  toViewRow(dataRow: number): number | null {
    if (!this.options.loadable) return dataRow;
    return this.options.loadable.viewRowOf(this.options.activeSheet(), dataRow);
  }

  frozenRowCount(): number {
    const frozen = this.options.sheet().frozenRows ?? 0;
    return Math.max(0, Math.min(frozen, Math.max(0, this.row_index.count - 1)));
  }

  frozenColumnCount(): number {
    const frozen = this.options.sheet().frozenCols ?? 0;
    return Math.max(0, Math.min(frozen, Math.max(0, this.visible_column_indices.length - 1)));
  }

  frozenHeight(): number {
    const frozen = this.frozenRowCount();
    return frozen > 0 ? this.row_index.offsetOf(frozen) : 0;
  }

  frozenWidth(): number {
    const frozen = this.frozenColumnCount();
    if (frozen <= 0) return 0;
    const first_body_column = this.visible_column_indices[frozen];
    return first_body_column === undefined
      ? this.column_index.totalWidth
      : this.column_index.leftOf(first_body_column);
  }

  firstBodyColumn(): number {
    const frozen = this.frozenColumnCount();
    return frozen > 0 ? (this.visible_column_indices[frozen] ?? Number.MAX_SAFE_INTEGER) : 0;
  }

  /** The split the sheet shows: none while it has frozen panes, which take its place, as in Excel. */
  split(): SheetSplit | null {
    const split = this.options.split();
    if (split === null || this.frozenRowCount() > 0 || this.frozenColumnCount() > 0) return null;
    return split;
  }

  /** The panes along the rows: frozen rows, or a split's top pane. */
  rowPanes(): PaneAxis {
    const header = this.options.theme().headerHeight;
    const y = this.split()?.y ?? 0;
    return y > header
      ? split_axis(this.row_axis, y - header, this.split_top)
      : frozen_axis(this.row_axis, this.frozenHeight());
  }

  /** The panes along the columns: frozen columns, or a split's left pane. */
  columnPanes(): PaneAxis {
    const gutter = this.options.theme().rowHeaderWidth;
    const x = this.split()?.x ?? 0;
    return x > gutter
      ? split_axis(this.column_axis, x - gutter, this.split_left)
      : frozen_axis(this.column_axis, this.frozenWidth());
  }

  /**
   * Whether view row `row` places in the top pane where it needs one place,
   * such as the editor, the fill handle, a chart or a filter button: a frozen
   * row always. A split's panes can both show a row; it places in the active
   * pane, as in Excel, unless only the other pane shows it. `contentTop` is
   * the scroller's content offset.
   */
  rowInLead(row: number, contentTop: number): boolean {
    const axis = this.rowPanes();
    if (axis.lead <= 0) return false;
    if (!axis.split) return row < this.frozenRowCount();
    const top = this.row_index.offsetOf(row);
    return places_in_lead(
      this.lead_row_active,
      axis,
      top,
      top + this.row_index.heightOf(row),
      contentTop,
    );
  }

  /** Whether `column` places in the left pane; see {@link rowInLead}. */
  columnInLead(column: number, scrollLeft: number): boolean {
    const axis = this.columnPanes();
    if (axis.lead <= 0) return false;
    if (!axis.split) return column < this.firstBodyColumn();
    return places_in_lead(
      this.lead_column_active,
      axis,
      this.column_index.leftOf(column),
      this.column_index.leftOf(column + 1),
      scrollLeft,
    );
  }

  /** Make the split pane at viewport point `x`, `y` the active one, as a click in it does in Excel. */
  activatePaneAt(x: number, y: number): void {
    const theme = this.options.theme();
    const rows = this.rowPanes();
    const columns = this.columnPanes();
    const lead_row_active =
      rows.split && y >= theme.headerHeight
        ? y - theme.headerHeight < rows.lead
        : this.lead_row_active;
    const lead_column_active =
      columns.split && x >= theme.rowHeaderWidth
        ? x - theme.rowHeaderWidth < columns.lead
        : this.lead_column_active;
    if (
      lead_row_active === this.lead_row_active &&
      lead_column_active === this.lead_column_active
    ) {
      return;
    }
    this.lead_row_active = lead_row_active;
    this.lead_column_active = lead_column_active;
    this.pane_version += 1;
  }

  /** Whether a split's top pane, not its bottom one, is the active pane. */
  isLeadRowActive(): boolean {
    return this.lead_row_active;
  }

  /** Whether a split's left pane, not its right one, is the active pane. */
  isLeadColumnActive(): boolean {
    return this.lead_column_active;
  }

  /** Bumped whenever a split's pane scrolls or its active pane changes, so overlays repaint. */
  paneVersion(): number {
    return this.pane_version;
  }

  /** The split's pane scrolls and active pane, to keep while another sheet shows. */
  splitView(): SplitView {
    return {
      top: this.split_top,
      left: this.split_left,
      leadRowActive: this.lead_row_active,
      leadColumnActive: this.lead_column_active,
    };
  }

  /** Restore a kept {@link splitView}; null starts a split's panes at the top and left, the trailing one active. */
  restoreSplitView(view: SplitView | null): void {
    this.split_top = view?.top ?? 0;
    this.split_left = view?.left ?? 0;
    this.lead_row_active = view?.leadRowActive ?? false;
    this.lead_column_active = view?.leadColumnActive ?? false;
    this.pane_version += 1;
  }

  /** Scroll a split's top pane to content offset `top`, kept inside the sheet; whether it moved. */
  scrollLeadRows(top: number): boolean {
    const limit = Math.max(0, this.row_index.totalHeight - this.rowPanes().lead);
    const next = Math.max(0, Math.min(limit, top));
    if (next === this.split_top) return false;
    this.split_top = next;
    this.pane_version += 1;
    return true;
  }

  /** Scroll a split's left pane to content offset `left`; see {@link scrollLeadRows}. */
  scrollLeadColumns(left: number): boolean {
    const limit = Math.max(0, this.column_index.totalWidth - this.columnPanes().lead);
    const next = Math.max(0, Math.min(limit, left));
    if (next === this.split_left) return false;
    this.split_left = next;
    this.pane_version += 1;
    return true;
  }

  /** The paint scroll of the pane view row `row` places in (see {@link rowInLead}). */
  rowPaneScroll(row: number, contentTop: number): number {
    const axis = this.rowPanes();
    return this.rowInLead(row, contentTop) ? axis.leadScroll : trailingScroll(axis, contentTop);
  }

  /** The paint scroll of the pane `column` places in. */
  columnPaneScroll(column: number, scrollLeft: number): number {
    const axis = this.columnPanes();
    return this.columnInLead(column, scrollLeft)
      ? axis.leadScroll
      : trailingScroll(axis, scrollLeft);
  }

  /** The screen top of view row `row`, in the pane it places in. */
  screenRowTop(row: number, contentTop: number): number {
    return this.paneRowTop(row, this.rowPaneScroll(row, contentTop));
  }

  /** The screen left of `column`, in the pane it places in. */
  screenColumnLeft(column: number, scrollLeft: number): number {
    return this.paneColumnLeft(column, this.columnPaneScroll(column, scrollLeft));
  }

  /** The screen top of view row `row` in a pane that paints with `scroll` (see {@link PaneAxis}). */
  paneRowTop(row: number, scroll: number): number {
    return this.options.theme().headerHeight + this.row_index.offsetOf(row) - scroll;
  }

  /** The screen left of `column` in a pane that paints with `scroll`. */
  paneColumnLeft(column: number, scroll: number): number {
    return this.options.theme().rowHeaderWidth + this.column_index.leftOf(column) - scroll;
  }

  rangeRect(
    range: Range,
    contentTop: number,
    scrollLeft: number,
  ): {
    x: number;
    y: number;
    w: number;
    h: number;
  } {
    return {
      x: this.screenColumnLeft(range.start.col, scrollLeft),
      y: this.screenRowTop(range.start.row, contentTop),
      w: this.column_index.leftOf(range.end.col + 1) - this.column_index.leftOf(range.start.col),
      h: this.row_index.offsetOf(range.end.row + 1) - this.row_index.offsetOf(range.start.row),
    };
  }

  /** The content offset under viewport `screenY`, in the pane it falls in; a split bar counts as the trailing pane's edge. */
  pointerContentY(screenY: number, scrollTop: number): number {
    return pane_content(
      this.rowPanes(),
      Math.max(0, screenY - this.options.theme().headerHeight),
      this.scroll_scale.toContent(scrollTop),
    );
  }

  /** The content offset under viewport `screenX`; see {@link pointerContentY}. */
  pointerContentX(screenX: number, scrollLeft: number): number {
    return pane_content(
      this.columnPanes(),
      screenX - this.options.theme().rowHeaderWidth,
      scrollLeft,
    );
  }

  paintWindow(
    contentTop: number,
    scrollLeft: number,
    bodyHeight: number,
    cellViewportWidth: number,
    overscan: number,
  ): GeometryPaintWindow {
    const row_panes = this.rowPanes();
    const frozen_rows = this.frozenRowCount();
    const raw_rows = computeWindow(
      this.row_index,
      contentTop + row_panes.shift,
      Math.max(0, bodyHeight - row_panes.start),
      overscan,
    );
    return {
      rows:
        frozen_rows > 0
          ? {
              start: Math.max(raw_rows.start, frozen_rows),
              end: Math.max(raw_rows.end, frozen_rows),
            }
          : raw_rows,
      columns: this.columnWindow(scrollLeft, cellViewportWidth, overscan),
      leadRows: this.leadRowWindow(bodyHeight, overscan),
      leadColumns: this.leadColumnWindow(cellViewportWidth, overscan),
      rowPanes: row_panes,
      columnPanes: this.columnPanes(),
    };
  }

  /** The top pane's rows: the frozen ones, or the rows a split's top pane shows. */
  leadRowWindow(bodyHeight: number, overscan: number): { start: number; end: number } {
    const axis = this.rowPanes();
    if (axis.lead <= 0) return NO_PANE;
    if (!axis.split) return { start: 0, end: this.frozenRowCount() };
    return computeWindow(
      this.row_index,
      axis.leadScroll,
      Math.min(axis.lead, Math.max(0, bodyHeight)),
      overscan,
    );
  }

  /** The left pane's column positions; see {@link leadRowWindow}. */
  leadColumnWindow(cellViewportWidth: number, overscan: number): { start: number; end: number } {
    const axis = this.columnPanes();
    if (axis.lead <= 0) return NO_PANE;
    if (!axis.split) return { start: 0, end: this.frozenColumnCount() };
    return computeColumnWindow(
      this.column_index,
      axis.leadScroll,
      Math.min(axis.lead, Math.max(0, cellViewportWidth)),
      overscan,
    );
  }

  columnWindow(
    scrollLeft: number,
    cellViewportWidth: number,
    overscan: number,
  ): { start: number; end: number } {
    const axis = this.columnPanes();
    const frozen_columns = this.frozenColumnCount();
    const raw_columns = computeColumnWindow(
      this.column_index,
      scrollLeft + axis.shift,
      Math.max(0, cellViewportWidth - axis.start),
      overscan,
    );
    return frozen_columns > 0
      ? {
          start: Math.max(raw_columns.start, frozen_columns),
          end: Math.max(raw_columns.end, frozen_columns),
        }
      : raw_columns;
  }

  visibleRowWindow(
    contentTop: number,
    viewportHeight: number,
    overscan: number,
  ): {
    start: number;
    end: number;
  } {
    return computeWindow(
      this.row_index,
      contentTop,
      Math.max(0, viewportHeight - this.options.theme().headerHeight),
      overscan,
    );
  }

  /** The first row and column the trailing pane shows: the scrolled body's top-left cell. */
  viewportAnchor(contentTop: number, scrollLeft: number): { row: number; col: number } {
    return {
      row: this.row_index.rowAtOffset(contentTop + this.rowPanes().shift).row,
      col: this.column_index.columnAtX(scrollLeft + this.columnPanes().shift),
    };
  }

  rowGeometry(window: { start: number; end: number }): {
    rowTops: Float64Array;
    rowHeights: Float64Array;
  } | null {
    const sheet = this.options.sheet();
    if (this.preview_row === -1 && (!sheet.rowHeights || sheet.rowHeights.size === 0)) return null;

    const count = Math.max(0, window.end - window.start);
    if (this.row_tops_scratch.length < count) {
      this.row_tops_scratch = new Float64Array(count);
      this.row_heights_scratch = new Float64Array(count);
    }
    if (this.row_geometry_length !== count) {
      this.row_tops_view = this.row_tops_scratch.subarray(0, count);
      this.row_heights_view = this.row_heights_scratch.subarray(0, count);
      this.row_geometry_length = count;
    }

    let top = this.row_index.offsetOf(window.start);
    for (let index = 0; index < count; index++) {
      const height = this.row_index.heightOf(window.start + index);
      this.row_tops_scratch[index] = top;
      this.row_heights_scratch[index] = height;
      top += height;
    }
    return { rowTops: this.row_tops_view, rowHeights: this.row_heights_view };
  }

  /** Row geometry for the top pane's `window` of rows, like {@link rowGeometry} in its own arrays. */
  leadRowGeometry(window: { start: number; end: number }): {
    rowTops: Float64Array;
    rowHeights: Float64Array;
  } | null {
    const count = window.end - window.start;
    if (count <= 0 || (this.preview_row === -1 && !this.options.sheet().rowHeights?.size)) {
      return null;
    }
    assert_geometry_dimensions(count, 0);
    let row_tops: Float64Array;
    let row_heights: Float64Array;
    try {
      row_tops = new Float64Array(count);
      row_heights = new Float64Array(count);
    } catch (error) {
      if (!(error instanceof RangeError)) throw error;
      throw new SnapshotResourceError(
        "maxRowsPerSheet",
        DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet,
        count,
        { cause: error },
      );
    }
    let top = this.row_index.offsetOf(window.start);
    for (let index = 0; index < count; index++) {
      const height = this.row_index.heightOf(window.start + index);
      row_tops[index] = top;
      row_heights[index] = height;
      top += height;
    }
    return { rowTops: row_tops, rowHeights: row_heights };
  }

  rebuildRows(
    rowCount = this.options.loadable?.viewRowCount(this.options.activeSheet()) ??
      this.options.sheet().rowCount,
  ): void {
    const sheet = this.options.sheet();
    assert_geometry_dimensions(rowCount, sheet.columns.length);
    this.row_index = this.create_row_index(sheet, rowCount);
  }

  /** Apply the committed heights of `dataRows` to the row index without rebuilding it. */
  updateRowHeights(dataRows: readonly number[]): void {
    if (dataRows.length === 1) {
      const view_row = this.toViewRow(dataRows[0] ?? -1);
      if (view_row !== null)
        this.row_index.setHeight(view_row, this.committed_row_height(view_row));
      return;
    }
    const row_heights = this.options.sheet().rowHeights;
    const { rows, heights } = this.committed_heights(
      dataRows.map((data_row) => [data_row, row_heights?.get(data_row)] as const),
      dataRows.length,
      this.row_index.count,
    );
    this.row_index.setHeights(rows, heights);
  }

  rebuildColumns(): void {
    const sheet = this.options.sheet();
    assert_geometry_dimensions(sheet.rowCount, sheet.columns.length);
    this.visible_column_indices = visibleColumns(sheet);
    const widths = new Float64Array(this.visible_column_indices.length);
    for (let i = 0; i < this.visible_column_indices.length; i++) {
      const column = this.visible_column_indices[i];
      if (column !== undefined) widths[i] = this.columnWidth(column) * this.options.zoom();
    }
    this.column_index = new ColumnIndex(this.visible_column_indices, widths);
  }

  /** Content offset of the first row that starts at or below `contentY`. */
  rowStartFrom(contentY: number): number {
    const row = this.row_index.rowAtOffset(contentY).row;
    const top = this.row_index.offsetOf(row);
    return top >= contentY ? top : this.row_index.offsetOf(row + 1);
  }

  /**
   * Content offset of the first visible column that starts at or right of
   * `contentX`; the last visible column's left when none does.
   */
  columnStartFrom(contentX: number): number {
    const column = this.column_index.columnAtX(contentX);
    const left = this.column_index.leftOf(column);
    if (left >= contentX) return left;
    const next = this.nextVisibleColumn(column, 1);
    return next === column ? left : this.column_index.leftOf(next);
  }

  /**
   * The scroller's content size, for a viewport `viewportHeight` tall whose
   * scroller shows `clientWidth` × `clientHeight`. A scroll into view stops
   * on a column and row boundary, so past the last column and row the extent
   * keeps the room that takes: less than one column and one row.
   */
  layoutSize(
    viewportHeight: number,
    clientWidth: number,
    clientHeight: number,
  ): { width: number; height: number } {
    const theme = this.options.theme();
    const total_width = this.column_index.totalWidth;
    const total_height = this.row_index.totalHeight;
    const columns = this.columnPanes();
    const rows = this.rowPanes();
    // Where the scrolling body starts when the last column or row ends at the
    // scroller's edge, and the boundary at or past it a scroll into view uses.
    const last_left = total_width - Math.max(0, clientWidth - theme.rowHeaderWidth - columns.start);
    const last_top = total_height - Math.max(0, clientHeight - theme.headerHeight - rows.start);
    const width_room =
      last_left > columns.shift ? Math.max(0, this.columnStartFrom(last_left) - last_left) : 0;
    const height_room =
      last_top > rows.shift ? Math.max(0, this.rowStartFrom(last_top) - last_top) : 0;
    // A split's trailing pane starts past the top or left pane but scrolls back
    // to the first row or column, so the scroller is longer by that much.
    this.scroll_scale.update(
      total_height + theme.headerHeight + height_room + rows.start - rows.shift,
      viewportHeight,
      this.options.maxElementHeight(),
    );
    return {
      width: total_width + theme.rowHeaderWidth + width_room + columns.start - columns.shift,
      height: this.scroll_scale.sizerHeight,
    };
  }

  private create_row_index(sheet: Sheet, row_count: number): OffsetIndex {
    const index = new OffsetIndex(row_count, this.options.theme().rowHeight);
    const row_heights = sheet.rowHeights;
    if (row_heights && row_heights.size > 0) {
      const { rows, heights } = this.committed_heights(row_heights, row_heights.size, row_count);
      index.load(rows, heights);
    }
    return index;
  }

  /**
   * View rows, ascending and distinct, and zoomed heights of the committed
   * `[dataRow, height]` pairs whose view rows fall below `row_count`. `size`
   * bounds how many pairs there are. Pairs that arrive in view order, as a
   * loaded sheet's do without a view, skip the sort.
   */
  private committed_heights(
    entries: Iterable<readonly [dataRow: number, height: number | undefined]>,
    size: number,
    row_count: number,
  ): { rows: Int32Array<ArrayBuffer>; heights: Float64Array<ArrayBuffer> } {
    const zoom = this.options.zoom();
    const default_height = this.options.theme().rowHeight;
    const view_rows = new Int32Array(size);
    const heights = new Float64Array(size);
    let count = 0;
    let ascending = true;
    for (const [data_row, height] of entries) {
      const view_row = this.toViewRow(data_row);
      if (view_row === null || view_row >= row_count) continue;
      if (count > 0 && view_row <= (view_rows[count - 1] ?? -1)) ascending = false;
      view_rows[count] = view_row;
      heights[count] = height === undefined ? default_height : height * zoom;
      count++;
    }
    if (ascending)
      return { rows: view_rows.subarray(0, count), heights: heights.subarray(0, count) };
    // A view row comes from one data row, so equal view rows carry equal heights.
    const order = Uint32Array.from({ length: count }, (_, position) => position).sort(
      (a, b) => (view_rows[a] ?? 0) - (view_rows[b] ?? 0),
    );
    const sorted_rows = new Int32Array(count);
    const sorted_heights = new Float64Array(count);
    let unique = 0;
    for (const position of order) {
      const view_row = view_rows[position] ?? 0;
      if (unique > 0 && sorted_rows[unique - 1] === view_row) continue;
      sorted_rows[unique] = view_row;
      sorted_heights[unique] = heights[position] ?? default_height;
      unique++;
    }
    return { rows: sorted_rows.subarray(0, unique), heights: sorted_heights.subarray(0, unique) };
  }

  /** Committed height of view row `row` at the current zoom. */
  private committed_row_height(row: number): number {
    const height = this.options.sheet().rowHeights?.get(this.toDataRow(row));
    return height === undefined ? this.options.theme().rowHeight : height * this.options.zoom();
  }
}

function build_column_index(
  sheet: Sheet,
  column_indices: readonly number[],
  zoom: number,
): ColumnIndex {
  const widths = new Array<number>(column_indices.length);
  for (let index = 0; index < column_indices.length; index++) {
    const column = column_indices[index]!;
    widths[index] = (sheet.columns[column]?.width ?? 0) * zoom;
  }
  return new ColumnIndex(column_indices, widths);
}

function split_axis(axis: PaneAxis, lead: number, lead_scroll: number): PaneAxis {
  axis.lead = lead;
  axis.start = lead + SPLIT_BAR_SIZE;
  axis.split = true;
  axis.leadScroll = lead_scroll;
  axis.shift = 0;
  return axis;
}

function frozen_axis(axis: PaneAxis, extent: number): PaneAxis {
  axis.lead = extent;
  axis.start = extent;
  axis.split = false;
  axis.leadScroll = 0;
  axis.shift = extent;
  return axis;
}

/**
 * Whether a run from content offset `start` to `end` places in a split's
 * leading pane on `axis`: in the active pane while it shows there or in
 * neither, else where it shows. The trailing pane's far edge is not known
 * here, so it counts as showing every run past its near edge, `scroll`.
 */
function places_in_lead(
  is_lead_active: boolean,
  axis: PaneAxis,
  start: number,
  end: number,
  scroll: number,
): boolean {
  const lead_shows = end > axis.leadScroll && start < axis.leadScroll + axis.lead;
  const trailing_shows = end > scroll + axis.shift;
  return is_lead_active ? lead_shows || !trailing_shows : lead_shows && !trailing_shows;
}

/**
 * The content offset at `offset` past the cells' edge: in the leading pane,
 * or else the trailing one, where a split bar counts as its edge. Without a
 * leading pane, an offset before the edge maps before the scrolled content.
 */
function pane_content(axis: PaneAxis, offset: number, scroll: number): number {
  if (axis.lead > 0 && offset < axis.lead) return offset + axis.leadScroll;
  const trailing = axis.split ? Math.max(offset, axis.start) : offset;
  return trailing - axis.start + scroll + axis.shift;
}
