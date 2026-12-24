import { EXCEL_COLUMNS } from "./defined-name.js";
import type { GeometryLayoutController, SplitView } from "./geometry-layout-controller.js";
import { ZOOM_MAX, ZOOM_MIN } from "./grid-constants.js";
import { selectionCell } from "./selection.js";
import type { CellAddress, Selection, SheetId } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";
import type { GridViewState, ScrollPosition, SheetViewState } from "./types/view-state.js";
import { mapSelection, parseViewState, SCROLL_START } from "./view-state.js";

/** What a sheet showed when another sheet took its place. */
export interface SheetView {
  /** In sheet rows, so rows hidden or shown while the sheet was away keep it. */
  selection: Selection | null;
  active: CellAddress | null;
  scroll: ScrollPosition;
  split: SplitView;
}

export interface ViewStateControllerDeps {
  geometry: () => GeometryLayoutController;
  scroller: () => HTMLElement;
  activeSheet: () => SheetId;
  /** The active sheet. */
  sheet: () => Sheet;
  sheetById: (id: SheetId) => Sheet | null;
  zoom: () => number;
  toViewRow: (dataRow: number) => number | null;
  toDataRow: (viewRow: number) => number;
  nearestShownRow: (row: number, direction: 1 | -1) => number | null;
  selection: () => Selection | null;
  activeCell: () => CellAddress | null;
  setActiveSheet: (id: SheetId) => void;
  setZoom: (zoom: number) => void;
  setSelection: (selection: Selection | null) => void;
  /** The scroller moved: load and paint what now shows. */
  scrolled: () => void;
  /** Widens the active sheet until column `col` shows, if a sheet can have it. */
  reachColumn: (col: number) => void;
}

/**
 * Each sheet's selection, scroll and zoom, kept while another sheet shows, as
 * in Excel, and given out and taken back whole as a `GridViewState`.
 */
export class ViewStateController {
  /** The sheets shown since the workbook opened, other than the active one. */
  readonly views = new Map<SheetId, SheetView>();
  /** The zoom each sheet was set to here. */
  readonly zooms = new Map<SheetId, number>();

  constructor(private readonly deps: ViewStateControllerDeps) {}

  /** Forget every sheet's view, as a new workbook does. */
  clear(): void {
    this.views.clear();
    this.zooms.clear();
  }

  /** Keep the active sheet's view while `split` and another sheet show. */
  leave(split: SplitView): void {
    this.views.set(this.deps.activeSheet(), {
      selection: this.sheet_selection(),
      active: this.deps.activeCell(),
      scroll: this.scrollPosition(),
      split,
    });
  }

  /** The split view `id` was left with, else none (a new object each call). */
  split(id: SheetId): SplitView {
    return (
      this.views.get(id)?.split ?? {
        top: 0,
        left: 0,
        leadRowActive: false,
        leadColumnActive: false,
      }
    );
  }

  /** The zoom `id` shows at: the one it was zoomed to here, else the one it was saved with. */
  savedZoom(id: SheetId): number {
    const saved = this.deps.sheetById(id)?.zoom;
    return this.zooms.get(id) ?? Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, saved ?? 1));
  }

  scrollPosition(): ScrollPosition {
    const { geometry, zoom, scroller } = this.deps;
    const layout = geometry();
    const anchor = layout.scrollAnchor(
      layout.toContent(scroller().scrollTop),
      layout.scrollLeftOf(scroller()),
    );
    const col = { col: anchor.col, colOffset: anchor.colOffset / zoom() };
    if (layout.rowCount === 0) return { ...SCROLL_START, ...col };
    return { row: this.deps.toDataRow(anchor.row), rowOffset: anchor.rowOffset / zoom(), ...col };
  }

  /** `scrollTo`, then load and paint what shows there. */
  setScrollPosition(position: ScrollPosition): void {
    this.scrollTo(position);
    this.deps.scrolled();
  }

  /** Scroll the trailing panes to `position` (see `ScrollPosition`), clamped to the sheet. */
  scrollTo(position: ScrollPosition = SCROLL_START): void {
    const layout = this.deps.geometry();
    const zoom = this.deps.zoom();
    const has_rows = layout.rowCount > 0;
    // A row hidden (by hand, a collapsed group or a filter) since the save
    // leaves the view at the top of the next row that shows, as in Excel.
    const shown = has_rows && this.deps.toViewRow(position.row) !== null;
    layout.scrollToAnchor(
      this.deps.scroller(),
      has_rows ? this.shown_row(position.row) : null,
      position.col,
      shown ? position.rowOffset * zoom : 0,
      position.colOffset * zoom,
    );
  }

  viewState(): GridViewState {
    const active = this.deps.activeSheet();
    const sheets: SheetViewState[] = [];
    for (const [sheet, view] of this.views) {
      if (sheet === active || !this.deps.sheetById(sheet)) continue;
      const { selection, scroll } = structuredClone(view);
      sheets.push({ sheet, selection, scroll, zoom: this.savedZoom(sheet) });
    }
    sheets.push({
      sheet: active,
      selection: this.sheet_selection(),
      scroll: this.scrollPosition(),
      zoom: this.deps.zoom(),
    });
    return { version: 1, activeSheet: active, sheets };
  }

  restore(value: GridViewState): void {
    const state = parseViewState(value);
    const shown = (id: SheetId): Sheet | null => {
      const sheet = this.deps.sheetById(id);
      return sheet && (sheet.visibility ?? "visible") === "visible" ? sheet : null;
    };
    if (shown(state.activeSheet)) this.deps.setActiveSheet(state.activeSheet);
    for (const view of state.sheets) {
      const sheet = shown(view.sheet);
      if (!sheet) continue;
      const zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, view.zoom));
      if (view.sheet === this.deps.activeSheet()) {
        this.deps.setZoom(zoom);
        this.deps.setSelection(this.viewSelection(view.selection));
        this.setScrollPosition(view.scroll);
        continue;
      }
      // Another sheet takes it as its view when it next shows (see `viewSelection`),
      // which clamps its columns to the grid's last column, as Excel does.
      const last_row = Math.max(0, sheet.rowCount - 1);
      const selection =
        view.selection &&
        mapSelection(
          view.selection,
          view.sheet,
          (row) => Math.min(row, last_row),
          (col) => Math.min(col, EXCEL_COLUMNS - 1),
        );
      this.views.set(view.sheet, {
        selection,
        active: selectionCell(selection),
        scroll: view.scroll,
        split: this.split(view.sheet),
      });
      this.zooms.set(view.sheet, zoom);
    }
  }

  /** `selection`, with sheet rows, on the active sheet: each row as the nearest that shows. */
  viewSelection(selection: Selection | null): Selection | null {
    const layout = this.deps.geometry();
    if (selection === null || layout.rowCount === 0) return null;
    this.deps.reachColumn(selectionCell(selection)?.col ?? 0);
    const first = layout.firstColumn();
    const last = layout.lastColumn();
    return mapSelection(
      selection,
      this.deps.activeSheet(),
      (row) => this.shown_row(row),
      (col) => Math.min(last, Math.max(first, col)),
    );
  }

  /** The active sheet's selection with sheet rows, which hidden, sorted or filtered rows leave alone. */
  private sheet_selection(): Selection | null {
    const selection = this.deps.selection();
    return (
      selection &&
      mapSelection(selection, this.deps.activeSheet(), this.deps.toDataRow, (col) => col)
    );
  }

  /** The view row that shows sheet row `row`, or the nearest one that shows; 0 without one. */
  private shown_row(row: number): number {
    const clamped = Math.min(row, Math.max(0, this.deps.sheet().rowCount - 1));
    return (
      this.deps.toViewRow(clamped) ??
      this.deps.nearestShownRow(clamped, 1) ??
      this.deps.nearestShownRow(clamped, -1) ??
      0
    );
  }
}
