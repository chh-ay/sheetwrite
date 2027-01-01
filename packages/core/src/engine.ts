import type * as defaultEngine from "@sheetwrite/wasm";
import { createEngine, createEngineFromModule, families, FAMILY_NAMES } from "@sheetwrite/wasm";

import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { assertSupportedRuntime } from "./runtime-support.js";

/**
 * A family of engine functions that loads when a formula first needs it:
 * statistics, finance, engineering, math, array, LAMBDA, text, dates,
 * database, pivot tables and the data model, XLSX formula conversion, memory
 * diagnostics and host functions.
 */
export type EngineFamily = defaultEngine.EngineFamily;

/**
 * The whole engine compiled: the primary module and every family. With it
 * the engine reads and fetches no `.wasm` file, so it runs where compiling
 * WASM from bytes is not allowed, such as Cloudflare Workers.
 * `@sheetwrite/wasm/modules` exports one, built with `import source`.
 */
export type EngineModules = defaultEngine.EngineModules;

/**
 * Where the engine's WASM comes from: the primary module's location or
 * bytes, from which the families load next to it, or {@link EngineModules}.
 */
export type EngineSource = defaultEngine.EngineSource;

type Preload = "all" | readonly EngineFamily[] | undefined;

let engine_instance: defaultEngine.EngineInstance | undefined;
let initialization: Promise<void> | undefined;
let selected_source: EngineSource | undefined;

/**
 * Counts engine stops. A store or grid keeps the value from its construction;
 * a different current value means its instance is dead. Memory release moves
 * every live store to the new instance, so it does not change the value.
 */
let generation = 0;

/** Compiled module of a stopped instance; whoever asks for an engine next gets a new one from it. */
let stopped_module: WebAssembly.Module | undefined;

/** `store` is the one that stopped; `null` when the engine did, with all its stores. */
type FailureListener = (failure: SheetwriteError, store: object | null) => void;

const failure_listeners = new Set<FailureListener>();

/** The one `engine-failed` shape: the first trap is its `cause`; later refusals have none. */
export function engineFailedError(cause?: unknown): SheetwriteError {
  return new SheetwriteError(
    "engine-failed",
    "engine",
    errorMessage(
      "engine-stopped",
      "Sheetwrite: the engine stopped after an internal failure. An editable grid restarts by itself; without one, call initSheetwrite() again and load a saved document.",
    ),
    cause === undefined ? undefined : { cause },
  );
}

/** How deep `hasCause` follows `cause`: engine layers wrap a failure at most twice. */
const CAUSE_DEPTH = 3;

function use_engine(instance: defaultEngine.EngineInstance): void {
  watch_for_traps(instance);
  engine_instance = instance;
  stopped_module = undefined;
}

/**
 * After a stop it makes the new engine at once. So nobody who reads a formula or a number from a
 * timer, a key or an `await` has to know of the stop.
 */
export function getEngine(): defaultEngine.EngineInstance {
  if (stopped_module) use_engine(createEngineFromModule(stopped_module));
  if (!engine_instance) {
    throw new SheetwriteError(
      "initialization-required",
      "engine",
      errorMessage(
        "engine-initialization-required",
        "Sheetwrite: the engine is not loaded. Call `await initSheetwrite()` from @sheetwrite/core once before this; load() from @sheetwrite/wasm does not load it for core.",
      ),
    );
  }

  return engine_instance;
}

/**
 * Run `use` with an engine instance for formula text work that needs no
 * store. Codecs can run before grid initialization without selecting its
 * engine: an initialized document lends its engine; otherwise a temporary
 * instance releases its memory when `use` returns.
 */
export async function lendEngine<T>(use: (engine: defaultEngine.EngineInstance) => T): Promise<T> {
  const engine = engine_instance ?? (await createEngine());
  const temporary = engine !== engine_instance;
  try {
    return use(engine);
  } finally {
    if (temporary) engine.retire();
  }
}

/** One engine for everything that runs before core has loaded its own. */
interface SharedEngine {
  readonly loading: Promise<defaultEngine.EngineInstance>;
  instance?: defaultEngine.EngineInstance;
  users: number;
}

let shared_engine: SharedEngine | undefined;

/**
 * Lends an engine before core has loaded one, as XLSX files without a grid
 * need, until the returned function runs. Work at the same time shares it, and
 * the last to return it ends it.
 */
export async function borrowEngine(): Promise<() => void> {
  if (engine_instance) return () => undefined;

  const shared = (shared_engine ??= { loading: createEngine(), users: 0 });
  shared.users += 1;
  let is_returned = false;
  const release = (): void => {
    if (is_returned) return;
    is_returned = true;
    shared.users -= 1;
    if (shared.users > 0) return;
    if (shared_engine === shared) shared_engine = undefined;
    shared.instance?.retire();
  };
  try {
    shared.instance = await shared.loading;
  } catch (error) {
    release();
    throw error;
  }
  return release;
}

/** Core's engine, else the borrowed one. Throws when neither is there. */
export function availableEngine(): defaultEngine.EngineInstance {
  return engine_instance ?? shared_engine?.instance ?? getEngine();
}

let holders = 0;
let free_waiters: (() => void)[] = [];

/** Keeps a memory release from replacing the instance until the returned function runs once. */
export function holdEngine(): () => void {
  holders += 1;
  return () => {
    holders -= 1;
    if (holders > 0) return;
    const waiters = free_waiters;
    free_waiters = [];
    for (const resolve of waiters) resolve();
  };
}

/** Resolves when nothing holds the instance; `undefined` when nothing does now. */
export function waitForEngineHolders(): Promise<void> | undefined {
  if (holders === 0) return undefined;
  const { promise, resolve } = Promise.withResolvers<void>();
  free_waiters.push(resolve);
  return promise;
}

export function isEngineLoaded(): boolean {
  return engine_instance !== undefined || stopped_module !== undefined;
}

/** The size of an engine's WebAssembly memory. */
export function memoryBytes(engine: defaultEngine.EngineInstance): number {
  return engine.getMemory().buffer.byteLength;
}

export function engineGeneration(): number {
  return generation;
}

/** Whether `error` or one of the causes it wraps (engine layers wrap with `cause`) passes `test`. */
export function hasCause(error: unknown, test: (cause: Error) => boolean): boolean {
  let current = error;

  for (let depth = 0; depth < CAUSE_DEPTH && current instanceof Error; depth++) {
    if (test(current)) return true;
    current = current.cause;
  }

  return false;
}

let running_host_functions = 0;

/** Called when a host function begins and ends; it runs inside a call of the engine. */
export function noteHostFunction(running: boolean): void {
  running_host_functions += running ? 1 : -1;
}

/** How wasm-bindgen refuses an object that an unfinished call still uses. */
const OBJECT_IN_USE = /^(?:recursive use of an object|attempted to take ownership of Rust value)/;

/**
 * A WASM trap (`unreachable` after a Rust panic, out-of-bounds access) stops
 * the call with its Rust state half-written: borrow flags stay set and
 * partial writes stay in linear memory. No later call into that instance can
 * be trusted, so a trap is never retried.
 *
 * Code that cleans up after the trap calls the engine again, and that error can
 * replace the first one. So the engine is asked too, and an object that is still
 * in use counts, unless a host function is what uses it.
 */
export function isEngineTrap(error: unknown): boolean {
  if (isEngineFault(error)) return true;

  return hasCause(
    error,
    (cause) =>
      cause instanceof WebAssembly.RuntimeError ||
      (running_host_functions === 0 && OBJECT_IN_USE.test(cause.message)),
  );
}

/** The browser's stack ran out inside the engine. Firefox has an error type of its own for it. */
function ran_out_of_stack({ message, stack }: Error): boolean {
  return /call stack|too much recursion/i.test(message) && stack?.includes("wasm") === true;
}

/** Whether a trap has another reason than a lack of memory: a mistake of ours, or too deep a formula. */
export function isEngineFault(error: unknown): boolean {
  return engine_instance?.firstPanic() !== undefined || hasCause(error, ran_out_of_stack);
}

/**
 * Stop the instance of `owner` (a value from `engineGeneration()`) after a
 * trap and return the `engine-failed` error to throw. Stores and grids of that
 * instance refuse work from now on; `getEngine()` starts a fresh instance.
 * A trap from an instance that already stopped changes nothing.
 */
export function stopEngine(cause: unknown, owner: number): SheetwriteError {
  if (owner !== generation || !engine_instance) return engineFailedError(cause);

  const panic = engine_instance.firstPanic();
  const failure = engineFailedError(panic === undefined ? cause : new Error(panic, { cause }));
  stopped_module = engine_instance.getModule();
  engine_instance = undefined;
  generation += 1;

  tell_failure(failure, null);
  return failure;
}

/** The first trap that no caller has handled yet. */
let noted_trap: unknown;

/** For a caller that handles a trap without stopping the engine. */
export function forgetTrap(): void {
  noted_trap = undefined;
}

/**
 * Most callers stop the engine themselves, with a better error to throw. This finds the traps of
 * all others, such as a read before an edit: it stops the engine once the running code has returned.
 */
function watch_for_traps(instance: defaultEngine.EngineInstance): void {
  instance.onFailedCall((error) => {
    if (instance !== engine_instance || noted_trap !== undefined || !isEngineTrap(error)) return;

    noted_trap = error;
    queueMicrotask(() => {
      if (noted_trap !== undefined && instance === engine_instance) {
        stopEngine(noted_trap, generation);
      }
      noted_trap = undefined;
    });
  });
}

/** What to throw for a failed engine call: a trap stops the engine, every other error stays as it is. */
export function engineFailure(error: unknown, owner: number = generation): unknown {
  return isEngineTrap(error) ? stopEngine(error, owner) : error;
}

/**
 * Stops one store and its grids: its workbook holds half an edit, while the
 * engine and the other stores are sound.
 */
export function stopStore(store: object, cause: unknown): SheetwriteError {
  const failure = new SheetwriteError(
    "engine-failed",
    "engine",
    errorMessage(
      "store-rollback-failed",
      "Sheetwrite: this workbook stopped, because an edit was refused and could not be taken back. Other workbooks go on. Create its grid again from a saved document.",
    ),
    { cause },
  );
  tell_failure(failure, store);
  return failure;
}

function tell_failure(failure: SheetwriteError, store: object | null): void {
  for (const listener of [...failure_listeners]) {
    try {
      listener(failure, store);
    } catch (error) {
      // One broken listener must not skip the others or replace `failure`
      // for the caller; report it as an uncaught error instead.
      queueMicrotask(() => {
        throw error;
      });
    }
  }
}

/** Called synchronously inside `stopEngine` and `stopStore`; a listener must not call the engine. */
export function onEngineFailure(listener: FailureListener): () => void {
  failure_listeners.add(listener);
  return () => failure_listeners.delete(listener);
}

export async function loadEngine(source?: EngineSource, preload?: Preload): Promise<void> {
  assertSupportedRuntime();

  if (initialization) {
    if (source !== undefined && source !== selected_source) {
      throw new SheetwriteError(
        "initialization-failed",
        "initialize",
        errorMessage(
          "engine-concurrent-source",
          "Sheetwrite: concurrent load() with a different source while initialization is in flight",
        ),
      );
    }

    return initialization.then(() => preload_families(preload));
  }

  if (engine_instance || stopped_module) {
    if (source !== undefined && source !== selected_source) {
      console.warn(
        "Sheetwrite: load() called with a different source after initialization; keeping the first module.",
      );
    }
    getEngine();
    return preload_families(preload);
  }

  selected_source = source;
  initialization = (async () => {
    try {
      use_engine(await createEngine(source));
      families.onAsked(requestEngineFamilies);
    } finally {
      initialization = undefined;
    }
  })();

  await initialization;
  return preload_families(preload);
}

function preload_families(preload: Preload): Promise<void> {
  if (preload === undefined) return Promise.resolve();
  return loadEngineFamilies(preload === "all" ? FAMILY_NAMES : preload);
}

/**
 * Loads engine families now, for example before an export that runs every
 * formula. Each family loads once; the formulas that wait on it recalculate.
 *
 * @example
 * ```ts
 * import { initSheetwrite, loadEngineFamilies } from "@sheetwrite/core";
 *
 * await initSheetwrite();
 * await loadEngineFamilies(["finance", "dates"]);
 * ```
 * @param names - The families to load; those already loaded are skipped.
 * @see /docs/start/engine-families/
 */
export async function loadEngineFamilies(names: readonly EngineFamily[]): Promise<void> {
  await families.load(names);
}

/** Whether `name` is loaded, so its functions run without waiting. */
export function isEngineFamilyLoaded(name: EngineFamily): boolean {
  return families.isResident(name);
}

/**
 * Starts loading the families that engine calls asked for; the engine has this called whatever made
 * it calculate. The formulas that need them show `#GETTING_DATA` until they arrive and recalculate.
 * The loader tries a failed one again by itself a few times; after that only a request with `retry`
 * does, for a change by the user.
 */
export function requestEngineFamilies(options?: { retry: boolean }): void {
  if (!engine_instance) return;
  watch_family_load(families.loadPending(options));
}

/** Starts loading `name` without waiting, for something the user does now. */
export function requestEngineFamily(name: EngineFamily): void {
  watch_family_load(families.loadPending({ names: [name], retry: true }));
}

const family_loads = new Set<Promise<unknown>>();

function watch_family_load(load: Promise<unknown>): void {
  family_loads.add(load);
  // `onEngineFamilyFailure` reports what fails.
  load.catch(() => {}).finally(() => family_loads.delete(load));
}

/**
 * Resolves when no formula waits for a family any more, or when a family failed to load. A formula
 * that recalculates with a new family can ask for the next one.
 */
export async function requestedFamiliesLoaded(): Promise<void> {
  try {
    let arrived: number;
    do {
      const under_way = [...family_loads];
      await Promise.all(under_way);
      for (const load of under_way) family_loads.delete(load);
      arrived = await families.loadPending();
    } while (arrived !== 0 || family_loads.size > 0);
  } catch {
    // `onEngineFamilyFailure` reports it.
  }
}

/** Calls `listener` once per outage, when families that cells wait for can't be loaded. */
export function onEngineFamilyFailure(
  listener: (names: readonly EngineFamily[], error: SheetwriteError) => void,
): () => void {
  return families.onFailure((names, cause) =>
    listener(
      names,
      new SheetwriteError(
        "unavailable",
        "engine",
        errorMessage(
          "engine-family-failed",
          `Sheetwrite: engine families failed to load: ${names.join(", ")}. Formulas that need them show #GETTING_DATA. Check that the page can reach the files in "families/" next to the engine's .wasm file, and that all are from one version of Sheetwrite. Sheetwrite tries again when the browser is back online and at the next edit.`,
        ),
        { cause, retryable: true },
      ),
    ),
  );
}

/** Whether families that cells wait for can't be loaded for now. */
export function haveEngineFamiliesFailed(): boolean {
  return families.hasFailed();
}

/** Calls `listener` with the bits of the families that arrive, after every engine has them. */
export function onEngineFamilies(listener: (mask: number) => void): () => void {
  return families.onResident(listener);
}

/** Calls `listener` with whether cells wait for engine families that are still to arrive. */
export function onEngineFamiliesAwaited(listener: (is_awaiting: boolean) => void): () => void {
  return families.onAwaiting(listener);
}

/** Prepare without changing the live engine or retaining the old linear memory. */
export function prepareEngineInstance(): Promise<defaultEngine.EngineInstance> {
  return createEngine(getEngine().getModule());
}

/** Called only after every live store has successfully prepared its replacement. */
export function replaceEngineInstance(instance: defaultEngine.EngineInstance): void {
  watch_for_traps(instance);
  engine_instance = instance;
}

/**
 * Construct engine objects on a private `instance`, for example a disposable
 * replay store. Its cell store then lives in that instance's linear memory, so
 * retiring the instance returns the memory; the document engine does not grow.
 * `build` must be synchronous: the document engine is selected again on return.
 */
export function buildOnEngineInstance<T>(
  instance: defaultEngine.EngineInstance,
  build: () => T,
): T {
  const document_instance = getEngine();
  return build_on(instance, document_instance, build);
}

/**
 * `buildOnEngineInstance` on `instance`, the document's engine or a borrowed one, so it also works
 * before core has loaded an engine.
 */
export function buildOnLentEngine<T>(instance: defaultEngine.EngineInstance, build: () => T): T {
  return build_on(instance, engine_instance, build);
}

function build_on<T>(
  instance: defaultEngine.EngineInstance,
  document_instance: defaultEngine.EngineInstance | undefined,
  build: () => T,
): T {
  engine_instance = instance;
  try {
    return build();
  } finally {
    // A trap inside `build` stops the engine; do not revive a stopped generation.
    if (engine_instance === instance) engine_instance = document_instance;
  }
}
