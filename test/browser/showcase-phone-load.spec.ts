import type { Browser, Page } from "@playwright/test";

import { builtPagesMatching } from "./built-pages.js";
import { canvasPainted, expect, nextFrames, test, waitForHydration } from "./fixtures.js";

/** Every page that mounts a live grid: each showcase (not the hub) and each framework workbench. */
const PAGES = builtPagesMatching(/data-island="(?!showcase-hub-)(?:showcase|workbench)-/);
const PHONE = { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true } as const;
const DESKTOP = { viewport: { width: 1440, height: 900 } } as const;
/** How long a grid may take to paint once the reader has scrolled past it. */
const PAINT_MS = 30_000;
/** A grid's root; a grid's own widgets never nest another one. */
const GRID = ".sheetwrite:not(.sheetwrite .sheetwrite)";

/**
 * Scrolls from the top to the end of the page half a screen at a time, two
 * frames per step, as a reader would. Each demo comes near the screen on
 * the way, so the page starts every grid it holds.
 */
async function scroll_through(page: Page): Promise<void> {
  await waitForHydration(page);
  for (let y = 0; y <= (await page.evaluate(() => document.documentElement.scrollHeight));) {
    y = await page.evaluate((top) => {
      scrollTo(0, top);
      return top + innerHeight / 2;
    }, y);
    await nextFrames(page);
  }
}

/** How many of the page's grids show painted cells. */
async function painted_grids(page: Page): Promise<number> {
  let painted = 0;
  const count = await page.locator(GRID).count();
  for (let index = 0; index < count; index++) {
    if (await canvasPainted(page, `${GRID} >> nth=${index} >> .sheetwrite-canvas`)) painted += 1;
  }
  return painted;
}

/** How many grids the page paints on a desktop screen, where every showcase loads. */
async function desktop_grids(browser: Browser, path: string): Promise<number> {
  const context = await browser.newContext(DESKTOP);
  try {
    const page = await context.newPage();
    await page.goto(path);
    await scroll_through(page);
    await page.waitForLoadState("networkidle");
    await expect
      .poll(
        async () => {
          const grids = await page.locator(GRID).count();
          return grids > 0 && (await painted_grids(page)) === grids;
        },
        { timeout: PAINT_MS },
      )
      .toBe(true);
    return await page.locator(GRID).count();
  } finally {
    await context.close();
  }
}

test.describe("on a phone", () => {
  test.use(PHONE);

  for (const path of PAGES) {
    test(`${path} paints every grid the desktop paints`, async ({ page, browser }) => {
      test.setTimeout(3 * PAINT_MS);
      const expected = await desktop_grids(browser, path);
      await page.goto(path);
      await scroll_through(page);
      await expect.poll(() => painted_grids(page), { timeout: PAINT_MS }).toBe(expected);
    });
  }

  test("a tap on the database sheet's options button opens its menu", async ({ page }) => {
    await page.goto("/showcases/collaboration/#database");
    await scroll_through(page);
    const grid = page.getByTestId("dbx-grid");
    const options = grid.getByRole("button", { name: /^Options for .* sheet$/ });
    await expect(options).toBeAttached({ timeout: PAINT_MS });
    // Scroll the page, not the tab strip, so the strip stays where the grid left it.
    await grid.evaluate((element) => element.scrollIntoView({ block: "center" }));
    await nextFrames(page);
    // A tap lands on whatever is drawn at the button's centre, as a finger would.
    const box = await options.boundingBox();
    if (box === null) throw new Error("The sheet options button has no box");
    await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
    await expect(grid.getByRole("menu", { name: /sheet options$/ })).toBeVisible();
  });
});
