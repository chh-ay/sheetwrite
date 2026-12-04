import { scheduleFrame } from "./scope.js";

/**
 * Grid UI that loads on first use, so it stays out of the first load: the
 * context menu, the sheet tabs, the note popover, the list dropdown, the
 * custom-editor host and the object layer. Each module loads once per page.
 * The grid preloads them all once it has painted and the page is idle, or at
 * once when a pointer or focus first reaches it, so a first right-click or tab
 * switch finds its code already there.
 */

/** A module that loads on first use. */
export interface LazyModule<T> {
  /** The module once it has arrived; null before. */
  readonly loaded: T | null;
  /** Start the load, or join the one under way. A failed load can be retried. */
  load(): Promise<T>;
  /** The module, for code that runs only once it has loaded; throws before. */
  loadedOrThrow(): T;
}

function lazy_module<T>(import_module: () => Promise<T>): LazyModule<T> {
  let loaded: T | null = null;
  let pending: Promise<T> | null = null;
  return {
    get loaded() {
      return loaded;
    },
    load: () =>
      (pending ??= import_module().then(
        (module) => (loaded = module),
        (error: unknown) => {
          // Forget the failed load, so the next use fetches again.
          pending = null;
          throw error;
        },
      )),
    loadedOrThrow: () => {
      if (loaded === null)
        throw new Error("Sheetwrite: a grid UI module was used before it loaded");
      return loaded;
    },
  };
}

export const contextMenuModule = lazy_module(() => import("./context-menu.js"));
export const sheetTabsModule = lazy_module(() => import("./sheet-tabs.js"));
export const notePopoverModule = lazy_module(() => import("./note-popover.js"));
export const validationEditorModule = lazy_module(() => import("./validation-editor.js"));
export const customEditorModule = lazy_module(() => import("./custom-editor.js"));
export const objectLayerModule = lazy_module(() => import("./object-layer.js"));

const GRID_UI_MODULES = [
  contextMenuModule,
  sheetTabsModule,
  notePopoverModule,
  validationEditorModule,
  customEditorModule,
  objectLayerModule,
] as const;

/** Load every lazy grid UI module; resolves once all have arrived. */
export async function preloadGridUi(): Promise<void> {
  await Promise.all(GRID_UI_MODULES.map((module) => module.load()));
}

/**
 * Whether the sheet tabs are part of the grid's first frame, so the frame
 * waits for their code when it has not arrived: for a workbook with several
 * sheets, or `tabs: true`. A single sheet's tabs then load at idle.
 */
export function tabsShowAtOnce(sheetCount: number, tabs: boolean | undefined): boolean {
  return tabs === true || (tabs !== false && sheetCount > 1);
}

/**
 * Load the tabs' code with the engine (`initSheetwrite`), in a browser, so a
 * grid made after it has its tabs in its first frame. The engine takes far
 * longer; a page whose grids show no tabs fetches a few KB off the critical
 * path. Settles when the code is here, or when its load failed (reported:
 * the grid tries again on first use).
 */
export async function preloadSheetTabs(): Promise<void> {
  if (typeof document === "undefined" || sheetTabsModule.loaded) return;
  await sheetTabsModule.load().catch((error: unknown) => reportError(error));
}

/** Wait for idle time after paint before an idle preload; at most this long. */
const IDLE_PRELOAD_TIMEOUT_MS = 2000;

/**
 * Run `preload` once: in idle time after the next frame has painted, or at
 * once on the first pointer or focus that reaches `host`, whichever comes
 * first. Nothing runs once `signal` aborts.
 */
export function schedulePreload(host: HTMLElement, signal: AbortSignal, preload: () => void): void {
  if (signal.aborted) return;
  let is_done = false;
  let cancel_frame: (() => void) | null = null;
  let cancel_idle: (() => void) | null = null;
  const stop = (): void => {
    is_done = true;
    cancel_frame?.();
    cancel_idle?.();
    host.removeEventListener("pointerover", run);
    host.removeEventListener("focusin", run);
    signal.removeEventListener("abort", stop);
  };
  const run = (): void => {
    if (is_done) return;
    stop();
    preload();
  };
  const after_paint = (): void => {
    if (is_done) return;
    if (typeof requestIdleCallback === "function") {
      const idle = requestIdleCallback(run, { timeout: IDLE_PRELOAD_TIMEOUT_MS });
      cancel_idle = () => cancelIdleCallback(idle);
    } else {
      const timer = setTimeout(run, 0);
      cancel_idle = () => clearTimeout(timer);
    }
  };
  host.addEventListener("pointerover", run);
  host.addEventListener("focusin", run);
  signal.addEventListener("abort", stop);
  cancel_frame = scheduleFrame(after_paint);
}
