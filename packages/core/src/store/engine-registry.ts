import type { CellAddress, SheetId } from "../types/coordinates.js";
import type { Store } from "../types/store.js";
import type { StoreDataEngine } from "./data-engine.js";

/**
 * Engines keyed by the store facade that owns them.
 *
 * Internal controllers need store capabilities that the published
 * `SheetwriteStore` surface does not carry (the API report pins that surface),
 * so the facade registers its engine here and internal callers look it up by
 * store. The map holds no strong references to its keys, so a store stays collectable.
 */
const ENGINES = new WeakMap<object, StoreDataEngine>();

/** Engine generation (see `engineGeneration`) of the instance each store was built on. */
const GENERATIONS = new WeakMap<object, number>();

/**
 * What recalculates the callers of host functions on each store and tells
 * its listeners, kept with the facade, which owns the change listeners.
 */
const HOST_CALLER_RECALCULATIONS = new WeakMap<object, (names: readonly string[]) => void>();

/**
 * Whether a cell of a dense datasource sheet waits for its page, by store:
 * the grid that loads the sheet knows it; paged sheets hold that state in
 * the engine. Keyed by the facade, so an imported document keeps it.
 */
const DENSE_LOAD_PROBES = new WeakMap<object, (address: CellAddress) => boolean>();

/** Set or, with `undefined`, remove what tells `store` that a dense cell waits for its page. */
export function setDenseLoadProbe(
  store: object,
  probe: ((address: CellAddress) => boolean) | undefined,
): void {
  if (probe) DENSE_LOAD_PROBES.set(store, probe);
  else DENSE_LOAD_PROBES.delete(store);
}

/** Whether a dense cell of `store` waits for its page, as its grid knows. */
export function isDenseCellUnloaded(store: object, address: CellAddress): boolean {
  return DENSE_LOAD_PROBES.get(store)?.(address) === true;
}

/** Record how `store` recalculates host function callers. Called once per constructed store. */
export function registerHostCallerRecalculation(
  store: object,
  recalculate: (names: readonly string[]) => void,
): void {
  HOST_CALLER_RECALCULATIONS.set(store, recalculate);
}

/**
 * Recalculates the formulas of `store` that call the host functions `names`,
 * then sends one change event. Async host functions settle through here.
 */
export function recalculateHostCallers(store: object, names: readonly string[]): void {
  HOST_CALLER_RECALCULATIONS.get(store)?.(names);
}

/** Live engines and the engine generation each was built on. */
const LIVE_ENGINES = new Map<WeakRef<StoreDataEngine>, number>();

const finalized = new FinalizationRegistry<WeakRef<StoreDataEngine>>((ref) => {
  LIVE_ENGINES.delete(ref);
});

/** Record the engine behind a store facade. Called once per constructed store. */
export function registerStoreEngine(
  store: object,
  engine: StoreDataEngine,
  generation: number,
): void {
  ENGINES.set(store, engine);
  GENERATIONS.set(store, generation);

  const ref = new WeakRef(engine);
  LIVE_ENGINES.set(ref, generation);
  finalized.register(engine, ref);
}

/** Transfer a hydrated engine without adding it twice to the live-engine set. */
export function replaceStoreEngine(store: object, replacement: object): void {
  const engine = ENGINES.get(replacement);
  const generation = GENERATIONS.get(replacement);
  if (!engine || generation === undefined) throw new Error("Unregistered replacement store");
  forgetLiveStoreEngine(store);
  ENGINES.set(store, engine);
  GENERATIONS.set(store, generation);
}

/** Engine generation of a registered store; `undefined` for any other object. */
export function storeGeneration(store: object): number | undefined {
  return GENERATIONS.get(store);
}

/**
 * Engine behind a store facade, or `null` for an object that only claims the
 * store type. Every `SheetwriteStore` registers on construction; a `null` result
 * tells a caller to fall back to the store's public surface. Grid code reaches
 * the engine here instead of through the store, so the host function check
 * runs here too.
 */
export function storeEngine(store: object): StoreDataEngine | null {
  const engine = ENGINES.get(store);
  engine?.hostFunctions?.assertIdle();

  return engine ?? null;
}

/**
 * The sheet IDs a new sheet may not take: those of the workbook's sheets, and
 * those of sheets removed since the store was created. A removed sheet's ID
 * stays its own: only bringing that sheet back (an undo, a redo, another
 * client's restore) uses it again, and with it the engine handle that an
 * undo step or a conditional format may still hold. A new sheet under that
 * ID would be read in the removed sheet's place.
 */
export function takenSheetIds(store: Store): Set<SheetId> {
  const taken = new Set(store.getWorkbook().sheets.map((sheet) => sheet.id));
  for (const id of ENGINES.get(store)?.sheets.retiredIds() ?? []) taken.add(id);
  return taken;
}

/**
 * The ID `Grid.addSheet` gives a sheet. The host's own ID (`given`) is used
 * whenever no sheet holds it, so it can bring a removed sheet back. Otherwise
 * the ID is made up, and one no sheet has had.
 */
export function addedSheetId(store: Store, given: SheetId | undefined): SheetId {
  const own = given?.trim();
  if (own && !store.getWorkbook().sheets.some((sheet) => sheet.id === own)) return own;

  const base = own || "sheet";
  const taken = takenSheetIds(store);
  let id = base;
  for (let suffix = 2; taken.has(id); suffix++) id = `${base}-${suffix}`;
  return id;
}

/**
 * Pin every currently live store of the running engine (`generation`) for the
 * duration of an atomic instance cutover. Stores of a stopped engine keep
 * their dead instance, so they leave the live set and are never migrated.
 */
export function liveStoreEngines(generation: number): StoreDataEngine[] {
  const engines: StoreDataEngine[] = [];

  for (const [ref, built] of LIVE_ENGINES) {
    const engine = ref.deref();
    if (engine && built === generation) engines.push(engine);
    else LIVE_ENGINES.delete(ref);
  }

  return engines;
}

/** Drop one store whose cell store can no longer answer, so memory release skips it. */
export function forgetLiveStoreEngine(store: object): void {
  const engine = ENGINES.get(store);

  for (const ref of LIVE_ENGINES.keys()) {
    if (ref.deref() === engine) LIVE_ENGINES.delete(ref);
  }
}
