/** Tells each store when an engine family arrives, so its waiting formulas recalculate. */
import { onEngineFamilies, onEngineFamilyFailure, requestEngineFamilies } from "../engine.js";

/** Told the bits of the engine families that arrive. */
export type FamilyWatcher = (mask: number) => void;

/**
 * The family watcher of each store, held weakly so a store stays collectable;
 * a collected store's entry goes at the next arrival.
 */
const FAMILY_WATCHERS = new Set<WeakRef<FamilyWatcher>>();
let watching_families = false;

/** Calls `watcher` at each arrival for as long as its owner keeps it alive. */
export function watchEngineFamilies(watcher: FamilyWatcher): void {
  FAMILY_WATCHERS.add(new WeakRef(watcher));
  if (watching_families) return;

  watching_families = true;
  onEngineFamilyFailure((_names, error) => {
    console.error(error);
  });
  onEngineFamilies((mask) => {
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
  for (const reference of FAMILY_WATCHERS) {
    if (reference.deref() === watcher) FAMILY_WATCHERS.delete(reference);
  }
}
