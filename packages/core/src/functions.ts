import { errorMessage } from "./error-text.js";
import type { AsyncCalls } from "./functions/async-calls.js";
import { storeFunctions } from "./functions/function-list.js";
import { HostFunctionRegistry, invalidFunction } from "./functions/registry.js";
import type {
  CancelableFormulaFunction,
  FormulaFunction,
  FormulaFunctionMetadata,
} from "./functions/types.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import { recalculateHostCallers, storeEngine } from "./store/engine-registry.js";
import type { SheetwriteAddon } from "./types/addon.js";
import type { CellAddress } from "./types/coordinates.js";
import type { Grid } from "./types/grid.js";
import type { ProgressTask } from "./types/notice.js";
import type { Store } from "./types/store.js";

export {
  analyzeFormula,
  type FormulaAnalysis,
  type FormulaCall,
  type FormulaCompletion,
  type FormulaCompletionItem,
  type FormulaCompletionKind,
  type FormulaDiagnostic,
  type FormulaNames,
  type FormulaTableNames,
  type FormulaToken,
  type FormulaTokenKind,
} from "./formula-analysis.js";

export type { FormulaCellPosition, FormulaReference } from "./formula-references.js";

export {
  previewFormula,
  type FormulaPreview,
  type FormulaPreviewUnavailable,
  type FormulaPreviewValue,
} from "./formula-preview.js";

export type {
  CancelableFormulaFunction,
  FormulaArgument,
  FormulaArgumentChoice,
  FormulaArgumentMetadata,
  FormulaFunction,
  FormulaFunctionCall,
  FormulaFunctionError,
  FormulaFunctionErrorCode,
  FormulaFunctionMetadata,
  FormulaResult,
  FormulaScalar,
} from "./functions/types.js";

/** Registries by engine, so a store that never registers a function holds none. */
const registries = new WeakMap<StoreDataEngine, HostFunctionRegistry>();

function engine_of(store: Store): StoreDataEngine {
  const engine = storeEngine(store);
  if (engine === null) {
    throw invalidFunction(
      errorMessage("host-functions-need-store", "Host functions need a SheetwriteStore"),
      "",
    );
  }

  return engine;
}

function registry_of(engine: StoreDataEngine): HostFunctionRegistry | undefined {
  const registry = registries.get(engine);
  registry?.assertIdle();

  return registry;
}

/**
 * One custom function: its description and the JavaScript that computes it. With
 * `cancelable: true` the function receives a {@link FormulaFunctionCall} first, whose
 * signal aborts when no formula waits for its result any more.
 */
export type FormulaFunctionDefinition =
  | {
      /** Name, arguments and help text of the function. */
      readonly metadata: FormulaFunctionMetadata;
      readonly cancelable?: false;
      /** The function itself, called with the argument values on each evaluation. */
      readonly implementation: FormulaFunction;
    }
  | {
      /** Name, arguments and help text of the function. */
      readonly metadata: FormulaFunctionMetadata;
      readonly cancelable: true;
      /** The function itself, called with the call, then the argument values. */
      readonly implementation: CancelableFormulaFunction;
    };

/**
 * Register `functions` on the store of a new grid. The engine recalculates as
 * each function registers; one change event then tells the grid to repaint.
 */
function register_functions(
  store: Store,
  functions: readonly FormulaFunctionDefinition[],
): HostFunctionRegistry | undefined {
  if (functions.length === 0) return undefined;

  const engine = engine_of(store);
  let registry = registry_of(engine);
  if (registry === undefined) {
    const calls_host = {
      recalculate: (names: readonly string[]) => recalculateHostCallers(store, names),
      formulaAt: (cell: CellAddress) =>
        engine.sheets.handles.has(cell.sheet) ? store.getFormula(cell) : null,
    };
    const created = new HostFunctionRegistry(
      calls_host,
      (handle) => engine.sheets.idsByHandle[handle],
    );
    engine.installHostFunctions(created);
    registries.set(engine, created);
    store.on("change", () => created.calls.afterChange());
    registry = created;
  }

  for (const definition of functions) {
    registry.register(
      definition.metadata,
      definition.cancelable === true
        ? { cancelable: true, run: definition.implementation }
        : { cancelable: false, run: definition.implementation },
    );
  }

  // The engine already recalculated every formula. This public call sends the
  // change event that a grid repaints on; it also refreshes volatile values.
  store.recalculateVolatile();

  return registry;
}

/**
 * Shows the calls still running as the grid's progress, with their count; its
 * Cancel aborts them. Returns the cleanup for when the grid is destroyed.
 */
function show_running_calls(grid: Grid, calls: AsyncCalls): () => void {
  let task: ProgressTask | null = null;
  const stop = calls.onPendingChange((pending) => {
    if (pending === 0) {
      task?.done();
      task = null;
      return;
    }
    const message = pending === 1 ? "Waiting on 1 result" : `Waiting on ${pending} results`;
    if (task === null) task = grid.progress({ message, cancel: () => calls.cancel() });
    else task.update({ message });
  });

  return () => {
    stop();
    task?.done();
  };
}

/**
 * Resolves once no async custom function of `store` is running and every
 * result that arrived is in the cells. Resolves at once for a store without
 * custom functions.
 *
 * @example
 * ```ts
 * import type { Grid } from "@sheetwrite/core";
 * import { whenFormulasCalculated } from "@sheetwrite/core/functions";
 *
 * async function settledValue(grid: Grid) {
 *   await whenFormulasCalculated(grid.store);
 *   return grid.store.getCell({ sheet: "sheet1", row: 0, col: 1 }).resolved; // not "#BUSY!"
 * }
 * ```
 * @param store - The store whose calls to wait for.
 * @returns A promise that resolves when the calls have settled.
 */
export function whenFormulasCalculated(store: Store): Promise<void> {
  const engine = storeEngine(store);
  const registry = engine === null ? undefined : registries.get(engine);

  return registry === undefined ? Promise.resolve() : registry.calls.whenIdle();
}

/**
 * The custom functions add-on. Each function is a JavaScript function that
 * formulas can call; an async function returns a promise, and its formulas
 * show `#BUSY!` until it settles. `functions` apply to every grid created
 * after `initSheetwrite`; grid-specific functions go in
 * `createGrid(host, { addons: { functions: [...] } })` and apply to that grid
 * only. A grid-specific function replaces an init function with the same name
 * in that grid. Functions register when the grid is created; there is no
 * later add or remove.
 *
 * A function receives each argument as a scalar, or as row arrays for a block
 * of more than one cell, and returns a number, text, boolean, `null` for an
 * empty result, or an error such as `{ kind: "error", error: "#N/A" }`, or a
 * promise of one. A thrown error, a rejected promise or any other result
 * shows `#VALUE!`. The function must not read calculated cells or change the
 * store: calls that need the engine throw a `blocked` error. Snapshots keep
 * only formula text.
 *
 * `createGrid` throws a `SheetwriteError` with code `invalid-function` when a
 * name is a built-in function, a cell reference or not a function name, or the
 * metadata is malformed. `initSheetwrite` loads the engine's `functions`
 * family for the add-on.
 *
 * @example
 * ```ts
 * import { initSheetwrite } from "@sheetwrite/core";
 * import { functionsAddon } from "@sheetwrite/core/functions";
 *
 * await initSheetwrite({
 *   addons: [
 *     functionsAddon([
 *       {
 *         metadata: {
 *           name: "TAXRATE",
 *           description: "Sales tax rate of a region.",
 *           arguments: [{ name: "region", types: ["text"] }],
 *           returnKind: "number",
 *         },
 *         implementation: (region) => (region === "EU" ? 0.2 : 0.07),
 *       },
 *     ]),
 *   ],
 * });
 * ```
 * @param functions - The functions to add to every grid created after `initSheetwrite`.
 * @returns The add-on to pass in `initSheetwrite({ addons })`.
 * @see /docs/features/formulas/custom-functions/
 */
export function functionsAddon(
  functions: readonly FormulaFunctionDefinition[] = [],
): SheetwriteAddon<readonly FormulaFunctionDefinition[]> {
  return {
    name: "functions",
    engineFamilies: ["functions"],
    grid({ grid, settings }) {
      const registry = register_functions(grid.store, [...functions, ...(settings ?? [])]);
      return registry === undefined ? undefined : show_running_calls(grid, registry.calls);
    },
  };
}

/**
 * Metadata of every function that formulas in `store` can call. The list has
 * the built-in functions of the active engine, then the host functions of
 * `store` in registration order. Formula help reads this one list. The
 * built-in table loads on the first call, so the result is a promise.
 *
 * @returns The metadata, built-in functions first.
 */
export async function listFunctions(store: Store): Promise<readonly FormulaFunctionMetadata[]> {
  // Only a SheetwriteStore has an engine; for any other store this throws.
  engine_of(store);

  return storeFunctions(store);
}
