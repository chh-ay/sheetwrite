/** What `createGrid` takes: what the grid shows, its settings, and how the page starts. */

import type { EngineOptions, EngineSource } from "../engine.js";
import type { SnapshotResourceLimits } from "../snapshot-limits.js";
import type { SheetwriteAddon } from "./addon.js";
import type { GridOptions, GridSettings } from "./grid.js";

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
