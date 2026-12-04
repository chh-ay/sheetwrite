/** A module that loads on first use. */
export interface LazyModule<T> {
  /** The module once it has arrived; null before. */
  readonly loaded: T | null;
  /** Start the load, or join the one under way. A failed load can be retried. */
  load(): Promise<T>;
  /** The module, for code that runs only once it has loaded; throws before. */
  loadedOrThrow(): T;
}

/**
 * Wraps `import_module`, a dynamic `import()`, as a module that loads on
 * first use; `on_load` runs each time a load arrives. Grid UI (lazy-ui.ts)
 * and paint code (lazy-paint.ts) load this way.
 */
export function lazyModule<T>(
  import_module: () => Promise<T>,
  on_load?: () => void,
): LazyModule<T> {
  let loaded: T | null = null;
  let pending: Promise<T> | null = null;
  return {
    get loaded() {
      return loaded;
    },
    load: () =>
      (pending ??= import_module().then(
        (module) => {
          loaded = module;
          on_load?.();
          return module;
        },
        (error: unknown) => {
          // Forget the failed load, so the next use fetches again.
          pending = null;
          throw error;
        },
      )),
    loadedOrThrow: () => {
      if (loaded === null) throw new Error("Sheetwrite: a module was used before it loaded");
      return loaded;
    },
  };
}
