/** What `createGrid` takes: what the grid shows, its settings, and how the page starts. */

import type { EngineFamily, EngineSource } from "../engine.js";
import type { SnapshotResourceLimits } from "../snapshot-limits.js";
import type { SheetwriteAddon } from "./addon.js";
import type { ColumnarData, DataSource, DataSourceStorageOptions } from "./data.js";
import type { MutationPolicyMode, ProtectionResolver, Workbook } from "./document.js";
import type {
  CellEditor,
  DatePickerOptions,
  GridConfig,
  GridPresentation,
  RowSelectionOptions,
} from "./grid.js";
import type { ProgressPresentation } from "./notice.js";
import type { CellRenderer, Theme } from "./render.js";
import type { Store } from "./store.js";
import type { TransactionResourceLimits } from "./transaction.js";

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
  /** The first values of `workbook.activeSheet`, one list per column; use instead of `datasource`. */
  data?: ColumnarData;
}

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

/** How {@link createGrid} and {@link initSheetwrite} load the engine and the page's add-ons. */
export interface EngineOptions {
  /** WASM location or bytes for bundlers that miss the asset, or the whole engine compiled. */
  source?: EngineSource;
  /**
   * Families to load with the engine, or `"all"`. By default a family loads
   * when a formula first needs it, and the formula shows `#GETTING_DATA` until
   * then; Node loads every family with the engine. Preload what a page needs
   * at once, such as every family for a headless export or a test.
   */
  preload?: "all" | readonly EngineFamily[];
  /**
   * Add-ons to install, in this order, after the engine loads. A name listed
   * twice rejects; a name that is installed already is kept.
   */
  addons?: readonly SheetwriteAddon[];
}

/** How {@link createGrid} starts, beside what the grid shows. */
export interface GridStartOptions {
  /** The engine and add-ons of the page. Only the first grid of a page starts them. */
  engine?: EngineOptions;
  /**
   * Gives up the start, for example when the component goes away while the
   * engine loads. The promise then rejects at once with the signal's reason,
   * and no grid is made; the engine goes on loading for the next one. Without
   * effect once the grid is there.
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
