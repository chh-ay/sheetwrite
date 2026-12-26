import {
  engineGeneration,
  getEngine,
  hasCause,
  isEngineLoaded,
  waitForEngineHolders,
  isEngineTrap,
  loadEngineFamilies,
  memoryBytes,
  prepareEngineInstance,
  replaceEngineInstance,
  stopEngine,
} from "./engine.js";
import { errorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { movedWithEngine, type PreparedMove } from "./moved-with-engine.js";
import type { PreparedEngineMemoryRelease } from "./store/data-engine.js";
import { liveStoreEngines } from "./store/engine-registry.js";

/** Result of an explicit, all-store engine memory release. */
export interface EngineMemoryReleaseReport {
  /** Stores migrated together; disposed stores are excluded. */
  readonly stores: number;

  /** Committed linear memory of the retired engine. */
  readonly wasmBytesBefore: number;

  /** Committed linear memory of its replacement, including migration scratch. */
  readonly wasmBytesAfter: number;

  /** Main-thread migration pause, excluding the wait for active work. */
  readonly pauseMs: number;
}

let pending_release: Promise<EngineMemoryReleaseReport> | undefined;

/**
 * The memory that the engine has reserved, in bytes; 0 while no engine is loaded.
 * All grids of a page share it.
 *
 * It isn't the size of a workbook: the engine keeps what it has once needed, so the
 * number never falls by itself, only after {@link releaseEngineMemory}. The engine of
 * saved queries has a memory of its own, which isn't counted.
 *
 * @example
 * ```ts
 * import { engineMemoryBytes } from "@sheetwrite/core";
 *
 * console.info(`${Math.round(engineMemoryBytes() / 1024 / 1024)} MB`);
 * ```
 */
export function engineMemoryBytes(): number {
  return isEngineLoaded() ? memoryBytes(getEngine()) : 0;
}

/**
 * Move all live stores into a fresh WASM instance. Call explicitly while idle;
 * the main-thread pause scales with resident data and compact undo history.
 * Preparation failures leave every live store and the selected instance unchanged;
 * running out of memory for the copy rejects with `resource-limit`. A WASM trap
 * during preparation rejects with `engine-failed`: the live instance can be
 * half-written, so it stops.
 * A larger replacement is discarded; the report then has zero migrated stores.
 *
 * @example
 * ```ts
 * import { initSheetwrite, releaseEngineMemory } from "@sheetwrite/core";
 *
 * await initSheetwrite();
 * // Run between user actions, not in an input or render callback.
 * const report = await releaseEngineMemory();
 * document.body.dataset.engineBytes = String(report.wasmBytesAfter);
 * ```
 * @returns How many stores moved, the memory before and after, and the pause.
 * @see EngineMemoryReleaseReport
 */
export function releaseEngineMemory(): Promise<EngineMemoryReleaseReport> {
  if (pending_release) return pending_release;

  pending_release = release().finally(() => {
    pending_release = undefined;
  });

  return pending_release;
}

async function release(): Promise<EngineMemoryReleaseReport> {
  // The memory family moves each store's state to the replacement.
  await loadEngineFamilies(["memory"]);
  // Instantiation yields: a caller inside a synchronous transaction cannot cut
  // the engine over before that transaction and its listeners have returned.
  const replacement = await prepareEngineInstance();

  for (;;) {
    const waits: Promise<void>[] = [];
    const holders = waitForEngineHolders();
    if (holders) waits.push(holders);

    for (const engine of liveStoreEngines(engineGeneration())) {
      const wait = engine.waitForPageLoads();
      if (wait) waits.push(wait);
    }

    if (waits.length === 0) break;

    await Promise.all(waits);
  }

  const started = performance.now();
  const owner = engineGeneration();
  if (!isEngineLoaded()) {
    // The engine stopped during the wait for page loads. Free the replacement;
    // `getEngine` below then throws `engine-failed`.
    replacement.retire();
  }

  const previous = getEngine();
  const before = memoryBytes(previous);
  const prepared: PreparedEngineMemoryRelease[] = [];
  const prepared_others: PreparedMove[] = [];
  const engines = liveStoreEngines(owner);
  const abort = (): void => {
    for (const migration of [...prepared, ...prepared_others]) migration.abort();
  };

  try {
    for (const engine of engines) {
      const migration = engine.prepareMemoryRelease(replacement);
      if (migration) prepared.push(migration);
    }
    for (const holder of movedWithEngine()) {
      const move = holder.prepareMove(replacement);
      if (move) prepared_others.push(move);
    }
  } catch (cause) {
    abort();

    replacement.retire();

    // Preparation reads every live store, so a trap can come from the live
    // instance as well as from the replacement; only a stop is safe.
    if (isEngineTrap(cause)) throw stopEngine(cause, owner);

    const message = errorMessage(
      "engine-memory-release-failed",
      "Sheetwrite: engine memory release preparation failed; live stores are unchanged",
    );

    // The copy allocates as much as every live store holds; that is the expected
    // failure. History migration wraps it, so look through the causes.
    if (hasCause(cause, (wrapped) => wrapped instanceof RangeError)) {
      throw new SheetwriteError("resource-limit", "engine", message, { cause });
    }

    // Anything else is a broken engine export or import, a programmer bug.
    throw new Error(message.text, { cause });
  }

  const after = memoryBytes(replacement);

  if (after > before) {
    abort();
    replacement.retire();

    return {
      stores: 0,
      wasmBytesBefore: before,
      wasmBytesAfter: before,
      pauseMs: performance.now() - started,
    };
  }

  // No await, callbacks, or fallible reconstruction inside the cutover.
  for (const migration of [...prepared, ...prepared_others]) migration.commit();
  replaceEngineInstance(replacement);
  previous.retire();

  // Renderers rebuild frames after the whole cutover, without document events.
  queueMicrotask(() => {
    for (const engine of engines) engine.notifyMemoryRelease();
  });

  return {
    stores: prepared.length,
    wasmBytesBefore: before,
    wasmBytesAfter: after,
    pauseMs: performance.now() - started,
  };
}
