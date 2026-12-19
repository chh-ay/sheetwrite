import { test as base, expect, type Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";

export { expect };
export { siteUrl } from "./playwright.config.js";

/**
 * Every spec's `page` fails its test when the page throws, logs a console
 * error, or a Worker reports an error. A test that provokes errors on purpose
 * opts out with `test.use({ allowErrors: true })`.
 */
export const test = base.extend<{ allowErrors: boolean }>({
  allowErrors: [false, { option: true }],
  page: async ({ page, allowErrors: allow_errors }, use) => {
    const errors: string[] = [];
    page.on("console", (message) => {
      if (message.type() === "error") errors.push(`console: ${message.text()}`);
    });
    page.on("pageerror", (error) => errors.push(`page: ${error.message}`));
    page.context().on("weberror", (error) => errors.push(`worker: ${error.error().message}`));
    await use(page);
    if (!allow_errors) expect(errors).toEqual([]);
  },
});

/** Interactive docs steps need attached listeners; the root component marks hydration. */
export async function waitForHydration(page: Page): Promise<void> {
  await page.waitForSelector('html[data-hydrated="true"]', { timeout: 15_000 });
}

/**
 * How long a showcase may take to start. It starts on animation frames: the
 * island hydrates after one, and the grid starts when an IntersectionObserver
 * sees its host. A WebKit that has just launched on Linux holds its first
 * frames back while it warms up, for up to five and a half seconds on CI, so
 * the 5 s default fails a test that is among the first in its worker.
 */
export const SHOWCASE_START_TIMEOUT_MS = 30_000;

/** Waits until the spreadsheet showcase is ready: its width choices enable with its scenario. */
export async function spreadsheetShowcaseReady(page: Page): Promise<void> {
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled({
    timeout: SHOWCASE_START_TIMEOUT_MS,
  });
}

/** Whether the document fits the viewport width without a sideways scroll. */
export function fitsViewport(page: Page): Promise<boolean> {
  return page.evaluate(
    () => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1,
  );
}

/** Waits two animation frames, so layout and paint of the last change have happened. */
export function nextFrames(page: Page): Promise<unknown> {
  return page.evaluate(() => {
    const { promise, resolve } = Promise.withResolvers<void>();
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
    return promise;
  });
}

/**
 * Resize the viewport to a new size and wait for the page's resize event.
 * WebKit delivers it about 100 ms after the new size applies, and an open
 * list or menu closes on a window resize, so a late event would close one the
 * test opens next.
 */
export async function resizeViewport(
  page: Page,
  size: { width: number; height: number },
): Promise<void> {
  await page.evaluate(() => {
    delete document.documentElement.dataset.testResized;
    addEventListener(
      "resize",
      () => {
        document.documentElement.dataset.testResized = "";
      },
      { once: true },
    );
  });
  await page.setViewportSize(size);
  await page.waitForFunction(() => document.documentElement.dataset.testResized !== undefined);
}

/**
 * The key that moves focus to the next control. WebKit on macOS, as Safari by
 * default, tabs only to text fields and lists; Option+Tab reaches buttons too.
 */
export function tabKey(browser_name: string): "Tab" | "Alt+Tab" {
  return browser_name === "webkit" && process.platform === "darwin" ? "Alt+Tab" : "Tab";
}

/** Layout rounds boxes to device pixels, so a measured edge or length can be off by this much. */
export const BOX_ROUNDING_PX = 1;

/** Text of the cells in a grid's ARIA mirror. */
export function gridCellTexts(page: Page, grid = ".sheetwrite"): Promise<string[]> {
  return page.locator(`${grid} [role="gridcell"]`).allTextContents();
}

/**
 * The resolved value of one cell, read from the Grid a page publishes on
 * `window` (a dotted path such as `__sheetwriteVueWorkbench.grid`).
 */
export function cellValue(
  page: Page,
  handle: string,
  sheet: string,
  row: number,
  col: number,
): Promise<unknown> {
  return page.evaluate(
    ({ handle, sheet, row, col }) => {
      const grid = handle
        .split(".")
        .reduce<unknown>((owner, key) => (owner as Record<string, unknown>)?.[key], window) as
        | Grid
        | undefined;
      return grid?.store.getCell({ sheet, row, col }).resolved ?? null;
    },
    { handle, sheet, row, col },
  );
}

/**
 * Whether the composited body of a grid canvas shows cell paint. Reads a
 * screenshot, so it also works for a Worker's OffscreenCanvas, whose 2D
 * context the page cannot reach.
 */
export async function canvasPainted(page: Page, canvas: string): Promise<boolean> {
  const element = page.locator(canvas).first();
  await element.scrollIntoViewIfNeeded();
  const box = await element.boundingBox();
  if (!box || box.width <= 80 || box.height <= 56) return false;
  const image = await page.screenshot({
    clip: {
      x: box.x + 64,
      y: box.y + 40,
      width: Math.min(320, box.width - 64),
      height: Math.min(180, box.height - 40),
    },
  });
  return hasOpaqueForeground(await screenshotPixels(page, image));
}

/** RGBA pixels of a page screenshot, decoded by the browser. */
export async function screenshotPixels(page: Page, image: Buffer): Promise<Uint8ClampedArray> {
  // Return the typed array itself: Playwright sends it as one binary payload,
  // while a plain number array serializes every channel value separately,
  // which can exceed the poll timeout on a loaded Firefox page.
  return page.evaluate(async (encoded) => {
    const source = new Image();
    source.src = `data:image/png;base64,${encoded}`;
    await source.decode();
    const canvas = document.createElement("canvas");
    canvas.width = source.naturalWidth;
    canvas.height = source.naturalHeight;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("A 2D canvas context is unavailable");
    context.drawImage(source, 0, 0);
    return context.getImageData(0, 0, canvas.width, canvas.height).data;
  }, image.toString("base64"));
}

/**
 * Returns whether an RGBA sample contains fully opaque paint that differs from
 * its background. The most frequent opaque color is treated as the background.
 */
export function hasOpaqueForeground(rgba: ArrayLike<number>): boolean {
  const opaque_colors = new Map<string, number>();
  let opaque_pixels = 0;
  for (let offset = 0; offset + 3 < rgba.length; offset += 4) {
    if (rgba[offset + 3] !== 255) continue;
    opaque_pixels += 1;
    const key = `${rgba[offset]},${rgba[offset + 1]},${rgba[offset + 2]}`;
    opaque_colors.set(key, (opaque_colors.get(key) ?? 0) + 1);
  }
  if (opaque_colors.size < 2) return false;
  let dominant_count = 0;
  for (const count of opaque_colors.values()) dominant_count = Math.max(dominant_count, count);
  return dominant_count < opaque_pixels;
}

/**
 * Where the focus is against the grid host `grid`: on it, inside it, inside
 * the shell part `part`, before or after it in the document, or nowhere.
 */
export function focusAt(page: Page, grid: string, part?: string): Promise<string> {
  return page.evaluate(
    ([grid_selector, part_selector]) => {
      const active = document.activeElement;
      const host = document.querySelector(grid_selector);
      const region = part_selector === undefined ? null : document.querySelector(part_selector);
      if (host === null || active === null || active === document.body) return "none";
      if (active === host) return "grid";
      if (region?.contains(active)) return "part";
      if (host.contains(active)) return "inside";
      return host.compareDocumentPosition(active) & Node.DOCUMENT_POSITION_FOLLOWING
        ? "after"
        : "before";
    },
    [grid, part] as const,
  );
}
