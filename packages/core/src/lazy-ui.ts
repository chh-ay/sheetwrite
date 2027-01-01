import { datePickerModule } from "./date-picker-module.js";
import { lazyModule } from "./lazy-module.js";
import { scheduleFrame } from "./scope.js";

/**
 * Grid UI that loads on first use, so it stays out of the first load: the
 * context menu, the sheet tabs, the note popover, the list dropdown, the
 * custom-editor host, the date picker, the object layer, the freeze bars and
 * the move grip. Each module loads once per page.
 * The grid preloads them all once it has painted and the page is idle, or at
 * once when a pointer or focus first reaches it, so a first right-click or tab
 * switch finds its code already there.
 */

export const contextMenuModule = lazyModule(() => import("./context-menu.js"));
export const sheetTabsModule = lazyModule(() => import("./sheet-tabs.js"));
export const notePopoverModule = lazyModule(() => import("./note-popover.js"));
export const validationEditorModule = lazyModule(() => import("./validation-editor.js"));
export const customEditorModule = lazyModule(() => import("./custom-editor.js"));
export const objectLayerModule = lazyModule(() => import("./object-layer.js"));
export const freezeBarsModule = lazyModule(() => import("./freeze-bars.js"));
export const moveGripsModule = lazyModule(() => import("./move-grips.js"));

const GRID_UI_MODULES = [
  contextMenuModule,
  sheetTabsModule,
  notePopoverModule,
  validationEditorModule,
  customEditorModule,
  datePickerModule,
  objectLayerModule,
  freezeBarsModule,
  moveGripsModule,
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

/** The longest wait for a moment without work; an idle page can keep a call back for much longer. */
const IDLE_TIMEOUT_MS = 2000;

/** Runs `run` once when nobody types or scrolls, or not at all once `signal` aborts. */
export function whenIdle(signal: AbortSignal, run: () => void): void {
  const once = (): void => {
    if (!signal.aborted) run();
  };
  if (typeof requestIdleCallback === "function")
    requestIdleCallback(once, { timeout: IDLE_TIMEOUT_MS });
  else setTimeout(once, 0);
}

/**
 * Run `preload` once: in idle time after the next frame has painted (with
 * `idle: false`, in the first task after it), or at once on the first
 * pointer or focus that reaches `host`, whichever comes first. Nothing runs
 * once `signal` aborts.
 */
export function schedulePreload(
  host: HTMLElement,
  signal: AbortSignal,
  preload: () => void,
  { idle = true }: { idle?: boolean } = {},
): void {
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
    if (idle && typeof requestIdleCallback === "function") {
      const request = requestIdleCallback(run, { timeout: IDLE_TIMEOUT_MS });
      cancel_idle = () => cancelIdleCallback(request);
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
