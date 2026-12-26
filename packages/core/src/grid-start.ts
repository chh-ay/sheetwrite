import { GridImpl, initSheetwrite } from "./grid.js";
import { gridFromSnapshot } from "./persistence.js";
import { unlessAborted } from "./scope.js";
import { isStore } from "./store/engine-registry.js";
import type { CreateGridOptions, GridStartOptions } from "./types/grid-start.js";
import type { Grid } from "./types/grid.js";

/**
 * Loads the engine and shows a grid in the element you pass.
 *
 * @example
 * ```ts
 * import { createGrid } from "@sheetwrite/core";
 *
 * const host = document.createElement("div");
 * host.style.height = "400px";
 * document.body.append(host);
 * const grid = await createGrid(host, {
 *   workbook: {
 *     activeSheet: "sales",
 *     sheets: [{ id: "sales", name: "Sales", rowCount: 2,
 *       columns: [{ key: "amount", header: "Amount", width: 120 }] }],
 *   },
 *   data: { rowCount: 2, columns: { amount: [12, 18] } },
 * });
 * grid.scrollToCell({ sheet: "sales", row: 1, col: 0 });
 * // Call when the host view is removed.
 * grid.destroy();
 * ```
 * @param host - Element the grid renders into. The grid fills it and follows its
 *   size, so give it a height.
 * @param options - The workbook with its data, or a saved document as
 *   `snapshot`; the grid's settings; and how the engine loads.
 * @returns The grid. If the engine can't be loaded, the promise rejects with a
 *   `SheetwriteError`; if the snapshot is broken, with a `PersistenceError`.
 * @see Grid
 * @see GridOptions
 */
export async function createGrid(host: HTMLElement, options: CreateGridOptions): Promise<Grid> {
  await prepareGrid(options);
  return buildGrid(host, options);
}

/** Loads what a grid needs before {@link buildGrid} can make it. */
export async function prepareGrid({ signal, engine }: GridStartOptions): Promise<void> {
  signal?.throwIfAborted();
  const loaded = initSheetwrite(engine);
  await (signal ? unlessAborted(loaded, signal) : loaded);
  signal?.throwIfAborted();
}

/** Makes a grid at once; the engine must be loaded. */
export function buildGrid(host: HTMLElement, options: CreateGridOptions): GridImpl {
  const { engine: _engine, signal: _signal, ...rest } = options;
  if (rest.snapshot !== undefined) return gridFromSnapshot(host, rest.snapshot, rest);

  const { workbook } = rest;
  return isStore(workbook)
    ? new GridImpl(host, { ...rest, workbook: workbook.getWorkbook() }, workbook)
    : new GridImpl(host, { ...rest, workbook });
}
