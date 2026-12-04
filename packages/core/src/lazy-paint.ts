// Paint code that loads on demand, and the one hook that repaints once it
// arrives.
//
// A feature whose drawing code is not needed by most sheets keeps it out of
// the first load: it wraps the module in `lazyPaintModule`, starts `load()`
// as soon as a document holds something that needs it, and has its painters
// read `current`, drawing without it while it is undefined. When any lazy
// paint module arrives, every `onPaintModuleLoaded` listener runs: a grid
// reads its windows again and repaints, so the cells it painted without the
// module get it. Windows feed both renderers, so the render worker repaints
// through the same hook; a worker is built as one file and cannot load a
// chunk, so drawing code it needs is bundled into it and handed to the
// shared painter through a slot (conditional-draw-slot.ts). Conditional
// formats' colour scales, data bars, icon sets and rule formulas use it
// (conditional-paint-loader.ts). Validation never goes lazy: a document
// that validates is valid without these modules.

type PaintModuleListener = () => void;

const listeners = new Set<PaintModuleListener>();

/** A module of paint code that loads on demand. */
export interface LazyPaintModule<T> {
  /** The module once it has loaded; undefined until then. */
  readonly current: T | undefined;
  /**
   * Starts loading the module, once, and resolves with it. Every
   * `onPaintModuleLoaded` listener runs when it arrives. A failed load
   * rejects and can be retried.
   */
  load(): Promise<T>;
}

/** Wraps `importer`, a dynamic `import()` of paint code, as a module that loads on demand. */
export function lazyPaintModule<T>(importer: () => Promise<T>): LazyPaintModule<T> {
  let current: T | undefined;
  let pending: Promise<T> | undefined;
  return {
    get current() {
      return current;
    },
    load() {
      pending ??= importer().then(
        (module) => {
          current = module;
          announce_paint_module_loaded();
          return module;
        },
        (error: unknown) => {
          pending = undefined;
          throw error;
        },
      );
      return pending;
    },
  };
}

/**
 * Starts loading `module` without waiting for it. A painter calls it when it
 * meets something it cannot draw yet; a failed load surfaces as an unhandled
 * rejection, as other lazily loaded parts do.
 */
export function requestPaintModule(module: LazyPaintModule<unknown>): void {
  if (module.current === undefined) void module.load();
}

/**
 * Calls `listener` each time a lazily loaded paint module arrives. Returns
 * the function that removes it.
 */
export function onPaintModuleLoaded(listener: PaintModuleListener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Runs the `onPaintModuleLoaded` listeners. */
function announce_paint_module_loaded(): void {
  for (const listener of listeners) listener();
}
