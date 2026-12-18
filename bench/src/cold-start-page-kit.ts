import {
  type AssetLoad,
  assetKind,
  type BulkWriteMode,
  type BulkWriteReport,
  type LongTask,
  LONG_TASK_MS,
  type PageLoadReport,
  type PhaseSpan,
  SCROLL_FRAMES,
  SCROLL_STEP_PX,
  type ScrollReport,
  SETTLE_MS,
  STUTTER_INTERVALS,
} from "./cold-start-protocol.js";
import { median } from "./stats.js";

// What both cold-start pages measure the same way. A page reports through DOM
// elements, as grid-lifetime-page.ts does: the driver waits for
// `#cold-start-load[data-state=done]`, clicks `#run-scroll`, `#run-write` and
// `#run-write-cells`, and reads the JSON each `<output>` holds. No page global carries results.

// Registered when the bundle runs, with `buffered`, so the tasks that ran before
// it (the HTML and the bundle's own compile) are in the list too.
const long_tasks: LongTask[] = [];
new PerformanceObserver((list) => {
  for (const entry of list.getEntries()) {
    long_tasks.push({ startMs: entry.startTime, durationMs: entry.duration });
  }
}).observe({ type: "longtask", buffered: true });

/** Layout shift score of the load, as Core Web Vitals counts it: shifts no input caused. */
let layout_shift = 0;
new PerformanceObserver((list) => {
  for (const entry of list.getEntries()) {
    if (!("value" in entry) || typeof entry.value !== "number") continue;
    if ("hadRecentInput" in entry && entry.hadRecentInput === true) continue;
    layout_shift += entry.value;
  }
}).observe({ type: "layout-shift", buffered: true });

export function requiredElement<T extends Element>(selector: string, type: new () => T): T {
  const element = document.querySelector(selector);
  if (!(element instanceof type)) throw new Error(`the page has no ${selector}`);
  return element;
}

/** Spans of the page's own work, in milliseconds since navigation start. */
export class PhaseLog {
  readonly spans: PhaseSpan[] = [];

  mark(name: string, at_ms = performance.now()): void {
    this.spans.push({ name, startMs: at_ms, endMs: at_ms });
  }

  run<T>(name: string, work: () => T): T {
    const start_ms = performance.now();
    const result = work();
    this.spans.push({ name, startMs: start_ms, endMs: performance.now() });
    return result;
  }

  async wait<T>(name: string, work: Promise<T>, start_ms = performance.now()): Promise<T> {
    const result = await work;
    this.spans.push({ name, startMs: start_ms, endMs: performance.now() });
    return result;
  }
}

/**
 * Resolves with the time of the first frame in which `isShowing` holds.
 *
 * The check runs in a ResizeObserver callback on a one-pixel sentinel whose
 * width a requestAnimationFrame callback flips every frame. Resize observations
 * run after every animation frame callback and layout of a frame, just before
 * it is painted, so the check sees what that frame paints, whichever order the
 * grid's own frame callbacks run in, and the time it records is that frame's.
 */
export function firstFrameWhere(isShowing: () => boolean): Promise<number> {
  const { promise, resolve } = Promise.withResolvers<number>();
  const sentinel = document.createElement("div");
  sentinel.style.cssText =
    "position:fixed;left:0;top:0;width:1px;height:1px;pointer-events:none;visibility:hidden";
  document.body.append(sentinel);
  let is_done = false;
  let is_wide = false;
  const observer = new ResizeObserver(() => {
    if (is_done || !isShowing()) return;
    is_done = true;
    resolve(performance.now());
    observer.disconnect();
    sentinel.remove();
  });
  observer.observe(sentinel);
  const flip = (): void => {
    if (is_done) return;
    is_wide = !is_wide;
    sentinel.style.width = is_wide ? "2px" : "1px";
    requestAnimationFrame(flip);
  };
  requestAnimationFrame(flip);
  return promise;
}

function asset_loads(): AssetLoad[] {
  const entries: PerformanceResourceTiming[] = [
    ...performance.getEntriesByType("navigation"),
    ...performance.getEntriesByType("resource"),
  ].filter(
    (entry): entry is PerformanceResourceTiming => entry instanceof PerformanceResourceTiming,
  );
  return entries.map((entry) => {
    const path = new URL(entry.name).pathname;
    return {
      path,
      kind: entry instanceof PerformanceNavigationTiming ? "html" : assetKind(path),
      transferBytes: entry.transferSize,
      encodedBytes: entry.encodedBodySize,
      decodedBytes: entry.decodedBodySize,
      responseEndMs: entry.responseEnd,
    };
  });
}

/** Waits `SETTLE_MS` after the sheet shows, then writes the load report for the driver. */
export async function reportLoad(
  report: Omit<PageLoadReport, "longTasks" | "assets" | "domNodes" | "layoutShift">,
): Promise<void> {
  const settled = Promise.withResolvers<void>();
  setTimeout(settled.resolve, SETTLE_MS);
  await settled.promise;
  const full: PageLoadReport = {
    ...report,
    longTasks: long_tasks.filter((task) => task.durationMs > LONG_TASK_MS),
    layoutShift: layout_shift,
    assets: asset_loads(),
    domNodes: document.getElementsByTagName("*").length,
  };
  publish("#cold-start-load", full);
}

function publish(selector: string, value: unknown): void {
  const output = requiredElement(selector, HTMLOutputElement);
  output.textContent = JSON.stringify(value);
  output.dataset.state = "done";
}

/** Shows an error where the driver waits, so a failed page fails the run at once. */
export function publishFailure(error: unknown): void {
  const output = requiredElement("#cold-start-load", HTMLOutputElement);
  output.textContent = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
  output.dataset.state = "failed";
}

function next_frame(): Promise<number> {
  const { promise, resolve } = Promise.withResolvers<number>();
  requestAnimationFrame(resolve);
  return promise;
}

/** Resolves after the frame that follows the current task has been painted. */
export async function afterNextPaint(): Promise<void> {
  await next_frame();
  const { promise, resolve } = Promise.withResolvers<void>();
  const channel = new MessageChannel();
  channel.port1.onmessage = () => resolve();
  channel.port2.postMessage(null);
  await promise;
}

/**
 * Scrolls `scroller` down `SCROLL_STEP_PX` per frame for `SCROLL_FRAMES`
 * frames, as a steady wheel or trackpad scroll does, and records the time
 * between frames. Each grid redraws from its own scroll listener.
 */
async function measure_scroll(scroller: HTMLElement): Promise<ScrollReport> {
  // A frame's work starts with its scroll event: a capturing listener on the
  // document runs before the grid's own. It ends when a message posted from
  // the frame's animation callbacks arrives, after the frame's rendering.
  let scroll_event_ms: number | undefined;
  const on_scroll = (): void => {
    scroll_event_ms ??= performance.now();
  };
  document.addEventListener("scroll", on_scroll, { capture: true });
  const channel = new MessageChannel();
  const after_rendering = (): Promise<number> => {
    const { promise, resolve } = Promise.withResolvers<number>();
    channel.port1.onmessage = () => resolve(performance.now());
    channel.port2.postMessage(null);
    return promise;
  };

  const start_top = scroller.scrollTop;
  const stamps = [await next_frame()];
  const work: number[] = [];
  try {
    for (let frame = 0; frame < SCROLL_FRAMES; frame++) {
      scroller.scrollTop += SCROLL_STEP_PX;
      scroll_event_ms = undefined;
      stamps.push(await next_frame());
      const rendered_ms = await after_rendering();
      if (scroll_event_ms !== undefined) work.push(rendered_ms - scroll_event_ms);
    }
  } finally {
    document.removeEventListener("scroll", on_scroll, { capture: true });
    channel.port1.close();
  }
  if (work.length === 0) throw new Error("no scroll event reached the document");

  const intervals = stamps.slice(1).map((stamp, index) => stamp - (stamps[index] ?? stamp));
  const median_ms = median(intervals);
  const elapsed_ms = (stamps.at(-1) ?? 0) - (stamps[0] ?? 0);
  return {
    frames: intervals.length,
    worstFrameMs: Math.max(...intervals),
    medianFrameMs: median_ms,
    worstFrameWorkMs: Math.max(...work),
    medianFrameWorkMs: median(work),
    stutters: intervals.filter((interval) => interval >= STUTTER_INTERVALS * median_ms).length,
    averageFps: (intervals.length * 1_000) / elapsed_ms,
    scrolledPx: scroller.scrollTop - start_top,
  };
}

/**
 * Wires `#run-scroll`, `#run-write` and `#run-write-cells` to the grid's
 * scroller and its bulk writes. `pass` numbers the writes on the page.
 */
export function wireInteractions(
  scroller: () => HTMLElement,
  bulkWrite: (mode: BulkWriteMode, pass: number) => Promise<BulkWriteReport>,
): void {
  const wire = (button: string, output: string, run: () => Promise<unknown>): void => {
    requiredElement(button, HTMLButtonElement).addEventListener("click", () => {
      run().then(
        (report) => publish(output, report),
        (error: unknown) => publish(output, { error: String(error) }),
      );
    });
  };
  let pass = 0;
  wire("#run-scroll", "#cold-start-scroll", () => measure_scroll(scroller()));
  wire("#run-write", "#cold-start-write", () => bulkWrite("batch", ++pass));
  wire("#run-write-cells", "#cold-start-write-cells", () => bulkWrite("cells", ++pass));
}
