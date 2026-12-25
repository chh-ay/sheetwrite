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
import {
  areAddonsInstalled,
  GridImpl,
  initSheetwrite,
  startPage,
  whenFirstFramePainted,
} from "./grid.js";
import type { HeldInput } from "./held-input.js";
import { gridFromSnapshot } from "./persistence.js";
import { isStore } from "./store/engine-registry.js";
import type { CreateGridOptions } from "./types/grid-start.js";
import type { Grid, GridOptions } from "./types/grid.js";

/** The first picture normally takes a few milliseconds; a worker that is slow to start holds up nothing. */
const FIRST_PICTURE_LIMIT_MS = 1_000;

/** What a caller does with a grid before the app has it. */
export interface GridStartHooks {
  /** Runs right after the grid is made, and again for the new one if it has to be made again. */
  made?(grid: Grid): void;
  /** The grid's first picture is drawn, but the app can't have the grid yet. */
  paintedEarly?(): void;
  /** A start that this one replaces had the focus, so keys go to the new grid. */
  hadFocus?: boolean;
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
 * Whether a grid with the option may show on the engine's first file. Such a
 * grid may be made twice, so an option that holds the app's own code waits for
 * all of the engine; `config` may hold some, such as `onClick` of a toolbar item.
 */
const SHOWS_EARLY = {
  workbook: true,
  data: true,
  datasource: false,
  datasourceStorage: true,
  renderer: true,
  progress: true,
  workerUrl: true,
  presentation: true,
  renderers: false,
  editors: false,
  rowSelection: true,
  datePicker: false,
  protectionResolver: false,
  mutationPolicy: true,
  transactionResourceLimits: true,
  hyperlinkActivation: true,
  addons: false,
  theme: true,
  readOnly: true,
  config: "if-plain-data",
  overscan: true,
  minColumns: true,
} as const satisfies Record<keyof GridOptions, boolean | "if-plain-data">;

function is_plain_data(value: unknown): boolean {
  if (typeof value !== "object" || value === null) return typeof value !== "function";
  const is_plain = Array.isArray(value) || Object.getPrototypeOf(value) === Object.prototype;
  return is_plain && Object.values(value).every(is_plain_data);
}

/** A host's store lives in the engine that a second start replaces. */
function can_start_early(options: CreateGridOptions): boolean {
  if (areAddonsInstalled() || (options.workbook && isStore(options.workbook))) return false;
  return (Object.keys(SHOWS_EARLY) as (keyof GridOptions)[]).every(
    (key) =>
      options[key] === undefined ||
      (SHOWS_EARLY[key] === "if-plain-data" ? is_plain_data(options[key]) : SHOWS_EARLY[key]),
  );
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
  let held: HeldInput | undefined;
  let changes: HostChanges | undefined;
  let stop_recording: (() => () => void) | undefined;
  /** Whether a grid that went away had the focus, which the next one takes over. */
  let had_focus = hooks.hadFocus ?? false;
  const make = (): GridImpl => {
    changes = new HostChanges(host);
    grid = onIncompleteEngine(() => buildGrid(host, options));
    changes.settle();
    stop_recording = grid.recordEvents();
    if (had_focus) host.focus({ preventScroll: true });
    hooks.made?.(grid);
    return grid;
  };
  const unmake = (): void => {
    if (grid === undefined) return;
    // Text for a tab's name must not go to the cells of the next grid.
    had_focus = host.matches(":focus-within") && !host.querySelector(".sheetwrite-tabbar :focus");
    discard(grid);
    changes?.undo();
    grid = changes = undefined;
  };

  const given_up = Promise.withResolvers<never>();
  given_up.promise.catch(() => {});
  // The element is free at once: the caller may start another grid in it in the same task.
  const give_up = (): void => {
    unmake();
    given_up.reject(signal?.reason);
  };
  signal?.addEventListener("abort", give_up, { once: true });

  const unless_given_up = <Result>(work: Promise<Result>): Promise<Result> =>
    Promise.race([work, given_up.promise]);

  /**
   * Shows the grid on the engine's first file until all of it is there. The
   * first call of a function that isn't in that file stops the engine, and
   * the grid goes: a sheet that needs more waits, without a list of what does.
   */
  const show_early = async (): Promise<void> => {
    // Asked right before the grid is made: another one may have stopped the engine since it started.
    while (!isEngineLoaded()) await unless_given_up(start());
    const generation = engineGeneration();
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
      const made = make();
      made.heldInput.start(held);
      held = made.heldInput;
      const picture = shown(made, hooks.paintedEarly);
      await unless_given_up(Promise.race([picture.then(() => rest), stopped.promise]));
    } catch (error) {
      if (signal?.aborted || !endIncompleteEngine(generation)) throw error;
    } finally {
      forget_failure();
    }

    if (endIncompleteEngine(generation)) unmake();
    // The engine failed for a reason of its own, which another start wouldn't change.
    else if (generation !== engineGeneration()) throw engineFailedError();
  };

  try {
    await unless_given_up(start());

    if (!isEngineComplete() && can_start_early(options)) await show_early();

    while (!isEngineComplete()) {
      await unless_given_up(start());
      await unless_given_up(complete_engine());
    }
    const started = grid ?? make();
    if (held) {
      if (held !== started.heldInput) started.heldInput.start(held);
      void started.heldInput.release();
    }
    // A new grid tells its first events one microtask later.
    await Promise.resolve();
    return { grid: started, sendEvents: stop_recording?.() ?? (() => {}) };
  } catch (error) {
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
