// `ReadWindowController`: what each frame reads and paints. It plans the
// window of rows and columns in view, asks the store and the datasource for
// the cells it lacks, and schedules the frame that paints them. Its state is
// the last window read and painted, so a frame that changes nothing is
// skipped. Created by `GridImpl`; Format Cells and the format previews map
// cells to the painted window with its `PaintedWindowTransform`.

import type { AriaMirror } from "./aria-mirror.js";
import {
  intersectingMerges,
  type MergeRect,
  prepareMergeIndex,
  themeFontSize,
} from "./canvas-paint.js";
import { LOADING_VALUE } from "./cell-error.js";
import type { DatasourceController } from "./datasource-controller.js";
import type { DomMergeAnchorRequest, DomOverlay } from "./dom-overlay.js";
import { haveEngineFamiliesFailed, isEngineTrap } from "./engine.js";
import { trailingScroll, type GeometryLayoutController } from "./geometry-layout-controller.js";
import type { OverlayPainter } from "./overlay-painter.js";
import { scheduleFrame } from "./scope.js";
import { withHiddenStarts } from "./shown-merges.js";
import { storeEngine } from "./store/engine-registry.js";
import { trial } from "./store/view-trial.js";
import { KIND_ERROR, KIND_STRING, NO_STRING } from "./store/wire-tags.js";
import type { CellScalar, Column } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type {
  FilterHeaderSpan,
  PanePaint,
  Renderer,
  RowChecks,
  Theme,
  Viewport,
} from "./types/render.js";
import type { PaintedWindow, Store, VisibleWindowView } from "./types/store.js";
import { withNumberTexts } from "./window-numbers.js";

interface CellCoordinate {
  readonly row: number;
  readonly col: number;
}

const FORMULA_CLOSURE_MAX_CELLS = 32_768;
const EMPTY_BANDS = new Uint32Array(0);

/** True when a sorted array holds a value inside the inclusive span. */
function sorted_has_value_in(values: Uint32Array, start: number, end: number): boolean {
  let low = 0;
  let high = values.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if ((values[middle] ?? 0) < start) low = middle + 1;
    else high = middle;
  }
  return low < values.length && (values[low] ?? 0) <= end;
}

/**
 * `view` with the cells at `indices` encoded as `#GETTING_DATA` in its raw arrays
 * too, the way the engine encodes a formula error: a local string. The worker
 * renderer paints from the raw arrays, not from `values`. The arrays are
 * copied, since the store reuses them for its next window.
 */
function encode_loading_cells(
  view: VisibleWindowView,
  indices: readonly number[],
): VisibleWindowView {
  const {
    valueKinds: value_kinds,
    stringPoolIds: string_pool_ids,
    stringLocalIds: string_local_ids,
  } = view;
  if (!value_kinds || !string_pool_ids || !string_local_ids) return view;

  const kinds = value_kinds.slice();
  const pool_ids = string_pool_ids.slice();
  const local_ids = string_local_ids.slice();
  const local_strings = [...(view.localStrings ?? []), LOADING_VALUE];
  const loading_id = local_strings.length - 1;
  for (const index of indices) {
    kinds[index] = KIND_STRING;
    pool_ids[index] = NO_STRING;
    local_ids[index] = loading_id;
  }

  return {
    ...view,
    valueKinds: kinds,
    stringPoolIds: pool_ids,
    stringLocalIds: local_ids,
    localStrings: local_strings,
  };
}

/**
 * `view` with each `#GETTING_DATA` marked as an error, which paints its text
 * instead of the loading bar: the code it waits for can't be loaded for now.
 */
function without_loading_bars(view: VisibleWindowView): VisibleWindowView {
  const { values, valueKinds: value_kinds } = view;
  if (!value_kinds) return view;

  let kinds: Uint8Array | undefined;
  for (let index = 0; index < values.length; index++) {
    if (values[index] !== LOADING_VALUE) continue;

    kinds ??= value_kinds.slice();
    kinds[index] = KIND_ERROR;
  }
  return kinds ? { ...view, valueKinds: kinds } : view;
}

/**
 * Backing rows and columns of the painted window, including overscan and frozen
 * panes. Built once per transaction so each patch costs two binary searches.
 */
export class PaintedCells {
  constructor(
    private readonly sheet: SheetId,
    private readonly rows: Uint32Array,
    private readonly cols: Uint32Array,
  ) {}

  /** Corners are passed separately so a single-cell edit needs no range object. */
  intersects(sheet: SheetId, start: CellCoordinate, end: CellCoordinate): boolean {
    return (
      sheet === this.sheet &&
      sorted_has_value_in(this.cols, Math.min(start.col, end.col), Math.max(start.col, end.col)) &&
      sorted_has_value_in(this.rows, Math.min(start.row, end.row), Math.max(start.row, end.row))
    );
  }
}

/** Where the last paint showed the sheet, in the units `scrollToCell` compares. */
export interface PaintedView {
  /** The scroller's top, in content space. */
  readonly contentTop: number;
  readonly scrollLeft: number;
  /** The scroller's client area, which leaves out classic scrollbars. */
  readonly scrollerWidth: number;
  readonly scrollerHeight: number;
}

/** Turns a window the store read into the window the grid paints. */
export type PaintedWindowTransform = (view: VisibleWindowView) => VisibleWindowView;

export interface ReadWindowControllerOptions {
  renderer: () => Renderer;
  /** Row header labels for view rows `rows`, or undefined when they are the view positions. */
  rowNumbers: (rows: { start: number; end: number }) => Uint32Array | undefined;
  /** The sheet rows whose numbers show a filtered list, or undefined without a filter. */
  filteredRows: () => { start: number; end: number } | undefined;
  /** The header cells in view with a filter button, or undefined without one. */
  filterHeaders: () => readonly FilterHeaderSpan[] | undefined;
  /** The row selection column's boxes for view rows `rows`, or undefined while it is off. */
  rowChecks: (rows: { start: number; end: number }) => RowChecks | undefined;
  domOverlay: DomOverlay;
  overlayPainter: OverlayPainter;
  ariaMirror: AriaMirror;
  geometry: GeometryLayoutController;
  datasource: DatasourceController;
  datasourceEnabled?: boolean;
  store: Store;
  activeSheet: () => SheetId;
  theme: () => Theme;
  overscan: () => number;
  zoom: () => number;
  storeEpoch: () => number;
  viewportHeight: () => number;
  viewportWidth: () => number;
  datasourceColumnCount?: () => number;
  scrollTop: () => number;
  scrollLeft: () => number;
  /** The scroller's client area, read with the viewport size when a frame paints. */
  scrollerWidth: () => number;
  scrollerHeight: () => number;
  repositionEditor: (contentTop: number, scrollLeft: number) => void;
  emitScroll: (event: {
    scrollTop: number;
    scrollLeft: number;
    firstRow: number;
    lastRow: number;
    firstVisibleColumn: number | null;
    lastVisibleColumn: number | null;
  }) => void;
  /** Receives a WASM trap from a frame's engine reads; without it the trap is rethrown. */
  onEngineTrap?: (cause: unknown) => void;
  /** The table and PivotTable styles drawn under the cells' own (`region-styles.ts`); null for none. */
  regionStyles?: () => PaintedWindowTransform | null;
  /** The merges in a window of view rows whose first cell is hidden. */
  hiddenStartsIn: (
    rows: { readonly start: number; readonly end: number },
    cols: readonly number[],
  ) => readonly MergeRect[];
  /** A change to each window before it paints, such as the Format Cells preview; null for none. */
  previewWindow?: () => PaintedWindowTransform | null;
}

/** Owns paint/read plans, hydration demand, formula closure and residency. */
export class ReadWindowController {
  private cancel_scheduled_frame: (() => void) | null = null;
  private paint_invalidation_epoch = 0;
  private data_invalidation_epoch = 0;
  private column_window_start = -1;
  private column_window_end = -1;
  private windowed_column_indices: readonly number[] = [];
  private datasource_column_indices: readonly number[] = [];
  /** The leading column positions the datasource demand last took in. */
  private datasource_lead_start = -1;
  private datasource_lead_end = -1;
  private column_window_revision = 0;
  private last_data_sheet: SheetId | null = null;
  private last_data_row_start = 0;
  private last_data_row_end = 0;
  private last_data_column_window_revision = 0;
  private last_data_store_epoch = 0;
  private last_data_invalidation_epoch = 0;
  private last_data_lead_row_start = 0;
  private last_data_lead_row_end = 0;
  private last_data_lead_column_start = 0;
  private last_data_lead_column_end = 0;
  private last_paint_content_top = 0;
  private last_paint_scroll_left = 0;
  private last_paint_client_width = 0;
  private last_paint_client_height = 0;
  private last_paint_invalidation_epoch = 0;
  private last_paint_lead_height = 0;
  private last_paint_lead_width = 0;
  private last_paint_lead_top = 0;
  private last_paint_lead_left = 0;
  private last_paint_zoom = 0;
  private last_paint_scroller_width = 0;
  private last_paint_scroller_height = 0;
  /** The scroller scrolled or resized since the last paint. */
  private viewport_moved = true;
  private last_paint_view: PaintedWindow | null = null;
  private cached_pane_views: PaintedWindow[] = [];
  private columns: readonly Column[] = [];
  /** The columns whose formats and widths the kept windows' number texts follow. */
  private numbered_columns: readonly Column[] = this.columns;
  /** The one view the mirror reads without frozen panes, reused across paints. */
  private readonly mirror_views: PaintedWindow[] = [];
  private readonly pane_value_pools: CellScalar[][] = [];
  private cached_dom_merge_anchor_views: VisibleWindowView[] = [];
  private readonly dom_merge_anchor_value_pools: CellScalar[][] = [];
  private readonly dom_merge_source_views: VisibleWindowView[] = [];
  private main_view_value_pool: CellScalar[] = [];
  private readonly dom_merge_anchor_state: Array<SheetId | number> = [];
  private formula_bands = EMPTY_BANDS;
  private pinned_sheet: SheetId | null = null;
  private destroyed = false;
  /** Set after the engine stops: the last frame stays and no read reaches the store again. */
  private frozen = false;
  private stop_memory_release: (() => void) | undefined;

  constructor(private readonly options: ReadWindowControllerOptions) {
    this.bind_memory_release();
  }

  /**
   * Prepare for a replacement document, which has a new engine: drop every
   * window, pin and value pool read from the previous engine, and bind the
   * memory-release listener again.
   */
  resetDocument(): void {
    this.stop_memory_release?.();
    this.cancel_frame();
    this.pinned_sheet = null;
    this.formula_bands = EMPTY_BANDS;
    this.last_paint_view = null;
    this.cached_pane_views = [];
    this.cached_dom_merge_anchor_views = [];
    this.dom_merge_source_views.length = 0;
    this.dom_merge_anchor_state.length = 0;
    this.main_view_value_pool.length = 0;
    this.pane_value_pools.length = 0;
    this.dom_merge_anchor_value_pools.length = 0;
    this.bind_memory_release();
    this.invalidateColumns();
  }

  private bind_memory_release(): void {
    this.stop_memory_release = storeEngine(this.options.store)?.onMemoryRelease(() => {
      this.invalidateData();
      this.schedule();
    });
  }

  get geometryVersion(): number {
    return this.paint_invalidation_epoch + this.data_invalidation_epoch;
  }

  /**
   * View rows are mapped to backing rows, so reordered views compare
   * correctly. The window is the last paint's: a frame that shows other rows
   * or columns reads their data again anyway, so a change outside the last
   * painted window never needs a repaint, and no layout is read for it.
   */
  paintedCells(): PaintedCells {
    const { geometry } = this.options;
    const theme = this.options.theme();
    const painted = this.last_paint_view !== null;
    const window = geometry.paintWindow(
      painted ? this.last_paint_content_top : geometry.toContent(this.options.scrollTop()),
      painted ? this.last_paint_scroll_left : this.options.scrollLeft(),
      Math.max(
        0,
        (painted ? this.last_paint_client_height : this.options.viewportHeight()) -
          theme.headerHeight,
      ),
      Math.max(
        0,
        (painted ? this.last_paint_client_width : this.options.viewportWidth()) -
          theme.rowHeaderWidth,
      ),
      this.options.overscan(),
    );

    const { leadRows: lead_rows, leadColumns: lead_columns } = window;
    const shown_cols = [
      ...geometry.columnIndices.slice(lead_columns.start, lead_columns.end),
      ...geometry.columnIndices.slice(window.columns.start, window.columns.end),
    ];
    const cols = [...shown_cols];
    const rows: number[] = [];
    for (const span of [lead_rows, window.rows]) {
      for (let row = span.start; row < span.end; row++) rows.push(geometry.toDataRow(row));
      for (const { c0, hiddenStart: start } of this.options.hiddenStartsIn(span, shown_cols)) {
        cols.push(c0);
        if (start) rows.push(start.dataRow);
      }
    }

    return new PaintedCells(
      this.options.activeSheet(),
      Uint32Array.from(rows).sort(),
      Uint32Array.from(cols).sort(),
    );
  }

  /**
   * Where the last paint showed the sheet while that still holds: nothing
   * scrolled, resized or invalidated the layout since. Null otherwise, and
   * the caller reads the layout.
   */
  paintedView(): PaintedView | null {
    if (
      this.last_paint_view === null ||
      this.viewport_moved ||
      this.paint_invalidation_epoch !== this.last_paint_invalidation_epoch
    ) {
      return null;
    }
    return {
      contentTop: this.last_paint_content_top,
      scrollLeft: this.last_paint_scroll_left,
      scrollerWidth: this.last_paint_scroller_width,
      scrollerHeight: this.last_paint_scroller_height,
    };
  }

  /** The scroller scrolled or resized: the last paint no longer shows where it is. */
  noteViewportMoved(): void {
    this.viewport_moved = true;
  }

  /** Invalidates pixel/layout paint state without discarding stable data windows. */
  invalidate(): void {
    this.paint_invalidation_epoch += 1;
  }

  /** The columns every window paints in from now on, at the grid's zoom. */
  setColumns(columns: readonly Column[]): void {
    this.columns = columns;
    this.invalidate();
  }

  /** Invalidates logical row/column contents or order and all dependent paint state. */
  invalidateData(): void {
    this.data_invalidation_epoch += 1;
    this.paint_invalidation_epoch += 1;
  }

  invalidateColumns(): void {
    this.column_window_start = -1;
    this.column_window_end = -1;
    this.datasource_column_indices = [];
    this.datasource_lead_start = -1;
    this.datasource_lead_end = -1;
    this.invalidateData();
  }

  /** Reads the painted windows again in the next frame. */
  readAgain(): void {
    this.invalidateData();
    this.schedule();
  }

  schedule(): void {
    if (this.cancel_scheduled_frame || this.destroyed || this.frozen) return;

    let ran = false;
    const cancel = scheduleFrame(() => {
      ran = true;
      this.cancel_scheduled_frame = null;
      this.paint();
    });
    // A synchronous frame source (a test stub) has already painted; nothing is left to cancel.
    if (!ran) this.cancel_scheduled_frame = cancel;
  }

  renderNow(): void {
    if (this.destroyed || this.frozen) return;
    this.cancel_frame();
    this.paint();
  }

  /** Keep the last frame and stop every later engine read; used after the engine stops. */
  freeze(): void {
    this.frozen = true;
    this.cancel_frame();
  }

  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    this.stop_memory_release?.();
    if (this.pinned_sheet !== null) {
      // A frozen controller's store sits on a stopped instance; unpinning would call it.
      if (!this.frozen)
        storeEngine(this.options.store)?.pinViewportBands(this.pinned_sheet, EMPTY_BANDS);
      this.pinned_sheet = null;
    }

    this.cancel_frame();
    this.last_paint_view = null;
    this.cached_pane_views = [];
    this.cached_dom_merge_anchor_views = [];
    this.dom_merge_source_views.length = 0;
    this.dom_merge_anchor_state.length = 0;
  }

  private cancel_frame(): void {
    const cancel = this.cancel_scheduled_frame;
    if (!cancel) return;

    cancel();
    this.cancel_scheduled_frame = null;
  }

  private paint(): void {
    try {
      this.render();
    } catch (error) {
      const on_engine_trap = this.options.onEngineTrap;
      if (!on_engine_trap || !isEngineTrap(error)) throw error;

      on_engine_trap(error);
    } finally {
      // Last, after every layout read of the paint, in the same task.
      this.options.ariaMirror.flush();
    }
  }

  private render(): void {
    const { geometry } = this.options;
    const client_height = this.options.viewportHeight();
    const client_width = this.options.viewportWidth();
    const scroller_width = this.options.scrollerWidth();
    const scroller_height = this.options.scrollerHeight();
    const theme = this.options.theme();
    const body_height = Math.max(0, client_height - theme.headerHeight);
    const content_top = geometry.toContent(this.options.scrollTop());
    const scroll_left = this.options.scrollLeft();
    const cell_viewport_width = Math.max(0, client_width - theme.rowHeaderWidth);

    const paint_window = geometry.paintWindow(
      content_top,
      scroll_left,
      body_height,
      cell_viewport_width,
      this.options.overscan(),
    );
    const rows = paint_window.rows;
    const columns = paint_window.columns;
    const lead_rows = paint_window.leadRows;
    const lead_columns = paint_window.leadColumns;
    const row_panes = paint_window.rowPanes;
    const column_panes = paint_window.columnPanes;
    // Frozen rows and columns are the leading window's, which starts at the first one.
    const frozen_rows = row_panes.split ? 0 : lead_rows.end;

    const visible_columns = geometry.columnWindow(scroll_left, cell_viewport_width, 0);
    const first_body_visible_column = geometry.columnIndices[visible_columns.start] ?? null;
    const last_body_visible_column = geometry.columnIndices[visible_columns.end - 1] ?? null;
    const has_lead_columns = lead_columns.end > lead_columns.start;
    const first_visible_column = has_lead_columns
      ? (geometry.columnIndices[lead_columns.start] ?? first_body_visible_column)
      : first_body_visible_column;
    const last_visible_column =
      last_body_visible_column ??
      (has_lead_columns ? (geometry.columnIndices[lead_columns.end - 1] ?? null) : null);
    const raw_visible_rows = geometry.visibleRowWindow(
      content_top + row_panes.shift,
      Math.max(0, body_height - row_panes.start) + theme.headerHeight,
      0,
    );
    const visible_rows =
      frozen_rows > 0
        ? {
            start: Math.max(raw_visible_rows.start, frozen_rows),
            end: Math.max(raw_visible_rows.end, frozen_rows),
          }
        : raw_visible_rows;

    const use_panes =
      (row_panes.lead > 0 || column_panes.lead > 0) &&
      this.options.renderer().paintPanes !== undefined;
    const row_geometry = geometry.rowGeometry(rows);
    const column_window_changed =
      columns.start !== this.column_window_start || columns.end !== this.column_window_end;
    if (column_window_changed) {
      const column_count = columns.end - columns.start;
      let contents_changed = column_count !== this.windowed_column_indices.length;
      for (let offset = 0; !contents_changed && offset < column_count; offset++) {
        if (
          geometry.columnIndices[columns.start + offset] !== this.windowed_column_indices[offset]
        ) {
          contents_changed = true;
        }
      }

      this.column_window_start = columns.start;
      this.column_window_end = columns.end;
      this.windowed_column_indices = geometry.columnIndices.slice(columns.start, columns.end);
      if (contents_changed) this.column_window_revision += 1;
      this.options.ariaMirror.bumpVersion();
    }

    if (
      column_window_changed ||
      lead_columns.start !== this.datasource_lead_start ||
      lead_columns.end !== this.datasource_lead_end
    ) {
      const lead_column_indices = geometry.columnIndices.slice(
        lead_columns.start,
        lead_columns.end,
      );
      const demanded = [...lead_column_indices, ...this.windowed_column_indices].sort(
        (left, right) => left - right,
      );
      const datasource_column_count =
        this.options.datasourceColumnCount?.() ?? Number.MAX_SAFE_INTEGER;
      let write = 0;
      for (const column of demanded) {
        if (
          column >= 0 &&
          column < datasource_column_count &&
          (write === 0 || demanded[write - 1] !== column)
        ) {
          demanded[write++] = column;
        }
      }

      demanded.length = write;
      this.datasource_column_indices = demanded;
      this.datasource_lead_start = lead_columns.start;
      this.datasource_lead_end = lead_columns.end;
    }

    const active_sheet = this.options.activeSheet();
    const store_epoch = this.options.storeEpoch();
    const viewport: Viewport = {
      scrollTop: content_top,
      scrollLeft: scroll_left,
      width: client_width,
      height: client_height,
      contentRevision: store_epoch + this.data_invalidation_epoch + this.paint_invalidation_epoch,
    };
    if (row_geometry) {
      viewport.rowTops = row_geometry.rowTops;
      viewport.rowHeights = row_geometry.rowHeights;
    }
    const row_numbers = this.options.rowNumbers(rows);
    if (row_numbers) viewport.rowNumbers = row_numbers;
    const filtered_rows = this.options.filteredRows();
    if (filtered_rows) viewport.filteredRows = filtered_rows;
    const filter_headers = this.options.filterHeaders();
    if (filter_headers) viewport.filterHeaders = filter_headers;
    const row_checks = this.options.rowChecks(rows);
    if (row_checks) viewport.rowChecks = row_checks;

    this.options.renderer().setViewport(viewport);

    const zoom = this.options.zoom();
    const refresh_data =
      this.last_paint_view === null ||
      active_sheet !== this.last_data_sheet ||
      rows.start !== this.last_data_row_start ||
      rows.end !== this.last_data_row_end ||
      this.column_window_revision !== this.last_data_column_window_revision ||
      store_epoch !== this.last_data_store_epoch ||
      this.data_invalidation_epoch !== this.last_data_invalidation_epoch ||
      lead_rows.start !== this.last_data_lead_row_start ||
      lead_rows.end !== this.last_data_lead_row_end ||
      lead_columns.start !== this.last_data_lead_column_start ||
      lead_columns.end !== this.last_data_lead_column_end;
    const repaint =
      refresh_data ||
      !Object.is(content_top, this.last_paint_content_top) ||
      !Object.is(scroll_left, this.last_paint_scroll_left) ||
      !Object.is(client_width, this.last_paint_client_width) ||
      !Object.is(client_height, this.last_paint_client_height) ||
      this.paint_invalidation_epoch !== this.last_paint_invalidation_epoch ||
      !Object.is(row_panes.lead, this.last_paint_lead_height) ||
      !Object.is(column_panes.lead, this.last_paint_lead_width) ||
      !Object.is(row_panes.leadScroll, this.last_paint_lead_top) ||
      !Object.is(column_panes.leadScroll, this.last_paint_lead_left) ||
      !Object.is(zoom, this.last_paint_zoom);

    this.update_demand(active_sheet, rows, visible_rows, lead_rows, refresh_data);

    const columns_changed = this.columns !== this.numbered_columns;
    this.numbered_columns = this.columns;

    let view: PaintedWindow;
    if (use_panes) {
      view = this.paint_panes(
        active_sheet,
        rows,
        this.windowed_column_indices,
        lead_rows,
        geometry.columnIndices.slice(lead_columns.start, lead_columns.end),
        content_top,
        scroll_left,
        client_width,
        client_height,
        row_geometry,
        refresh_data,
        columns_changed,
        repaint,
      );
    } else {
      if (refresh_data) {
        this.cached_pane_views = [];
        // Store windows borrow a reusable value scratch array. Unrelated reads
        // must not overwrite a window retained across display-neutral edits.
        const started = performance.now();
        this.last_paint_view = this.previewed(
          this.retain_main_view(
            this.options.store.getVisibleWindow(active_sheet, rows, this.windowed_column_indices),
          ),
        );
        trial.spent += performance.now() - started;
        trial.reads += 1;
      }

      if (columns_changed && !refresh_data && this.last_paint_view) {
        this.last_paint_view = this.numbered(this.last_paint_view);
      }

      const cached_view = this.last_paint_view;
      if (!cached_view) throw new Error("Sheetwrite: paint window was not resolved");
      view = cached_view;
      if (repaint) {
        this.dom_merge_source_views[0] = view;
        this.dom_merge_source_views.length = 1;
        const requests = this.options.domOverlay.mergeAnchorRequests(this.dom_merge_source_views);
        const refresh_anchors = this.dom_merge_anchors_need_refresh(requests, refresh_data);
        if (refresh_anchors && requests.length > 0) {
          view = { ...this.retain_main_view(view), numbers: view.numbers };
          this.last_paint_view = view;
          this.dom_merge_source_views[0] = view;
        }

        if (refresh_anchors) this.load_dom_merge_anchor_views(requests);
        this.options.domOverlay.paint(view, viewport, this.cached_dom_merge_anchor_views);
        this.options.renderer().paint(view);
      }
    }

    this.last_paint_view = view;
    this.last_data_sheet = active_sheet;
    this.last_data_row_start = rows.start;
    this.last_data_row_end = rows.end;
    this.last_data_column_window_revision = this.column_window_revision;
    this.last_data_store_epoch = store_epoch;
    this.last_data_invalidation_epoch = this.data_invalidation_epoch;
    this.last_data_lead_row_start = lead_rows.start;
    this.last_data_lead_row_end = lead_rows.end;
    this.last_data_lead_column_start = lead_columns.start;
    this.last_data_lead_column_end = lead_columns.end;
    this.last_paint_content_top = content_top;
    this.last_paint_scroll_left = scroll_left;
    this.last_paint_client_width = client_width;
    this.last_paint_client_height = client_height;
    this.last_paint_invalidation_epoch = this.paint_invalidation_epoch;
    this.last_paint_lead_height = row_panes.lead;
    this.last_paint_lead_width = column_panes.lead;
    this.last_paint_lead_top = row_panes.leadScroll;
    this.last_paint_lead_left = column_panes.leadScroll;
    this.last_paint_zoom = zoom;
    this.last_paint_scroller_width = scroller_width;
    this.last_paint_scroller_height = scroller_height;
    this.viewport_moved = false;

    if (refresh_data) this.options.ariaMirror.bumpVersion();
    // Inserts, deletes, filters and sheet switches all change the displayed rows.
    this.options.ariaMirror.setRowCount(this.options.store.viewRowCount(active_sheet));
    // With panes the mirror holds every pane's cells, frozen ones included.
    this.mirror_views[0] = view;
    this.mirror_views.length = 1;
    this.options.ariaMirror.update(use_panes ? this.cached_pane_views : this.mirror_views);
    this.options.overlayPainter.paint(content_top, scroll_left, client_width, client_height);
    this.options.repositionEditor(content_top, scroll_left);
    this.options.emitScroll({
      scrollTop: content_top,
      scrollLeft: scroll_left,
      firstRow: rows.start,
      lastRow: Math.max(rows.start, rows.end - 1),
      firstVisibleColumn: first_visible_column,
      lastVisibleColumn: last_visible_column,
    });
  }

  /**
   * Paint one frame as clipped panes: a leading (top, left) pane on each
   * axis that has frozen rows or columns or a split, the trailing panes, and
   * the corner where both lead. Each pane paints its own window with its own
   * paint scroll, so a split's panes scroll on their own; a split bar's
   * strip belongs to no pane. Returns the trailing (body) pane's view.
   */
  private paint_panes(
    active_sheet: SheetId,
    body_rows: { start: number; end: number },
    body_columns: readonly number[],
    lead_rows: { start: number; end: number },
    lead_columns: readonly number[],
    content_top: number,
    scroll_left: number,
    client_width: number,
    client_height: number,
    body_geometry: { rowTops: Float64Array; rowHeights: Float64Array } | null,
    refresh_data: boolean,
    columns_changed: boolean,
    repaint: boolean,
  ): PaintedWindow {
    const { geometry } = this.options;
    const theme = this.options.theme();
    const gutter = theme.rowHeaderWidth;
    const header_height = theme.headerHeight;
    const row_panes = geometry.rowPanes();
    const column_panes = geometry.columnPanes();
    const has_lead_rows = row_panes.lead > 0;
    const has_lead_columns = column_panes.lead > 0;
    // The leading panes end at the boundary; the trailing ones start past any split bar.
    const lead_right = has_lead_columns ? gutter + column_panes.lead : 0;
    const lead_bottom = has_lead_rows ? header_height + row_panes.lead : 0;
    const body_left = has_lead_columns ? gutter + column_panes.start : 0;
    const body_top = has_lead_rows ? header_height + row_panes.start : 0;
    const body_width = Math.max(0, client_width - body_left);
    const body_height = Math.max(0, client_height - body_top);
    const body_scroll_top = trailingScroll(row_panes, content_top);
    const body_scroll_left = trailingScroll(column_panes, scroll_left);
    const lead_geometry = has_lead_rows ? geometry.leadRowGeometry(lead_rows) : null;
    const panes: PanePaint[] = [];
    const lead_numbers = has_lead_rows ? this.options.rowNumbers(lead_rows) : undefined;
    const body_numbers = this.options.rowNumbers(body_rows);
    const filtered_rows = this.options.filteredRows();
    const filter_headers = this.options.filterHeaders();
    const lead_checks = has_lead_rows ? this.options.rowChecks(lead_rows) : undefined;
    const body_checks = this.options.rowChecks(body_rows);

    if (trial.on && refresh_data) {
      trial.panes = [
        ...(has_lead_rows && has_lead_columns ? [{ rows: lead_rows, columns: lead_columns }] : []),
        ...(has_lead_rows ? [{ rows: lead_rows, columns: body_columns }] : []),
        ...(has_lead_columns ? [{ rows: body_rows, columns: lead_columns }] : []),
        { rows: body_rows, columns: body_columns },
      ];
    }
    const pane_view = (
      rows: { start: number; end: number },
      columns: readonly number[],
    ): PaintedWindow => {
      const slot = panes.length;
      let view = this.cached_pane_views[slot];
      if (refresh_data || !view) {
        const started = performance.now();
        view = this.previewed(
          this.retain_pane_view(
            this.options.store.getVisibleWindow(active_sheet, rows, columns),
            slot,
          ),
        );
        trial.spent += performance.now() - started;
        trial.reads += 1;
        this.cached_pane_views[slot] = view;
      } else if (columns_changed) {
        view = this.numbered(view);
        this.cached_pane_views[slot] = view;
      }

      return view;
    };

    if (has_lead_rows && has_lead_columns) {
      panes.push({
        view: pane_view(lead_rows, lead_columns),
        clip: { x: 0, y: 0, w: lead_right, h: lead_bottom },
        scrollTop: row_panes.leadScroll,
        scrollLeft: column_panes.leadScroll,
        rowTops: lead_geometry?.rowTops,
        rowHeights: lead_geometry?.rowHeights,
        rowNumbers: lead_numbers,
        rowChecks: lead_checks,
        filteredRows: filtered_rows,
        filterHeaders: filter_headers,
      });
    }

    if (has_lead_rows) {
      panes.push({
        view: pane_view(lead_rows, body_columns),
        clip: { x: body_left, y: 0, w: body_width, h: lead_bottom },
        scrollTop: row_panes.leadScroll,
        scrollLeft: body_scroll_left,
        rowTops: lead_geometry?.rowTops,
        rowHeights: lead_geometry?.rowHeights,
        rowNumbers: lead_numbers,
        rowChecks: lead_checks,
        filteredRows: filtered_rows,
        filterHeaders: filter_headers,
      });
    }

    if (has_lead_columns) {
      panes.push({
        view: pane_view(body_rows, lead_columns),
        clip: { x: 0, y: body_top, w: lead_right, h: body_height },
        scrollTop: body_scroll_top,
        scrollLeft: column_panes.leadScroll,
        rowTops: body_geometry?.rowTops,
        rowHeights: body_geometry?.rowHeights,
        rowNumbers: body_numbers,
        rowChecks: body_checks,
        filteredRows: filtered_rows,
        filterHeaders: filter_headers,
      });
    }

    const body_view = pane_view(body_rows, body_columns);
    panes.push({
      view: body_view,
      clip: { x: body_left, y: body_top, w: body_width, h: body_height },
      scrollTop: body_scroll_top,
      scrollLeft: body_scroll_left,
      rowTops: body_geometry?.rowTops,
      rowHeights: body_geometry?.rowHeights,
      rowNumbers: body_numbers,
      rowChecks: body_checks,
      filteredRows: filtered_rows,
      filterHeaders: filter_headers,
    });
    this.cached_pane_views.length = panes.length;

    if (repaint) {
      this.dom_merge_source_views.length = panes.length;
      for (let slot = 0; slot < panes.length; slot++) {
        const pane = panes[slot];
        if (!pane) throw new Error("Sheetwrite: missing pane");
        this.dom_merge_source_views[slot] = pane.view;
      }

      const requests = this.options.domOverlay.mergeAnchorRequests(this.dom_merge_source_views);
      if (this.dom_merge_anchors_need_refresh(requests, refresh_data)) {
        this.load_dom_merge_anchor_views(requests);
      }

      this.options.domOverlay.paintPanes(panes, this.cached_dom_merge_anchor_views);
      // Frozen panes' boundaries are lines; a split's are the split bars, which are elements.
      this.options.renderer().paintPanes?.(panes, {
        x: has_lead_columns && !column_panes.split ? lead_right - 0.5 : null,
        y: has_lead_rows && !row_panes.split ? lead_bottom - 0.5 : null,
      });
    }

    return body_view;
  }

  private dom_merge_anchors_need_refresh(
    requests: readonly DomMergeAnchorRequest[],
    refresh_data: boolean,
  ): boolean {
    let changed = refresh_data;
    let state_index = 0;

    for (const request of requests) {
      if (this.dom_merge_anchor_state[state_index] !== request.sheet) changed = true;
      this.dom_merge_anchor_state[state_index++] = request.sheet;
      if (this.dom_merge_anchor_state[state_index] !== request.row) changed = true;
      this.dom_merge_anchor_state[state_index++] = request.row;
      if (this.dom_merge_anchor_state[state_index] !== request.cols.length) changed = true;
      this.dom_merge_anchor_state[state_index++] = request.cols.length;
      for (const col of request.cols) {
        if (this.dom_merge_anchor_state[state_index] !== col) changed = true;
        this.dom_merge_anchor_state[state_index++] = col;
      }
    }

    if (this.dom_merge_anchor_state.length !== state_index) changed = true;
    this.dom_merge_anchor_state.length = state_index;
    return changed;
  }

  private load_dom_merge_anchor_views(requests: readonly DomMergeAnchorRequest[]): void {
    this.cached_dom_merge_anchor_views.length = requests.length;
    for (let slot = 0; slot < requests.length; slot++) {
      const request = requests[slot];
      if (!request) throw new Error("Sheetwrite: missing merge anchor request");

      const view = this.options.store.getVisibleWindow(
        request.sheet,
        { start: request.row, end: request.row + 1 },
        request.cols,
      );
      let values = this.dom_merge_anchor_value_pools[slot];
      if (!values || values.length !== view.values.length) {
        values = new Array<CellScalar>(view.values.length);
        this.dom_merge_anchor_value_pools[slot] = values;
      }

      for (let index = 0; index < values.length; index++)
        values[index] = view.values[index] ?? null;
      this.cached_dom_merge_anchor_views[slot] = this.previewed({ ...view, values });
    }
  }

  private update_demand(
    sheet: SheetId,
    paint_rows: { start: number; end: number },
    visible_rows: { start: number; end: number },
    lead_rows: { start: number; end: number },
    refresh_data: boolean,
  ): void {
    const engine = storeEngine(this.options.store);
    const refresh_closure =
      refresh_data &&
      engine !== null &&
      (this.options.datasourceEnabled === true || engine.isPaged(sheet));

    if (refresh_data && !refresh_closure) {
      this.formula_bands = EMPTY_BANDS;
      if (engine && this.pinned_sheet !== null) {
        engine.pinViewportBands(this.pinned_sheet, EMPTY_BANDS);
        this.pinned_sheet = null;
      }
    }

    const anchors: DomMergeAnchorRequest[] = [];
    if (refresh_closure) {
      const merges =
        this.options.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet)
          ?.merges ?? [];
      if (merges.length > 0) {
        const index = prepareMergeIndex(merges);
        const reached = new Set(
          intersectingMerges(
            index,
            paint_rows.start,
            paint_rows.end,
            this.datasource_column_indices,
          ),
        );
        if (lead_rows.end > lead_rows.start) {
          for (const merge of intersectingMerges(
            index,
            lead_rows.start,
            lead_rows.end,
            this.datasource_column_indices,
          )) {
            reached.add(merge);
          }
        }

        for (const merge of reached) {
          anchors.push({ sheet, row: merge.r0, cols: [merge.c0] });
        }
      }
    }

    if (engine && refresh_closure) {
      const roots = [
        { sheet, row: paint_rows.start, end: paint_rows.end, cols: this.datasource_column_indices },
        ...(lead_rows.end > lead_rows.start
          ? [
              {
                sheet,
                row: lead_rows.start,
                end: lead_rows.end,
                cols: this.datasource_column_indices,
              },
            ]
          : []),
        ...anchors.map((anchor) => ({ ...anchor, end: anchor.row + 1 })),
      ];
      const protected_bands: number[] = [];
      const formula_bands: number[] = [];
      let remaining_cells = FORMULA_CLOSURE_MAX_CELLS;

      for (const root of roots) {
        if (root.sheet !== sheet) continue;
        // Formula discovery and engine pins use backing rows, never display rows.
        for (let row = root.row; row < root.end;) {
          const start = engine.dataRowAt(sheet, row);
          let end = start + 1;
          row += 1;
          while (row < root.end && engine.dataRowAt(sheet, row) === end) {
            end += 1;
            row += 1;
          }

          for (const col of root.cols) protected_bands.push(start, end, col, col + 1);
          const bands = engine.formulaReadBands(sheet, start, end, root.cols, remaining_cells);
          for (let index = 0; index < bands.length; index += 4) {
            const row_start = bands[index];
            const row_end = bands[index + 1];
            const col_start = bands[index + 2];
            const col_end = bands[index + 3];
            if (
              row_start === undefined ||
              row_end === undefined ||
              col_start === undefined ||
              col_end === undefined
            ) {
              throw new Error("Sheetwrite: invalid formula closure band");
            }

            formula_bands.push(row_start, row_end, col_start, col_end);
            protected_bands.push(row_start, row_end, col_start, col_end);
            remaining_cells -= (row_end - row_start) * (col_end - col_start);
          }
        }
      }

      if (this.pinned_sheet !== null && this.pinned_sheet !== sheet) {
        engine.pinViewportBands(this.pinned_sheet, EMPTY_BANDS);
      }

      this.formula_bands =
        formula_bands.length === 0 ? EMPTY_BANDS : Uint32Array.from(formula_bands);
      engine.pinViewportBands(sheet, Uint32Array.from(protected_bands));
      this.pinned_sheet = sheet;
    }

    // Protection is committed before any page can hydrate or evict a chunk.
    if (lead_rows.end > lead_rows.start) {
      this.options.datasource.ensureLoaded(
        lead_rows.start,
        lead_rows.end,
        this.datasource_column_indices,
      );
    }
    for (const anchor of anchors) {
      this.options.datasource.ensureLoaded(anchor.row, anchor.row + 1, anchor.cols);
    }

    this.options.datasource.updateViewport(
      visible_rows.start,
      visible_rows.end,
      this.datasource_column_indices,
      this.formula_bands,
    );
  }

  private retain_main_view(view: VisibleWindowView): VisibleWindowView {
    if (this.main_view_value_pool.length !== view.values.length) {
      this.main_view_value_pool = new Array<CellScalar>(view.values.length);
    }
    for (let index = 0; index < this.main_view_value_pool.length; index++) {
      this.main_view_value_pool[index] = view.values[index] ?? null;
    }
    return this.with_unloaded_cells({ ...view, values: this.main_view_value_pool });
  }

  /**
   * Shows the empty cells of a dense datasource sheet that no page has loaded
   * as `#GETTING_DATA`, as a paged sheet's engine already reads them, so they
   * paint the loading placeholder and the mirror reads them as loading. Dense
   * storage holds them as empty cells; the datasource controller's loaded
   * rows tell them apart. A cell edited before its page arrives keeps its
   * value. `view.values` is this controller's own copy, so it is written in
   * place.
   */
  private with_unloaded_cells(
    view: VisibleWindowView & { values: CellScalar[] },
  ): VisibleWindowView {
    const engine = storeEngine(this.options.store);
    if (!this.options.datasourceEnabled || !engine || engine.isPaged(view.sheet)) return view;

    const { rows, cols, values } = view;
    const marked: number[] = [];
    for (let column_index = 0; column_index < cols.length; column_index++) {
      const col = cols[column_index];
      if (col === undefined) continue;

      this.options.datasource.forEachUnloaded(col, rows.start, rows.end, (start, end) => {
        for (let row = start; row < end; row++) {
          const index = (row - rows.start) * cols.length + column_index;
          if (values[index] !== null) continue;

          values[index] = LOADING_VALUE;
          marked.push(index);
        }
      });
    }

    return marked.length === 0 ? view : encode_loading_cells(view, marked);
  }

  /** `view` in its final styles, with its numbers' texts. */
  private previewed(view: VisibleWindowView): PaintedWindow {
    // In a sheet with a datasource, rows that still load look the same.
    const is_waiting_in_vain = haveEngineFamiliesFailed() && !this.options.datasourceEnabled;
    const engine = storeEngine(this.options.store);
    const whole = engine
      ? withHiddenStarts(view, this.options.hiddenStartsIn(view.rows, view.cols), (row, col) =>
          engine.getDataWindow(view.sheet, { start: row, end: row + 1 }, [col], true),
        )
      : view;
    const read = is_waiting_in_vain ? without_loading_bars(whole) : whole;
    const styled = this.options.regionStyles?.()?.(read) ?? read;
    return this.numbered(this.options.previewWindow?.()?.(styled) ?? styled);
  }

  private numbered(view: VisibleWindowView): PaintedWindow {
    const font_size = themeFontSize(this.options.theme());
    return withNumberTexts(view, this.columns, this.options.zoom(), font_size);
  }

  private retain_pane_view(view: VisibleWindowView, slot: number): VisibleWindowView {
    let values = this.pane_value_pools[slot];
    if (!values || values.length !== view.values.length) {
      values = new Array<CellScalar>(view.values.length);
      this.pane_value_pools[slot] = values;
    }

    for (let index = 0; index < values.length; index++) values[index] = view.values[index] ?? null;
    return this.with_unloaded_cells({ ...view, values });
  }
}
