import type { EngineSource } from "./engine.js";
import { errorMessage } from "./error-text.js";
import { isSheetwriteError, SheetwriteError } from "./errors.js";
import { initSheetwrite, isSheetwriteReady, whenFirstFramePainted } from "./grid.js";
import { Scope, ScopeSlot } from "./scope.js";

export { type GridSkeletonOptions, gridSkeletonStyle } from "./skeleton.js";

export {
  isSheetwriteError,
  SHEETWRITE_ERROR_CODES,
  SHEETWRITE_ERROR_OPERATIONS,
  SheetwriteError,
  type SheetwriteErrorCode,
  type SheetwriteErrorContext,
  type SheetwriteErrorEnvelope,
  type SheetwriteErrorOperation,
} from "./errors.js";

export {
  createRowBridge,
  RowBridge,
  type RowBridgeCell,
  type RowBridgeClearDelta,
  type RowBridgeColumn,
  type RowBridgeDelta,
  type RowBridgeFillDelta,
  type RowBridgeHandler,
  type RowBridgeHostActionDelta,
  type RowBridgeId,
  type RowBridgeInsertContext,
  type RowBridgeMetadataDelta,
  type RowBridgeOptions,
  type RowBridgePasteDelta,
  type RowBridgeProjection,
  type RowBridgeRangeDelta,
  type RowBridgeReconciliationInput,
  type RowBridgeReconciliationStatus,
  type RowBridgeRowStructureDelta,
  type RowBridgeTransaction,
  type RowBridgeUnprojectableDelta,
  rowBridgeTransactionId,
} from "./row-bridge.js";

import {
  createRowBridge,
  type RowBridgeHandler,
  type RowBridgeId,
  type RowBridge as RowBridgeInstance,
  type RowBridgeOptions,
} from "./row-bridge.js";
import type {
  CellScalar,
  ColumnCellStyle,
  ChangeEvent,
  ColumnarData,
  DataColumnType,
  Grid,
  GridEvents,
  GridOptions,
  Selection,
  Workbook,
} from "./types.js";
import type { Style } from "./types/style.js";

export {
  createGridController,
  type GridController,
  type GridControllerHandlers,
} from "./grid-controller.js";

import { DEFAULT_SHEET_ID } from "./grid-constants.js";
import {
  buildGridController,
  type GridController,
  startGridController,
} from "./grid-controller.js";

/** Classification of adapter options as live-updatable or reset-sensitive. */
export const GRID_OPTION_POLICY = {
  workbook: "reset",
  data: "reset",
  datasource: "reset",
  datasourceStorage: "reset",
  renderer: "reset",
  progress: "reset",
  workerUrl: "reset",
  presentation: "reset",
  renderers: "reset",
  editors: "reset",
  rowSelection: "reset",
  datePicker: "reset",
  protectionResolver: "reset",
  mutationPolicy: "reset",
  transactionResourceLimits: "reset",
  hyperlinkActivation: "reset",
  addons: "reset",
  theme: "live",
  readOnly: "live",
  config: "live",
  overscan: "live",
  minColumns: "live",
} as const satisfies Record<keyof GridOptions, "reset" | "live">;

/** A prop change that makes a framework component replace its Grid. */
export type GridResetReason = "input-reset" | "renderer-reset";
/** Why a framework component reported a new ready Grid. */
export type GridReadyReason = "initial" | GridResetReason;

/** The ready grid a framework component reports, with its generation number and why it was created. */
export interface GridReadyEvent {
  /** The grid that is now ready; the component replaces it when a prop resets the grid. */
  grid: Grid;
  /** Starts at 1 and goes up by one each time the component replaces its Grid. */
  generation: number;
  /** Whether readiness followed first initialization, an input reset, or a renderer reset. */
  reason: GridReadyReason;
}

/** Framework-neutral readiness, change, and error callbacks shared by adapters. */
export interface GridAdapterEventHandlers<Id extends RowBridgeId = RowBridgeId> {
  /** Receives every committed Grid change, including its applied transaction. */
  onGridChange?: (event: ChangeEvent) => void;
  /** Receives the changes to your rows when a row bridge is attached. */
  onRowDelta?: RowBridgeHandler<Id>;
  /** Receives the current selection, or `null` after it is cleared. */
  onSelectionChange?: (selection: Selection | null) => void;
  /** Receives visible row bounds and vertical scroll offset after scrolling. */
  onViewportChange?: (event: GridEvents["scroll"]) => void;
  /** Fires when cell editing begins. */
  onEditBegin?: (event: GridEvents["edit-begin"]) => void;
  /** Fires after an edit commits its parsed cell value. */
  onEditCommit?: (event: GridEvents["edit-commit"]) => void;
  /** Receives refreshed search matches and active-match index. */
  onSearch?: (result: GridEvents["search"]) => void;
  /** Fires after the visible sheet changes. */
  onActiveSheetChange?: (event: GridEvents["active-sheet"]) => void;
  /** Receives observable undo/redo and formatting command state. */
  onCommandStateChange?: (event: GridEvents["command-state-change"]) => void;
  /** Receives structured issues when a Grid mutation is rejected. */
  onMutationRejected?: (event: GridEvents["mutation-rejected"]) => void;
  /** Fires when worker rendering falls back to the main-thread canvas renderer. */
  onRendererFallback?: (event: GridEvents["renderer-fallback"]) => void;
  /** Receives failed datasource requests and their errors. */
  onDatasourceError?: (event: GridEvents["datasource-error"]) => void;
  /** Receives, once for each column, texts of your data that don't fit the column's type. */
  onDataProblem?: (problem: GridEvents["data-problem"]) => void;
  /** Fires when the rows the grid shows start or stop waiting on the datasource. */
  onLoadingChange?: (event: GridEvents["loading-change"]) => void;
  /** Receives failures from built-in XLSX export actions. */
  onExportError?: (event: GridEvents["export-error"]) => void;
  /** Receives the user's key bindings after each change in the Keyboard shortcuts dialog. */
  onKeyBindingsChange?: (event: GridEvents["key-bindings-change"]) => void;
  /** Receives the user's custom lists after each change in the Custom Lists dialog. */
  onCustomListsChange?: (event: GridEvents["custom-lists-change"]) => void;
  /** Receives the row selection column's checked rows after each change. */
  onRowSelectionChange?: (event: GridEvents["row-selection-change"]) => void;
  /** Fires after the adapter publishes a ready Grid generation. */
  onReady?: (event: GridReadyEvent) => void;
  /** Receives a WASM initialization failure while the adapter remains mounted. */
  onInitializationError?: (error: SheetwriteError) => void;
}

/**
 * Every event handler the framework adapters forward, with the event name the
 * Vue adapter emits for it. It is keyed by `GridAdapterEventHandlers`, so a
 * handler added there fails the typecheck until it is listed here, and each
 * adapter checks its own props or emits against this list.
 */
export const GRID_ADAPTER_EVENTS = {
  onGridChange: "grid-change",
  onRowDelta: "row-delta",
  onSelectionChange: "selection-change",
  onViewportChange: "viewport-change",
  onEditBegin: "edit-begin",
  onEditCommit: "edit-commit",
  onSearch: "search",
  onActiveSheetChange: "active-sheet-change",
  onCommandStateChange: "command-state-change",
  onMutationRejected: "mutation-rejected",
  onRendererFallback: "renderer-fallback",
  onDatasourceError: "datasource-error",
  onDataProblem: "data-problem",
  onLoadingChange: "loading-change",
  onExportError: "export-error",
  onKeyBindingsChange: "key-bindings-change",
  onCustomListsChange: "custom-lists-change",
  onRowSelectionChange: "row-selection-change",
  onReady: "ready",
  onInitializationError: "initialization-error",
} as const satisfies Record<keyof GridAdapterEventHandlers, string>;

/** The name of an adapter event handler prop, such as `onGridChange`. */
export type GridAdapterEventHandlerName = keyof typeof GRID_ADAPTER_EVENTS;

/** The event name the Vue adapter emits, such as `grid-change`. */
export type GridAdapterEventName = (typeof GRID_ADAPTER_EVENTS)[GridAdapterEventHandlerName];

/**
 * An adapter's own handlers for every event of `GRID_ADAPTER_EVENTS`: each key
 * is required, though its value may be `undefined`, so a new event fails the
 * typecheck of an adapter that does not handle it.
 */
export type GridAdapterEventForwarders<Id extends RowBridgeId = RowBridgeId> = {
  [Name in GridAdapterEventHandlerName]: GridAdapterEventHandlers<Id>[Name];
};

/** `props` without the component's event handlers, such as the attributes it puts on its element. */
export function withoutAdapterEventHandlers<Props extends object>(
  props: Props,
): Omit<Props, GridAdapterEventHandlerName> {
  const rest: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(props)) {
    if (!Object.hasOwn(GRID_ADAPTER_EVENTS, key)) rest[key] = value;
  }
  // The loop copied every own key of `props` except the handler names.
  return rest as Omit<Props, GridAdapterEventHandlerName>;
}

/**
 * The handlers an adapter passes to `createAdapterGridController`: each one
 * calls the handler that `current()` returns when its event fires, so a host
 * can replace its handlers without a remount. `onCommandStateChange` is
 * defined only while the current handlers have one, because the controller
 * derives command state only while someone listens.
 */
export function forwardAdapterEvents<Id extends RowBridgeId = RowBridgeId>(
  current: () => GridAdapterEventHandlers<Id> | null | undefined,
): GridAdapterEventHandlers<Id> {
  const forward_command_state_change = (event: GridEvents["command-state-change"]): void =>
    current()?.onCommandStateChange?.(event);
  const forwarded: GridAdapterEventForwarders<Id> = {
    onGridChange: (event) => current()?.onGridChange?.(event),
    onRowDelta: (projection) => current()?.onRowDelta?.(projection),
    onSelectionChange: (selection) => current()?.onSelectionChange?.(selection),
    onViewportChange: (event) => current()?.onViewportChange?.(event),
    onEditBegin: (event) => current()?.onEditBegin?.(event),
    onEditCommit: (event) => current()?.onEditCommit?.(event),
    onSearch: (result) => current()?.onSearch?.(result),
    onActiveSheetChange: (event) => current()?.onActiveSheetChange?.(event),
    get onCommandStateChange() {
      return current()?.onCommandStateChange === undefined
        ? undefined
        : forward_command_state_change;
    },
    onMutationRejected: (event) => current()?.onMutationRejected?.(event),
    onRendererFallback: (event) => current()?.onRendererFallback?.(event),
    onDatasourceError: (event) => current()?.onDatasourceError?.(event),
    onDataProblem: (problem) => current()?.onDataProblem?.(problem),
    onLoadingChange: (event) => current()?.onLoadingChange?.(event),
    onExportError: (event) => current()?.onExportError?.(event),
    onKeyBindingsChange: (event) => current()?.onKeyBindingsChange?.(event),
    onCustomListsChange: (event) => current()?.onCustomListsChange?.(event),
    onRowSelectionChange: (event) => current()?.onRowSelectionChange?.(event),
    onReady: (event) => current()?.onReady?.(event),
    onInitializationError: (error) => current()?.onInitializationError?.(error),
  };
  return forwarded;
}

/** Optional explicit WASM source and initialization error callback for adapters. */
export interface SheetwriteInitializationProps {
  /**
   * Explicit source passed to process-wide WASM initialization. The first
   * source wins: a different source after initialization is ignored with a
   * warning, and a different source while initialization is in flight makes
   * that call fail with `initialization-failed`.
   */
  wasmSource?: EngineSource;
  /** Called when WASM initialization fails while the adapter is mounted. */
  onInitializationError?: (error: SheetwriteError) => void;
}

/** Explicit width and height accepted by framework adapters. */
export type GridSizeProps =
  | {
      /** Host height in CSS pixels for numbers or any CSS length string. */
      height: number | string;
      /** Mutually exclusive with an explicit `height`. */
      fill?: never;
    }
  | {
      /** Fills the parent's available width and height. */
      fill: true;
      /** Mutually exclusive with `fill`. */
      height?: never;
    };

/** Optional width and height accepted by advanced framework adapters. */
export interface OptionalGridSizeProps {
  /** Host height: a number of CSS pixels or any CSS length string. */
  height?: number | string;
  /** Fill the parent's width and height instead of using `height`. */
  fill?: true;
}

/**
 * Converts a component's size props into a style object for its element.
 *
 * @returns CSS properties for the element, in camel case; empty when neither prop is set.
 */
export function gridSizeStyle(size: OptionalGridSizeProps): Record<string, string> {
  if (size.fill) return { width: "100%", height: "100%", minHeight: "0" };
  if (size.height !== undefined) {
    return {
      width: "100%",
      height: typeof size.height === "number" ? `${size.height}px` : size.height,
    };
  }
  return {};
}

/**
 * Enforces the size rule of the simple `Sheetwrite` components: exactly one of
 * `height` or `fill`. Adapters call it while rendering, before a Grid mounts.
 */
export function assertGridSize(size: OptionalGridSizeProps): void {
  if ((size.height !== undefined) === (size.fill === true)) {
    throw new SheetwriteError(
      "invalid-argument",
      "create-grid",
      errorMessage(
        "grid-size-needs-height-or-fill",
        "Sheetwrite: provide exactly one of height or fill",
      ),
    );
  }
}

const GRID_OPTION_KEYS = Object.keys(GRID_OPTION_POLICY) as Array<keyof GridOptions>;

/**
 * Extracts advanced GridOptions from framework adapter props.
 *
 * @param source - The component's props; keys that are not grid options are left out.
 */
export function extractGridOptions(source: Record<string, unknown>): GridOptions {
  const options: Partial<GridOptions> = {};
  for (const key of GRID_OPTION_KEYS) {
    if (key in source) Object.assign(options, { [key]: source[key] });
  }
  return options as GridOptions;
}

function is_plain_object(value: unknown): value is Record<string, unknown> {
  return (
    typeof value === "object" && value !== null && Object.getPrototypeOf(value) === Object.prototype
  );
}

/**
 * Whether an option changed. The settings of `rowSelection` and `datePicker`
 * are plain data that components write inline, a new object on every render,
 * so they compare by their fields.
 */
function is_changed(key: keyof GridOptions, previous: GridOptions, next: GridOptions): boolean {
  const before: unknown = previous[key];
  const after: unknown = next[key];
  if (before === after) return false;
  if (key !== "rowSelection" && key !== "datePicker") return true;
  if (!is_plain_object(before) || !is_plain_object(after)) return true;

  const fields = new Set([...Object.keys(before), ...Object.keys(after)]);
  return [...fields].some((field) => before[field] !== after[field]);
}

/**
 * Returns the first reset-sensitive adapter input that changed, if any.
 *
 * @returns `renderer-reset` for a renderer change, `input-reset` for another
 *   option that needs a new grid, or `null` when the grid can stay.
 */
export function getGridResetReason(
  previous: GridOptions,
  next: GridOptions,
): GridResetReason | null {
  for (const key of GRID_OPTION_KEYS) {
    if (GRID_OPTION_POLICY[key] !== "reset" || !is_changed(key, previous, next)) continue;
    return key === "renderer" || key === "workerUrl" || key === "renderers"
      ? "renderer-reset"
      : "input-reset";
  }
  return null;
}

/** Applies live-updatable adapter option changes to an existing Grid. */
export function applyChangedLiveGridOptions(
  controller: GridController,
  previous: GridOptions,
  next: GridOptions,
): void {
  if (previous.theme !== next.theme) controller.setTheme(next.theme);
  if (previous.readOnly !== next.readOnly) controller.setReadOnly(next.readOnly ?? false);
  if (previous.config !== next.config) controller.setConfig(next.config);
  if (previous.overscan !== next.overscan) controller.setOverscan(next.overscan);
  if (previous.minColumns !== next.minColumns) controller.setMinColumns(next.minColumns);
}

/** Committed inputs to a framework adapter lifetime. */
export interface AdapterGridInput<Id extends RowBridgeId = RowBridgeId> {
  /** Options for the grid; the renderer defaults to `canvas` and `readOnly` to `false`. */
  options: GridOptions;
  /** Turns grid changes into row changes; a different bridge creates a new grid. */
  rowBridge?: RowBridgeInstance<Id>;
  /**
   * Where to load the engine's WASM from. A changed source runs
   * initialization again, which keeps the module that loaded first.
   */
  wasmSource?: SheetwriteInitializationProps["wasmSource"];
}

/** Hooks a framework component implements to schedule work and hand out the grid. */
export interface GridPublicationAdapter {
  /** Resolves only after your code can reach the grid. */
  publish(grid: Grid | null): void | Promise<void>;
  /**
   * Called when WASM initialization starts or fails, and with `"ready"` once
   * the grid's first frame is painted and the host's `.sheetwrite-fallback`
   * cover has faded. Adapters show their cover until then.
   */
  setInitializationState(state: "loading" | "ready" | "error"): void;
  /**
   * Receives asynchronous construction or consumer failures unchanged.
   * The value may be any thrown value, including a SheetwriteError from construction;
   * it is never reclassified as an initialization error.
   */
  reportConsumerFailure(thrown: unknown): void;
}

/** Owns adapter attachment and monotonically numbered Grid generations. */
export interface AdapterGridController<Id extends RowBridgeId = RowBridgeId> {
  /** Attaches to `host` and creates the first grid; throws when already mounted. */
  mount(host: HTMLElement, input: AdapterGridInput<Id>): void;
  /** Applies new inputs: live options update the grid; others replace it. */
  update(input: AdapterGridInput<Id>): void;
  /** Idempotent; a later mount preserves generation numbering. */
  unmount(): void;
}

type AdapterPhase =
  | { readonly kind: "idle" }
  /** The page's first start runs; the grid is made with `options`. */
  | { readonly kind: "starting"; readonly options: GridOptions; readonly abort: AbortController }
  | { readonly kind: "running"; readonly controller: GridController; applied: GridOptions }
  /** The engine could not start from this source, so only another source is worth a try. */
  | { readonly kind: "refused" };

const IDLE: AdapterPhase = { kind: "idle" };

/**
 * Owns initialization, replacement, publication, and retirement for framework adapters.
 *
 * @param handlers - Event callbacks, read on each event, so the adapter can change them in place.
 * @param publication - The adapter's hooks for publishing the grid and its loading state.
 * @returns A controller the component mounts, updates and unmounts with its own lifecycle.
 */
export function createAdapterGridController<Id extends RowBridgeId = RowBridgeId>(
  handlers: GridAdapterEventHandlers<Id>,
  publication: GridPublicationAdapter,
): AdapterGridController<Id> {
  let host: HTMLElement | null = null;
  let input: AdapterGridInput<Id> | null = null;
  let phase: AdapterPhase = IDLE;
  /** Whether the start that was given up last had the focus, which the next one takes over. */
  let had_focus = false;
  let previous: GridOptions | null = null;
  let generation = 0;
  let lifetime = new Scope();
  let initialization = new ScopeSlot(lifetime);

  /**
   * Publishes the initialization state. While the engine loads, and until the
   * grid's first frame is painted, the host shows the adapter's cover, so it
   * carries `aria-busy` until then or until initialization fails.
   */
  function set_initialization_state(state: "loading" | "ready" | "error"): void {
    if (state === "loading") host?.setAttribute("aria-busy", "true");
    else host?.removeAttribute("aria-busy");
    publication.setInitializationState(state);
  }

  /** Gives up a start, or retires the grid that runs. */
  function end(): void {
    const ended = phase;
    if (ended.kind === "refused") return;
    phase = IDLE;
    if (ended.kind === "starting") {
      had_focus = host?.matches(":focus-within") ?? false;
      ended.abort.abort();
    }
    if (ended.kind !== "running") return;

    const attachment = lifetime;
    let failure: unknown;
    let failed = false;
    try {
      const pending = publication.publish(null);
      if (pending)
        void pending.catch((error) => {
          if (!attachment.closed) publication.reportConsumerFailure(error);
        });
    } catch (error) {
      failure = error;
      failed = true;
    }
    try {
      ended.controller.destroy();
    } catch (error) {
      failure = failed ? new AggregateError([failure, error], "Grid retirement failed") : error;
      failed = true;
    }
    if (failed) throw failure;
  }

  /** Makes the grid at once when the engine is complete; otherwise it starts with the engine. */
  function create(): void {
    if (!host || !input || phase.kind === "running" || phase.kind === "starting") return;
    const { options, rowBridge: row_bridge } = input;
    if (isSheetwriteReady()) {
      adopt(buildGridController(host, options, handlers, row_bridge), options);
    } else if (phase.kind === "idle") {
      start(host, input);
    }
  }

  function start(
    element: HTMLElement,
    { options, rowBridge: row_bridge, wasmSource: wasm_source }: AdapterGridInput<Id>,
  ): void {
    const abort = new AbortController();
    const attempt: AdapterPhase = { kind: "starting", options, abort };
    const operation = initialization.next();
    const attachment = lifetime;
    phase = attempt;
    set_initialization_state("loading");
    const start_options = { ...options, engine: { source: wasm_source }, signal: abort.signal };
    const uncover = (): void => {
      if (phase === attempt) set_initialization_state("ready");
    };
    const hooks = { paintedEarly: uncover, hadFocus: had_focus };
    had_focus = false;
    startGridController(element, start_options, handlers, row_bridge, hooks)
      .then(
        (created) => {
          if (phase !== attempt) return created.destroy();
          phase = IDLE;
          // Options may have changed while it started; those that need a new grid gave up the start.
          const latest = input?.options ?? options;
          applyChangedLiveGridOptions(created, options, latest);
          adopt(created, latest);
        },
        (error: unknown) => {
          if (phase !== attempt) return;
          phase = IDLE;
          if (!(isSheetwriteError(error) && error.operation === "initialize")) throw error;
          phase = { kind: "refused" };
          if (operation.closed) return;
          set_initialization_state("error");
          handlers.onInitializationError?.(error as SheetwriteError);
        },
      )
      .catch((error) => {
        if (!attachment.closed) publication.reportConsumerFailure(error);
      });
  }

  function adopt(created: GridController, options: GridOptions): void {
    const reason =
      generation === 0
        ? "initial"
        : ((previous && getGridResetReason(previous, options)) ?? "input-reset");
    const running: AdapterPhase = { kind: "running", controller: created, applied: options };
    phase = running;
    previous = options;
    const current_generation = ++generation;
    const attachment = lifetime;
    function failed(error: unknown): void {
      if (attachment.closed || phase !== running) return;
      try {
        end();
      } catch (cleanup_error) {
        throw new AggregateError([error, cleanup_error], "Grid publication and retirement failed");
      }
      throw error;
    }
    function ready(): void {
      if (attachment.closed || phase !== running) return;
      try {
        handlers.onReady?.({ grid: created.grid, generation: current_generation, reason });
      } catch (error) {
        failed(error);
        return;
      }
      // The host's cover stays until the grid's first frame is on screen, so
      // a slow renderer start never shows an empty box.
      whenFirstFramePainted(created.grid, uncover);
    }
    /** Lets the framework remove the cover from the painted grid. */
    function uncover(): void {
      if (attachment.closed || phase !== running) return;
      try {
        set_initialization_state("ready");
      } catch (error) {
        publication.reportConsumerFailure(error);
      }
    }
    try {
      const pending = publication.publish(created.grid);
      if (pending) {
        void pending.then(ready, failed).catch((error) => {
          if (!attachment.closed) publication.reportConsumerFailure(error);
        });
      } else {
        ready();
      }
    } catch (error) {
      if (phase !== running) throw error;
      failed(error);
    }
  }

  /** Checks a source beside an engine that runs or starts already; it keeps the one it has. */
  function check_source(source: SheetwriteInitializationProps["wasmSource"]): void {
    const operation = initialization.next();
    const attachment = lifetime;
    const was_ready = isSheetwriteReady();
    initSheetwrite({ source })
      .then(
        () => {
          // The source can work where the one before it was refused.
          if (!was_ready) create();
        },
        (error: SheetwriteError) => {
          if (operation.closed) return;
          set_initialization_state("error");
          handlers.onInitializationError?.(error);
        },
      )
      .catch((error) => {
        if (!attachment.closed) publication.reportConsumerFailure(error);
      });
  }

  function update(next: AdapterGridInput<Id>): void {
    const old = input;
    input = {
      ...next,
      options: {
        ...next.options,
        renderer: next.options.renderer ?? "canvas",
        readOnly: next.options.readOnly ?? false,
      },
    };
    if (!host) return;
    const source_changed = !old || old.wasmSource !== input.wasmSource;
    if (
      old &&
      (getGridResetReason(old.options, input.options) || old.rowBridge !== input.rowBridge)
    ) {
      end();
    }
    if (phase.kind === "running") {
      applyChangedLiveGridOptions(phase.controller, phase.applied, input.options);
      phase.applied = input.options;
    }
    if (source_changed) {
      if (phase.kind === "refused") phase = IDLE;
      if (phase.kind === "starting" || isSheetwriteReady()) check_source(input.wasmSource);
    }
    create();
  }

  return {
    mount(element, next) {
      if (host) throw new Error("Adapter lifetime is already mounted");
      host = element;
      lifetime = new Scope();
      initialization = new ScopeSlot(lifetime);
      input = null;
      update(next);
    },
    update,
    unmount() {
      host?.removeAttribute("aria-busy");
      host = null;
      lifetime.close();
      end();
    },
  };
}

/** Default pixel width assigned to simple adapter columns. */
export const DEFAULT_SIMPLE_COLUMN_WIDTH = 120;

/** Column definition accepted by the adapters’ simple row-object API. */
export interface SimpleColumn<Row extends Record<string, CellScalar>> {
  /** Non-empty row-object key, unique within the column list. */
  key: keyof Row & string;
  /** Semantic title painted in data-grid mode and written by table exports. */
  title: string;
  /** Unzoomed width in CSS pixels; defaults to 120. */
  width?: number;
  /**
   * What the column holds. The texts of a `number` or `date` column are read as
   * numbers or dates (see {@link DataColumnTypes}). Without a `numberFormat`, a
   * `date` column gets `m/d/yyyy` and a `text` column `@`.
   */
  type?: DataColumnType | "text";
  /** Excel number-format code, such as `$#,##0.00`. */
  numberFormat?: string;
  /** Style applied to the painted column header. */
  headerStyle?: Style;
  /** Name of a custom editor registered through `GridOptions.editors`. */
  editor?: string;
  /** Base style merged beneath cell-specific styles. */
  cellStyle?: ColumnCellStyle;
  /** Set to `false` to exclude the column from the live view and table exports. */
  visible?: boolean;
}

/** Framework-neutral simple columns, rows, sizing, and grid options. */
export interface SimpleSheetwriteOptions<
  Row extends Record<string, CellScalar>,
  Id extends RowBridgeId = RowBridgeId,
> {
  /** The columns, in display order; keys and titles must be non-empty and keys unique. */
  columns: readonly SimpleColumn<Row>[];
  /** The rows the grid starts with; later changes to this array are not read. */
  defaultRows: readonly Row[];
  /** Name of the one sheet; defaults to `Sheet 1`. */
  sheetName?: string;
  /** Opt-in stable data-row identity extractor. */
  getRowId?: (row: Row, index: number) => Id;
  /** Optional identity factory for rows inserted by the Grid. */
  createRowId?: RowBridgeOptions<Row, Id>["createRowId"];
}

/**
 * Creates the optional row bridge for a simple data-first input.
 *
 * @param options - The simple columns and rows, with `getRowId` for row identity.
 * @returns A row bridge, or `undefined` when `options.getRowId` is not set.
 */
export function createSimpleRowBridge<
  Row extends Record<string, CellScalar>,
  Id extends RowBridgeId = RowBridgeId,
>(options: SimpleSheetwriteOptions<Row, Id>): RowBridgeInstance<Id> | undefined {
  if (!options.getRowId) return undefined;
  return createRowBridge<Row, Id>({
    columns: options.columns,
    defaultRows: options.defaultRows,
    getRowId: options.getRowId,
    ...(options.createRowId === undefined ? {} : { createRowId: options.createRowId }),
  });
}

/** Normalized workbook and columnar data produced from simple adapter props. */
export interface SimpleGridInput {
  /** A one-sheet workbook with a column for each simple column. */
  workbook: Workbook;
  /** The rows' values, column by column. */
  data: ColumnarData;
  /** Simple row-object input always opts into semantic data-grid presentation. */
  presentation: "data-grid";
}

const FORMAT_OF_TYPE = { number: undefined, date: "m/d/yyyy", text: "@" } as const;

function invalid_simple_column(message: string): SheetwriteError {
  return new SheetwriteError("invalid-argument", "create-grid", message);
}

/**
 * Builds grid input from simple columns and row objects. The result is the
 * canonical workbook and columnar input.
 *
 * @param options - The simple columns, rows and sheet name.
 * @throws SheetwriteError with code `invalid-argument` when a column has no key or
 *   title or an unknown type, or two columns share a key.
 */
export function createSimpleGridInput<Row extends Record<string, CellScalar>>(
  options: SimpleSheetwriteOptions<Row>,
): SimpleGridInput {
  const keys = new Set<string>();
  const columns = options.columns.map((column) => {
    if (!column.key) {
      throw invalid_simple_column("Sheetwrite: every simple column requires a non-empty key");
    }
    if (!column.title)
      throw invalid_simple_column("Sheetwrite: every simple column requires a title");
    if (keys.has(column.key)) {
      throw invalid_simple_column(`Sheetwrite: duplicate simple column key "${column.key}"`);
    }
    keys.add(column.key);
    if (column.type !== undefined && !Object.hasOwn(FORMAT_OF_TYPE, column.type)) {
      throw invalid_simple_column(
        `Sheetwrite: the simple column "${column.key}" has the type "${column.type}". Use "number", "date" or "text". Instead of "general", leave type out; instead of "currency", use "number" with a numberFormat`,
      );
    }
    return {
      key: column.key,
      header: column.title,
      width: column.width ?? DEFAULT_SIMPLE_COLUMN_WIDTH,
      numberFormat: column.numberFormat ?? (column.type && FORMAT_OF_TYPE[column.type]),
      headerStyle: column.headerStyle,
      cellStyle: column.cellStyle,
      editor: column.editor,
      visible: column.visible,
    };
  });

  const data_columns: Record<string, CellScalar[]> = Object.fromEntries(
    columns.map((column) => [column.key, new Array<CellScalar>(options.defaultRows.length)]),
  );
  for (let row_index = 0; row_index < options.defaultRows.length; row_index += 1) {
    const row = options.defaultRows[row_index]!;
    for (const column of columns) data_columns[column.key]![row_index] = row[column.key] ?? null;
  }

  const column_types: Record<string, DataColumnType> = {};
  for (const { key, type } of options.columns) {
    if (type !== undefined && type !== "text") column_types[key] = type;
  }

  const sheet_id = DEFAULT_SHEET_ID;
  return {
    workbook: {
      activeSheet: sheet_id,
      sheets: [
        {
          id: sheet_id,
          name: options.sheetName ?? "Sheet 1",
          columns,
          rowCount: options.defaultRows.length,
        },
      ],
    },
    data: {
      rowCount: options.defaultRows.length,
      columns: data_columns,
      columnTypes: column_types,
    },
    presentation: "data-grid",
  };
}
