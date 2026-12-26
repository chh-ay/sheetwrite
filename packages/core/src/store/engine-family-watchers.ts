/** Tells each store when an engine family arrives, so its waiting formulas recalculate. */
import { FAMILY_BITS } from "@sheetwrite/wasm";

import {
  onEngineFamilies,
  onEngineFamiliesAwaited,
  onEngineFamilyFailure,
  requestEngineFamilies,
} from "../engine.js";

/** Told the bits of the engine families that arrive. */
export type FamilyWatcher = (mask: number) => void;

/**
 * The family watcher of each store, held weakly so a store stays collectable;
 * a collected store's entry goes at the next arrival.
 */
const FAMILY_WATCHERS = new Set<WeakRef<FamilyWatcher>>();
/**
 * The watchers, held firmly while a family is on its way: code without a grid may wait for a
 * store's values through nothing but its events, and the store would be collected before them.
 */
const WAITING_WATCHERS = new Set<FamilyWatcher>();
let are_families_awaited = false;
let watching_families = false;

/** Calls `watcher` at each arrival for as long as its owner keeps it alive. */
export function watchEngineFamilies(watcher: FamilyWatcher): void {
  FAMILY_WATCHERS.add(new WeakRef(watcher));
  // A store with pivots asks for their family while it is built, before it watches.
  if (are_families_awaited) WAITING_WATCHERS.add(watcher);
  if (watching_families) return;

  watching_families = true;
  onEngineFamilyFailure((_names, error) => {
    console.error(error);
  });
  onEngineFamiliesAwaited((is_awaiting) => {
    are_families_awaited = is_awaiting;
    if (!is_awaiting) {
      WAITING_WATCHERS.clear();
      return;
    }

    for (const reference of FAMILY_WATCHERS) {
      const live = reference.deref();
      if (live !== undefined) WAITING_WATCHERS.add(live);
    }
  });
  onEngineFamilies((mask) => {
    // Every editable grid loads it, and no formula waits for it.
    if (mask === 1 << FAMILY_BITS.memory) return;
    for (const reference of FAMILY_WATCHERS) {
      const live = reference.deref();
      if (live === undefined) {
        FAMILY_WATCHERS.delete(reference);
        continue;
      }

      try {
        live(mask);
      } catch (error) {
        // One store's failure must not keep the others waiting; report it as
        // an uncaught error instead.
        queueMicrotask(() => {
          throw error;
        });
      }
    }

    // A recalculated formula may need another family: `IF` calls the function
    // of the branch it takes only once its condition has a value.
    requestEngineFamilies();
  });
}

export function forgetEngineFamilies(watcher: FamilyWatcher): void {
  WAITING_WATCHERS.delete(watcher);
  for (const reference of FAMILY_WATCHERS) {
    if (reference.deref() === watcher) FAMILY_WATCHERS.delete(reference);
  }
}
