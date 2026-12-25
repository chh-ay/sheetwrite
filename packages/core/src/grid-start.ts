import { EarlyInput } from "./early-input.js";
import {
  completeEngine,
  endIncompleteEngine,
  engineFailedError,
  engineGeneration,
  isEngineComplete,
  isEngineLoaded,
  onEngineFailure,
  onIncompleteEngine,
} from "./engine.js";
import { normalizeSheetwriteError } from "./errors.js";
import { withoutFormulas } from "./first-picture.js";
import {
  areAddonsInstalled,
  GridImpl,
  initSheetwrite,
  startPage,
  whenFirstFramePainted,
} from "./grid.js";
import { gridFromSnapshot } from "./persistence.js";
import { isStore } from "./store/engine-registry.js";
import type { CreateGridOptions } from "./types/grid-start.js";
import type { Grid } from "./types/grid.js";

/** The first picture normally takes a few milliseconds; a worker that is slow to start holds up nothing. */
const FIRST_PICTURE_LIMIT_MS = 1_000;

/** What a caller does with a grid before the app has it. */
export interface GridStartHooks {
  /** Runs right after the grid is made, and again for the new one if it has to be made again. */
  made?(grid: Grid): void;
  /** The grid's first picture is drawn, but the app can't have the grid yet. */
  paintedEarly?(): void;
}

interface ScrollPlace {
  readonly scrollLeft: number;
  readonly scrollTop: number;
}

/** A grid that is ready for the app. */
export interface StartedGrid {
  readonly grid: GridImpl;
  /** Sends what happened during the start to the listeners the grid has now. */
  sendEvents(): void;
}

/**
 * Takes back what making a grid does to its element. A framework may change
 * the same element meanwhile, so only the grid's own changes go.
 */
class HostChanges {
  private readonly children: ReadonlySet<ChildNode>;
  private readonly before: ReadonlyMap<string, string>;
  /** The attributes the grid set; undefined while the grid is being made. */
  private changed: readonly string[] | undefined;
  /** What the grid took out of the element, such as the loading skeleton. */
  private removed: readonly ChildNode[] | undefined;

  constructor(private readonly host: HTMLElement) {
    this.children = new Set(host.childNodes);
    this.before = this.attributes();
  }

  private attributes(): Map<string, string> {
    return new Map([...this.host.attributes].map(({ name, value }) => [name, value]));
  }

  private differing(): readonly string[] {
    const now = this.attributes();
    const names = new Set([...this.before.keys(), ...now.keys()]);
    return [...names].filter((name) => this.before.get(name) !== now.get(name));
  }

  /** The grid is made: later changes are someone else's. */
  settle(): void {
    this.changed = this.differing();
    this.removed = this.missing();
  }

  private missing(): readonly ChildNode[] {
    return [...this.children].filter((child) => child.parentNode !== this.host);
  }

  undo(): void {
    for (const name of this.changed ?? this.differing()) {
      const value = this.before.get(name);
      if (value === undefined) this.host.removeAttribute(name);
      else this.host.setAttribute(name, value);
    }
    const removed = this.removed ?? this.missing();
    for (const child of [...this.host.childNodes]) if (!this.children.has(child)) child.remove();
    this.host.prepend(...removed);
  }
}

function discard(grid: Grid | undefined): void {
  try {
    grid?.destroy();
  } catch {
    // The stopped engine can't free the grid's store; its memory goes with the engine.
  }
}

/** Makes a grid at once; the engine must be complete, or {@link startGrid} must watch over it. */
export function buildGrid(host: HTMLElement, options: CreateGridOptions): GridImpl {
  const { engine: _engine, signal: _signal, ...rest } = options;
  if (rest.snapshot !== undefined) return gridFromSnapshot(host, rest.snapshot, rest);

  const { workbook } = rest;
  return isStore(workbook)
    ? new GridImpl(host, { ...rest, workbook: workbook.getWorkbook() }, workbook)
    : new GridImpl(host, { ...rest, workbook });
}

/**
 * Whether the grid may be made twice. The app's own code must not run twice:
 * its data source, cell renderers, protection rules and add-ons. A host's
 * store lives in the engine that a second start replaces.
 */
function can_start_early(options: CreateGridOptions): boolean {
  if (
    options.datasource !== undefined ||
    options.renderers !== undefined ||
    options.protectionResolver !== undefined ||
    areAddonsInstalled()
  ) {
    return false;
  }
  return options.snapshot !== undefined || !isStore(options.workbook);
}

/** Resolves when the browser has shown `grid`, so that nothing after it delays the picture. */
async function shown(grid: Grid, painted: (() => void) | undefined): Promise<void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  whenFirstFramePainted(grid, () => {
    painted?.();
    // The frame is drawn now; the browser shows it before the frame after the next one.
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  });
  // A page in the background gets no frames.
  setTimeout(resolve, document.visibilityState === "hidden" ? 0 : FIRST_PICTURE_LIMIT_MS);
  await promise;
}

/**
 * Starts Sheetwrite and shows a grid in the element you pass.
 *
 * On a page's first start, the values show before the promise resolves. What
 * a person types or clicks meanwhile waits and is then done in order.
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
 * @returns The grid. If the engine or the document can't be loaded, the
 *   promise rejects with a `SheetwriteError`, the element is as it was, and
 *   what was typed until then is lost.
 * @see Grid
 * @see GridOptions
 */
export async function createGrid(host: HTMLElement, options: CreateGridOptions): Promise<Grid> {
  const { grid, sendEvents: send_events } = await startGrid(host, options);
  // The code after the app's `await` runs first, so its listeners hear these events too.
  setTimeout(send_events);
  return grid;
}

export async function startGrid(
  host: HTMLElement,
  options: CreateGridOptions,
  hooks: GridStartHooks = {},
): Promise<StartedGrid> {
  const { signal, engine: { source, preload, addons } = {} } = options;
  signal?.throwIfAborted();
  const start = (): Promise<void> =>
    preload === undefined
      ? startPage({ source, addons })
      : initSheetwrite({ source, addons, engine: { preload } });

  let grid: GridImpl | undefined;
  let input: EarlyInput | undefined;
  let changes: HostChanges | undefined;
  let stop_recording: (() => () => void) | undefined;
  /** Whether a grid that went away had the focus, which the next one takes over. */
  let had_focus = false;
  const make = (shown_options: CreateGridOptions): GridImpl => {
    changes = new HostChanges(host);
    grid = onIncompleteEngine(() => buildGrid(host, shown_options));
    changes.settle();
    stop_recording = grid.recordEvents();
    if (had_focus) host.focus({ preventScroll: true });
    hooks.made?.(grid);
    return grid;
  };
  const unmake = (): void => {
    if (grid === undefined) return;
    had_focus = host.matches(":focus-within");
    discard(grid);
    changes?.undo();
    grid = changes = undefined;
  };

  const scroller = (): Element | null => host.querySelector(".sheetwrite-scroller");

  const given_up = Promise.withResolvers<never>();
  given_up.promise.catch(() => {});
  // The element is free at once: the caller may start another grid in it in the same task.
  const give_up = (): void => {
    input?.drop();
    unmake();
    given_up.reject(signal?.reason);
  };
  signal?.addEventListener("abort", give_up, { once: true });

  const unless_given_up = <Result>(work: Promise<Result>): Promise<Result> =>
    Promise.race([work, given_up.promise]);

  /**
   * Shows a grid on the engine's first file until all of it is there.
   * `missing`: it met code that isn't there. `stopped`: another grid did. In
   * both cases it's gone.
   */
  const show_early = async (
    shown_options: CreateGridOptions,
  ): Promise<"shown" | "missing" | "stopped"> => {
    // Asked right before the grid is made: another one may have stopped the engine since it started.
    while (!isEngineLoaded()) await unless_given_up(start());
    const generation = engineGeneration();
    let is_made = false;
    const stopped = Promise.withResolvers<void>();
    // Registered before the grid's own listener, so a grid that goes away shows no notice.
    const forget_failure = onEngineFailure((_failure, store) => {
      if (store !== null) return;
      if (endIncompleteEngine(generation)) queueMicrotask(unmake);
      stopped.resolve();
    });
    try {
      // Asked for now, because the page's own files are there; it is compiled beside the picture.
      const rest = complete_engine();
      rest.catch(() => {});
      const made = make(shown_options);
      input?.attach(made);
      is_made = true;
      const picture = shown(made, hooks.paintedEarly);
      await unless_given_up(Promise.race([picture.then(() => rest), stopped.promise]));
    } catch (error) {
      if (signal?.aborted || !endIncompleteEngine(generation)) throw error;
    } finally {
      forget_failure();
    }

    if (endIncompleteEngine(generation)) {
      unmake();
      return is_made ? "stopped" : "missing";
    }
    // The engine failed for a reason of its own, which another start wouldn't change.
    if (generation !== engineGeneration()) throw engineFailedError();
    return "shown";
  };

  /**
   * Shows the sheet without its formulas, because one of them needs the
   * second file and must not hold back the other cells. Then the grid goes,
   * and this gives where it was scrolled to.
   */
  const show_without_formulas = async (): Promise<ScrollPlace | undefined> => {
    const picture = withoutFormulas(options);
    if (picture === undefined || isEngineComplete()) return undefined;
    try {
      let result = await show_early(picture);
      if (result === "stopped") result = await show_early(picture);
      const { scrollLeft = 0, scrollTop = 0 } = scroller() ?? {};
      return { scrollLeft, scrollTop };
    } catch (error) {
      if (signal?.aborted) throw error;
      // Only the picture failed. The real grid follows and tells its own errors.
      return undefined;
    } finally {
      unmake();
    }
  };

  try {
    await unless_given_up(start());

    let scrolled: ScrollPlace | undefined;
    if (!isEngineComplete() && can_start_early(options)) {
      input = new EarlyInput(host);
      let result = await show_early(options);
      // The sheet itself may be fine; missing code that only drawing meets counts here, too.
      if (result === "stopped") result = await show_early(options);
      if (result !== "shown") scrolled = await show_without_formulas();
    }

    while (!isEngineComplete()) {
      await unless_given_up(start());
      await unless_given_up(complete_engine());
    }
    const started = grid ?? make(options);
    if (scrolled) scroller()?.scrollTo({ left: scrolled.scrollLeft, top: scrolled.scrollTop });
    void input?.release(started);
    // A new grid tells its first events one microtask later.
    await Promise.resolve();
    return { grid: started, sendEvents: stop_recording?.() ?? (() => {}) };
  } catch (error) {
    input?.drop();
    unmake();
    throw error;
  } finally {
    signal?.removeEventListener("abort", give_up);
  }
}

async function complete_engine(): Promise<void> {
  try {
    await completeEngine();
  } catch (error) {
    throw normalizeSheetwriteError(error, "initialization-failed", "initialize");
  }
}
