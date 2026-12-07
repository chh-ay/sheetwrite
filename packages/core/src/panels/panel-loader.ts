// The part of the side panels that every spreadsheet grid carries: cheap
// event listeners and commands that decide WHEN a panel is needed. The
// panels themselves (panel-controller.ts and what it imports) load as their
// own chunk on first use: a command that opens a panel, or an activated
// chart. A grid that never does either never fetches it. The pivots add-on
// adds its own triggers (pivot-triggers.ts).

import { Scope } from "../scope.js";
import { storeEngine } from "../store/engine-registry.js";
import type { ChartRef } from "../types/chart.js";
import type { Grid, IconOverrides } from "../types/grid.js";

// An inline type import: knip reads a namespace type import as unused members.
type PanelController = typeof import("./panel-controller.js");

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
 * Whether the grid's store computes pivots: a `SheetwriteStore` does, a
 * custom store without an engine does not. Insert › PivotTable reads this on
 * every refresh, so it must not need the panel chunk.
 */
export function pivotsAvailable(grid: Grid): boolean {
  return storeEngine(grid.store) !== null;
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

/** The panel controller once it has loaded for `grid`; null before. */
export function loadedPanels(grid: Grid): PanelController | null {
  return state_of(grid).controller;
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

/** A chart's Format Chart Area…: Excel's Format pane. */
export function showFormatChart(grid: Grid, ref: ChartRef): void {
  requestPanel(grid, (controller) => controller.openFormatChartPanel(grid, ref));
}

/** The Chart Elements button of a selected chart. */
export function showChartElements(grid: Grid, ref: ChartRef, anchor: HTMLElement): void {
  requestPanel(grid, (controller) => controller.showChartElements(grid, ref, anchor));
}

/**
 * Listen for the triggers that need a panel, on one grid. Returns the
 * disposer, which also detaches the controller when it has loaded.
 */
export function attachPanelTriggers(grid: Grid, icons?: IconOverrides): () => void {
  const state = state_of(grid);
  state.icons = icons;
  state.lifetime.add(grid.on("chart-select", (ref) => state.controller?.followChart(grid, ref)));
  return () => {
    state.pending = null;
    STATES.delete(grid);
    state.lifetime.close();
  };
}
