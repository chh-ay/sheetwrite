import { buildGrid, startGrid } from "./grid-start.js";
import type { RowBridge, RowBridgeHandler, RowBridgeId } from "./row-bridge.js";
import type { Selection } from "./types/coordinates.js";
import type { CreateGridOptions, Grid, GridConfig, GridEvents, GridOptions } from "./types/grid.js";
import type { Theme } from "./types/render.js";
import type { ChangeEvent } from "./types/transaction.js";

/**
 * Event callbacks that a framework component, or any plain app, attaches to a
 * grid's lifecycle.
 *
 * The controller reads these fields **live** on every event — see
 * {@link createGridController} — so a host may swap any callback at any time by
 * mutating the fields of the object it passed in, without recreating the grid.
 * Every field is optional; a missing callback simply drops that event.
 */
export interface GridControllerHandlers<Id extends RowBridgeId = RowBridgeId> {
  /** Forwarded from the grid's `change` event (a committed transaction). */
  onGridChange?(event: ChangeEvent): void;
  /** Forwarded as a typed host-row projection when a bridge is attached. */
  onRowDelta?(projection: Parameters<RowBridgeHandler<Id>>[0]): void;

  /** Forwarded from the grid's `selection` event; `null` when nothing is selected. */
  onSelectionChange?(selection: Selection | null): void;
  /** Forwarded from the grid's `scroll` event. */
  onViewportChange?(event: GridEvents["scroll"]): void;

  /** Forwarded when a cell editor opens. */
  onEditBegin?(event: GridEvents["edit-begin"]): void;

  /** Forwarded after a cell editor commits. */
  onEditCommit?(event: GridEvents["edit-commit"]): void;

  /** Forwarded whenever the active search result changes. */
  onSearch?(result: GridEvents["search"]): void;
  /** Forwarded whenever command availability or formatting activity changes. */
  onCommandStateChange?(event: GridEvents["command-state-change"]): void;

  /** Forwarded after the visible sheet changes. */
  onActiveSheetChange?(event: GridEvents["active-sheet"]): void;

  /** Forwarded when a Grid mutation is rejected. */
  onMutationRejected?(event: GridEvents["mutation-rejected"]): void;

  /** Forwarded when worker rendering falls back to the main-thread canvas renderer. */
  onRendererFallback?(event: GridEvents["renderer-fallback"]): void;

  /** Forwarded when a datasource request fails. */
  onDatasourceError?(event: GridEvents["datasource-error"]): void;

  /** Forwarded when texts of the data don't fit their column. */
  onDataProblem?(problem: GridEvents["data-problem"]): void;

  /** Forwarded when the shown rows start or stop waiting on the datasource. */
  onLoadingChange?(event: GridEvents["loading-change"]): void;

  /** Forwarded when a built-in XLSX export action fails. */
  onExportError?(event: GridEvents["export-error"]): void;

  /** Forwarded after the user changes keys in the Keyboard shortcuts dialog. */
  onKeyBindingsChange?(event: GridEvents["key-bindings-change"]): void;
  /** Forwarded after the user changes a list in the Custom Lists dialog. */
  onCustomListsChange?(event: GridEvents["custom-lists-change"]): void;
  /** Forwarded after the row selection column's checked rows change. */
  onRowSelectionChange?(event: GridEvents["row-selection-change"]): void;
}

/**
 * The handle returned by {@link createGridController}. It holds the live grid,
 * a theme passthrough, and a single teardown that detaches every subscription
 * and destroys the grid.
 */
export interface GridController {
  /** The imperative core grid this controller owns. */
  readonly grid: Grid;

  /**
   * Apply the host's theme prop. It replaces the theme options through
   * {@link Grid.replaceTheme}; `undefined` restores CSS/default resolution.
   */
  setTheme(theme: Partial<Theme> | undefined): void;
  /** Update editability without replacing the owned grid. */
  setReadOnly(readOnly: boolean): void;

  /** Update built-in chrome and keyboard configuration without replacing the grid. */
  setConfig(config: GridConfig | undefined): void;

  /**
   * Live-update the render overscan without replacing the grid; `undefined`
   * restores the default.
   */
  setOverscan(overscan: number | undefined): void;
  /**
   * Live-update the minimum rendered column count without emitting user edits.
   */
  setMinColumns(minColumns: number | undefined): void;

  /** Detach every event subscription and destroy the grid. Call exactly once. */
  destroy(): void;
}

/**
 * Create a grid and wire up its events and teardown. The React/Vue/Svelte
 * adapters (and any plain host) share this single, drift-free implementation
 * instead of each re-deriving the same create → subscribe → teardown behavior.
 *
 * It starts the engine like {@link createGrid}. The handlers are attached when
 * the grid is made; what happens before the promise resolves reaches them, in
 * order, just before it does.
 *
 * ## Live handlers
 * `handlers` is held **by reference**, not copied. Every event reads the
 * object's *current* fields (`handlers.onGridChange?.(…)`), so a host may swap
 * callbacks without rebuilding the grid. Framework adapters must mutate the
 * shared object only from their commit lifecycle; mutating it during render can
 * expose callbacks from work that never commits.
 *
 * @param host - Element the grid mounts into.
 * @param options - Options as for {@link createGrid}.
 * @param handlers - Event callbacks. Each event reads them again, so the host can change them in place after it commits.
 * @param rowBridge - Turns each change into row-level changes for `handlers.onRowDelta`; omit it when you do not need them.
 */
export async function createGridController<Id extends RowBridgeId = RowBridgeId>(
  host: HTMLElement,
  options: CreateGridOptions,
  handlers: GridControllerHandlers<Id>,
  rowBridge?: RowBridge<Id>,
): Promise<GridController> {
  return await startGridController(host, options, handlers, rowBridge);
}

/** {@link createGridController}, and `paintedEarly` when values show before it resolves. */
export async function startGridController<Id extends RowBridgeId>(
  host: HTMLElement,
  options: CreateGridOptions,
  handlers: GridControllerHandlers<Id>,
  rowBridge?: RowBridge<Id>,
  paintedEarly?: () => void,
): Promise<GridController> {
  let connection: GridConnection | undefined;
  const grid = await startGrid(host, options, {
    made: (made) => {
      connection = connect(made, handlers, rowBridge);
    },
    paintedEarly,
  });
  const { controller, deliver } = connection ?? connect(grid, handlers, rowBridge);
  deliver();
  return controller;
}

/** {@link createGridController} at once, for a page whose engine is complete. */
export function buildGridController<Id extends RowBridgeId>(
  host: HTMLElement,
  options: GridOptions,
  handlers: GridControllerHandlers<Id>,
  rowBridge?: RowBridge<Id>,
): GridController {
  const { controller, deliver } = connect(buildGrid(host, options), handlers, rowBridge);
  deliver();
  return controller;
}

interface GridConnection {
  readonly controller: GridController;
  /** Hands over the events that waited; later ones go to the handlers at once. */
  deliver(): void;
}

function connect<Id extends RowBridgeId>(
  grid: Grid,
  handlers: GridControllerHandlers<Id>,
  rowBridge: RowBridge<Id> | undefined,
): GridConnection {
  grid.store.setDetailedChangeCapture?.(rowBridge !== undefined);

  /** Events of a grid that the app doesn't have yet; a grid that is made again drops them. */
  let waiting: (() => void)[] | undefined = [];
  const forward =
    <Event>(handle: (event: Event) => void) =>
    (event: Event): void => {
      if (waiting) waiting.push(() => handle(event));
      else handle(event);
    };

  // A command-state snapshot reads up to `COMMAND_STATE_CELL_LIMIT` selected
  // cells, so the grid must only compute one while a host handler can consume
  // it. Presence is read from `handlers` at each point that runs just before an
  // emission, so a host that adds or drops the handler later is picked up by the
  // next such call without rebuilding the grid.
  let destroyed = false;
  let command_state_unsubscribe: (() => void) | undefined;
  const sync_command_state_subscription = (): void => {
    if (destroyed || waiting) return;
    const wanted = handlers.onCommandStateChange !== undefined;
    if (wanted === (command_state_unsubscribe !== undefined)) return;
    if (!wanted) {
      command_state_unsubscribe?.();
      command_state_unsubscribe = undefined;
      return;
    }
    command_state_unsubscribe = grid.on("command-state-change", (event) =>
      handlers.onCommandStateChange?.(event),
    );
  };

  // `setSelection` and store changes reach the controller through the
  // subscriptions below, but these Grid calls emit command state without
  // passing through a controller method, so a direct call must refresh too.
  const grid_set_read_only = grid.setReadOnly.bind(grid);
  const grid_undo = grid.undo.bind(grid);
  const grid_redo = grid.redo.bind(grid);
  grid.setReadOnly = (read_only) => {
    sync_command_state_subscription();
    grid_set_read_only(read_only);
  };
  grid.undo = () => {
    sync_command_state_subscription();
    grid_undo();
  };
  grid.redo = () => {
    sync_command_state_subscription();
    grid_redo();
  };

  // Each closure reads `handlers.*` lazily, so mutating a field on the passed
  // handlers object takes effect on the next event without resubscribing.
  const unsubscribes: Array<() => void> = [
    grid.on(
      "change",
      forward((event) => {
        sync_command_state_subscription();
        handlers.onGridChange?.(event);
        const projection = rowBridge?.project(event);
        if (projection) handlers.onRowDelta?.(projection);
        // A host callback may add or drop the handler just before the queued
        // command-state emission, so reconcile again after calling it.
        sync_command_state_subscription();
      }),
    ),
    grid.on(
      "selection",
      forward((event) => {
        sync_command_state_subscription();
        handlers.onSelectionChange?.(event.selection);
        sync_command_state_subscription();
      }),
    ),
    grid.on(
      "scroll",
      forward((event) => handlers.onViewportChange?.(event)),
    ),
    grid.on(
      "edit-begin",
      forward((event) => handlers.onEditBegin?.(event)),
    ),
    grid.on(
      "edit-commit",
      forward((event) => handlers.onEditCommit?.(event)),
    ),
    grid.on(
      "search",
      forward((result) => handlers.onSearch?.(result)),
    ),
    grid.on(
      "active-sheet",
      forward((event) => handlers.onActiveSheetChange?.(event)),
    ),
    grid.on(
      "mutation-rejected",
      forward((event) => handlers.onMutationRejected?.(event)),
    ),
    grid.on(
      "renderer-fallback",
      forward((event) => handlers.onRendererFallback?.(event)),
    ),
    grid.on(
      "datasource-error",
      forward((event) => handlers.onDatasourceError?.(event)),
    ),
    grid.on(
      "data-problem",
      forward((problem) => handlers.onDataProblem?.(problem)),
    ),
    grid.on(
      "loading-change",
      forward((event) => handlers.onLoadingChange?.(event)),
    ),
    grid.on(
      "export-error",
      forward((event) => handlers.onExportError?.(event)),
    ),
    grid.on(
      "key-bindings-change",
      forward((event) => handlers.onKeyBindingsChange?.(event)),
    ),
    grid.on(
      "custom-lists-change",
      forward((event) => handlers.onCustomListsChange?.(event)),
    ),
    grid.on(
      "row-selection-change",
      forward((event) => handlers.onRowSelectionChange?.(event)),
    ),
  ];

  const destroy = (): void => {
    if (destroyed) return;
    destroyed = true;
    for (const unsubscribe of unsubscribes) {
      unsubscribe();
    }
    command_state_unsubscribe?.();
    command_state_unsubscribe = undefined;

    grid.store.setDetailedChangeCapture?.(false);
    grid.destroy();
  };

  const controller: GridController = {
    grid,

    setTheme(theme) {
      grid.replaceTheme(theme);
    },
    setReadOnly(read_only) {
      grid.setReadOnly(read_only);
    },

    setConfig(config) {
      grid.setConfig(config);
    },

    setOverscan(overscan) {
      grid.setOverscan(overscan);
    },
    setMinColumns(min_columns) {
      grid.setMinColumns(min_columns);
    },

    destroy,
  };

  return {
    controller,
    deliver() {
      const events = waiting ?? [];
      waiting = undefined;
      sync_command_state_subscription();
      for (const handle of events) {
        try {
          handle();
        } catch (error) {
          // One handler that throws must not cost the app the later events, or the grid.
          reportError(error);
        }
      }
    },
  };
}
