// The part of the side panels that every spreadsheet grid carries: cheap
// event listeners and commands that decide WHEN a panel is needed. The
// panels themselves (panel-controller.ts and what it imports) load as their
// own chunk on first use: a command that opens a panel, an activated chart,
// or a cell selected in a pivot's output. A grid that never does any of
// these never fetches it.

import { Scope } from "../scope.js";
import { selectionCell } from "../selection.js";
import { storeEngine } from "../store/engine-registry.js";
import type { ChartRef } from "../types/chart.js";
import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { ContextMenuItem, Grid, IconOverrides } from "../types/grid.js";
import type {
  attachPanels,
  followChart,
  insertChart,
  insertPivot,
  insertPivotChart,
  openChartPanel,
  openDataModelPanel,
  openEditLinksPanel,
  openExplainPanel,
  openHistoryPanel,
  openKpiPanel,
  openMeasurePanel,
  openNamePanel,
  openPivotPanel,
  openQueryPanel,
  openSlicerPanel,
  openSortPanel,
  syncPivotPanel,
  pivotMenu,
  pivotCellDoubleClick,
  editPivotCell,
  pivotDataFormula,
} from "./panel-controller.js";

interface PanelController {
  attachPanels: typeof attachPanels;
  followChart: typeof followChart;
  insertChart: typeof insertChart;
  insertPivot: typeof insertPivot;
  insertPivotChart: typeof insertPivotChart;
  openChartPanel: typeof openChartPanel;
  openDataModelPanel: typeof openDataModelPanel;
  openEditLinksPanel: typeof openEditLinksPanel;
  openExplainPanel: typeof openExplainPanel;
  openHistoryPanel: typeof openHistoryPanel;
  openKpiPanel: typeof openKpiPanel;
  openMeasurePanel: typeof openMeasurePanel;
  openNamePanel: typeof openNamePanel;
  openPivotPanel: typeof openPivotPanel;
  openQueryPanel: typeof openQueryPanel;
  openSlicerPanel: typeof openSlicerPanel;
  openSortPanel: typeof openSortPanel;
  syncPivotPanel: typeof syncPivotPanel;
  pivotMenu: typeof pivotMenu;
  pivotCellDoubleClick: typeof pivotCellDoubleClick;
  editPivotCell: typeof editPivotCell;
  pivotDataFormula: typeof pivotDataFormula;
}

/** A pivot whose output holds the focus cell. */
interface PivotHit {
  readonly sheet: SheetId;
  readonly id: string;
}

interface LoaderState {
  icons: IconOverrides | undefined;
  controller: PanelController | null;
  loading: Promise<PanelController> | null;
  /** The latest panel a trigger asked for while the chunk loads; older asks are dropped. */
  pending: ((controller: PanelController) => void) | null;
  /** The triggers and the attached controller; a chunk that loads after it closes does nothing. */
  lifetime: Scope;
}

const STATES = new WeakMap<Grid, LoaderState>();

function state_of(grid: Grid): LoaderState {
  let state = STATES.get(grid);
  if (state === undefined) {
    state = {
      icons: undefined,
      controller: null,
      loading: null,
      pending: null,
      lifetime: new Scope(),
    };
    STATES.set(grid, state);
  }
  return state;
}

/**
 * Whether the loaded engine computes pivots; a custom store without an engine
 * does not. Insert › PivotTable reads this on every refresh, so it must not
 * need the panel chunk.
 */
export function pivotsAvailable(grid: Grid): boolean {
  return storeEngine(grid.store)?.computesPivots === true;
}

/**
 * The panel controller, loaded once per page and attached once per grid. A
 * failed load is not cached, so the next use tries again. When the grid is
 * destroyed before the load finishes, the promise rejects with the grid's
 * abort reason, so no caller works on a freed store; command runners treat
 * the `AbortError` as cancellation.
 */
export function loadPanels(grid: Grid): Promise<PanelController> {
  const state = state_of(grid);
  state.loading ??= import("./panel-controller.js").then(
    (controller) => {
      if (state.controller === null && !state.lifetime.closed) {
        state.lifetime.add(controller.attachPanels(grid, state.icons));
        state.controller = controller;
      }
      return controller;
    },
    (error: unknown) => {
      state.loading = null;
      throw error;
    },
  );
  return state.loading.then((controller) => {
    state.lifetime.signal.throwIfAborted();
    return controller;
  });
}

/**
 * Run `open` with the controller: now when it is loaded, else once it loads.
 * Asks that arrive during the load replace each other, so a burst of
 * triggers opens one panel, the latest. Once the grid is destroyed, a load
 * that finishes opens nothing.
 */
export function requestPanel(grid: Grid, open: (controller: PanelController) => void): void {
  const state = state_of(grid);
  if (state.controller !== null) {
    open(state.controller);
    return;
  }

  state.pending = open;
  // Like the ribbon's optional chunk, a failed load remains a rejected
  // promise, so the host can observe it through its unhandled-rejection path.
  // After the grid is destroyed, the load result no longer matters.
  void loadPanels(grid).then(
    (controller) => {
      const run = state.pending;
      state.pending = null;
      if (run !== null && !state.lifetime.closed) run(controller);
    },
    (error: unknown) => {
      if (!state.lifetime.closed) throw error;
    },
  );
}

/** Formulas › Explain Formula. */
export function showFormulaExplanation(grid: Grid): void {
  requestPanel(grid, (controller) => controller.openExplainPanel(grid));
}

/** Formulas › Defined Names › Name Manager. */
export function showNameManager(grid: Grid): void {
  requestPanel(grid, (controller) => controller.openNamePanel(grid));
}

export function showDefineName(grid: Grid): void {
  requestPanel(grid, (controller) => controller.openNamePanel(grid, true));
}

/** Data › Custom Sort. */
export function showSortPanel(grid: Grid): void {
  requestPanel(grid, (controller) => controller.openSortPanel(grid));
}

/** Output cells of one pivot; an empty or failed pivot covers its anchor. */
interface OutputRect {
  readonly id: string;
  readonly top: number;
  readonly left: number;
  readonly bottom: number;
  readonly right: number;
}

function pivot_outputs(grid: Grid, sheet: SheetId): OutputRect[] {
  return grid.getPivots(sheet).map((pivot) => {
    const result = grid.getPivotResult(sheet, pivot.id);
    const top = result?.anchor.row ?? pivot.anchor.row;
    const left = result?.anchor.col ?? pivot.anchor.col;
    const rows = Math.max(1, result?.rows ?? 0);
    const cols = Math.max(1, result?.cols ?? 0);
    return { id: pivot.id, top, left, bottom: top + rows - 1, right: left + cols - 1 };
  });
}

/** The pivot whose output rectangle holds `row, col`, among `rects` of one sheet. */
function hit_in(rects: readonly OutputRect[], row: number, col: number): OutputRect | undefined {
  return rects.find(
    (rect) => row >= rect.top && row <= rect.bottom && col >= rect.left && col <= rect.right,
  );
}

/** The pivot whose output holds `cell`, or null. */
function pivot_at(grid: Grid, cell: { sheet: SheetId; row: number; col: number }): PivotHit | null {
  const hit = hit_in(pivot_outputs(grid, cell.sheet), cell.row, cell.col);
  return hit === undefined ? null : { sheet: cell.sheet, id: hit.id };
}

/**
 * Open the field list of the pivot under the focus cell. Does nothing when the
 * focus cell is outside every pivot's output.
 */
export function showPivotFields(grid: Grid): void {
  const cell = selectionCell(grid.getSelection());
  const hit = cell === null ? null : pivot_at(grid, cell);
  if (hit === null) return;

  requestPanel(grid, (controller) => controller.openPivotPanel(grid, hit.sheet, hit.id));
}

/**
 * The load of the panel chunk the PivotTable menu of `cell` waits for, or
 * null when the menu can be built now: the chunk has loaded, or no pivot's
 * output holds `cell`.
 */
export function pivotMenuLoad(grid: Grid, cell: CellAddress): Promise<unknown> | null {
  if (state_of(grid).controller !== null || !in_pivot_output(grid, cell)) return null;
  return loadPanels(grid);
}

/**
 * The PivotTable menu for `cell`, or null outside every pivot. A pivot the
 * engine does not compute (the default engine, or an error at its anchor),
 * and any pivot before the panel chunk has loaded (see `pivotMenuLoad`) or
 * when its load failed, gets Copy, Format Cells and Show Field List, never
 * the cell commands the output refuses.
 */
export function pivotMenuAt(grid: Grid, cell: CellAddress): ContextMenuItem[] | null {
  const menu = state_of(grid).controller?.pivotMenu(grid, cell) ?? null;
  if (menu !== null) return menu;
  if (pivot_at(grid, cell) === null) return null;
  // `clearFormat` is the ribbon's stand-in for every edit command: a
  // read-only grid edits no pivot, so it offers Copy only.
  return grid.getCommandState("clearFormat").disabled
    ? [{ action: "copy" }]
    : [{ action: "copy" }, { action: "formatCells" }, { action: "pivotFields" }];
}

/**
 * Whether a pivot's placed output holds `cell`, from the engine's output
 * rectangles alone: a double-click, an entry and a pointed formula reference
 * ask, so it reads no cells.
 */
function in_pivot_output(grid: Grid, cell: CellAddress): boolean {
  return (
    storeEngine(grid.store)
      ?.pivotOutputs(cell.sheet)
      .some(
        ({ range }) =>
          cell.row >= range.start.row &&
          cell.row <= range.end.row &&
          cell.col >= range.start.col &&
          cell.col <= range.end.col,
      ) ?? false
  );
}

/** A double-click on `cell`: true when a pivot's output holds it, which never opens the cell editor. */
export function pivotDoubleClickAt(grid: Grid, cell: CellAddress): boolean {
  if (!in_pivot_output(grid, cell)) return false;
  requestPanel(grid, (controller) => controller.pivotCellDoubleClick(grid, cell));
  return true;
}

/** An entry typed over `cell`: true when a pivot's output holds it, which takes the entry. */
export function pivotEntryAt(grid: Grid, cell: CellAddress, text: string): boolean {
  if (!in_pivot_output(grid, cell)) return false;
  requestPanel(grid, (controller) => controller.editPivotCell(grid, cell, text));
  return true;
}

/**
 * Generate GetPivotData: the `GETPIVOTDATA(...)` a formula on sheet `from`
 * gets for pointing at `cell`, or null for a plain reference. A pointed
 * pivot cell loads the panel chunk, if it has not loaded, for the next point.
 */
export function pivotReferenceAt(grid: Grid, cell: CellAddress, from: SheetId): string | null {
  if (!in_pivot_output(grid, cell)) return null;
  const controller = state_of(grid).controller;
  if (controller !== null) return controller.pivotDataFormula(grid, cell, from);
  void loadPanels(grid);
  return null;
}

/**
 * Listen for the triggers that need a panel, on one grid. Returns the
 * disposer, which also detaches the controller when it has loaded.
 */
export function attachPanelTriggers(grid: Grid, icons?: IconOverrides): () => void {
  const state = state_of(grid);
  state.icons = icons;

  // Output rectangles, cached until the next change: selection moves on every arrow key.
  const outputs = new Map<SheetId, OutputRect[]>();
  const pivot_hit = (): PivotHit | null => {
    const cell = selectionCell(grid.getSelection());
    if (cell === null) return null;
    let rects = outputs.get(cell.sheet);
    if (rects === undefined) {
      rects = pivot_outputs(grid, cell.sheet);
      outputs.set(cell.sheet, rects);
    }
    const hit = hit_in(rects, cell.row, cell.col);
    return hit === undefined ? null : { sheet: cell.sheet, id: hit.id };
  };

  state.lifetime.add(
    grid.on("chart-activate", (ref: ChartRef) =>
      requestPanel(grid, (controller) => controller.openChartPanel(grid, ref)),
    ),
  );
  state.lifetime.add(grid.on("chart-select", (ref) => state.controller?.followChart(grid, ref)));
  state.lifetime.add(grid.on("change", () => outputs.clear()));
  state.lifetime.add(
    grid.on("selection", () => {
      const hit = pivot_hit();
      // Without the controller no panel is open, so only a hit needs it.
      if (state.controller !== null) state.controller.syncPivotPanel(grid, hit);
      else if (hit !== null) {
        requestPanel(grid, (controller) => controller.syncPivotPanel(grid, pivot_hit()));
      }
    }),
  );
  return () => {
    state.pending = null;
    STATES.delete(grid);
    state.lifetime.close();
  };
}
