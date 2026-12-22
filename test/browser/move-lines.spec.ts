import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, spreadsheetShowcaseReady, test } from "./fixtures.js";

// The dots that drag selected rows and columns, with a real pointer on the
// spreadsheet showcase. The unit tests cover where a drop lands and what it
// changes; only a browser captures the pointer and scrolls.

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
  }
}

async function open(page: Page): Promise<void> {
  await page.goto("/showcases/spreadsheet/");
  await spreadsheetShowcaseReady(page);
}

/** The dates down column A, which name the rows wherever they move. */
function dates(page: Page): Promise<unknown[]> {
  return page.evaluate(() => {
    const store = window.__sheetwriteSpreadsheetGrid?.store;
    const sheet = store?.getWorkbook().sheets[0];
    if (!store || !sheet) throw new Error("The spreadsheet showcase has not published its grid");
    return Array.from(
      { length: 49 },
      (_, row) => store.getCell({ sheet: sheet.id, row, col: 0 }).resolved,
    );
  });
}

/** The screen middle of a row's number, with the grid brought on screen. */
async function row_number(page: Page, row: number): Promise<{ x: number; y: number }> {
  const scroller = page.locator(".sheetwrite-scroller").first();
  await scroller.evaluate((element) => element.scrollIntoView({ block: "center" }));
  const box = await scroller.boundingBox();
  if (box === null) throw new Error("The grid must have a scroller");
  const y = await page.evaluate(
    ([left, top, height, target]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const hits: number[] = [];
      for (let at = Math.ceil(top); at < top + height; at++) {
        if (grid?.getCellAtPoint(left, at)?.row === target) hits.push(at);
      }
      return hits[Math.floor(hits.length / 2)] ?? null;
    },
    [box.x + 80, box.y, box.height, row] as const,
  );
  if (y === null) throw new Error(`Row ${row + 1} must be on screen`);
  return { x: box.x + 16, y };
}

test("a row held below the cells scrolls the sheet, lands where it is dropped, and one undo takes it back @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await open(page);
  const before = await dates(page);
  const number = await row_number(page, 1);
  await page.mouse.click(number.x, number.y);

  const dots = page.locator(".sheetwrite-move-grip");
  await expect(dots).toBeVisible();
  const from = await dots.boundingBox();
  const scroller = page.locator(".sheetwrite-scroller").first();
  const cells = await scroller.boundingBox();
  if (from === null || cells === null) throw new Error("The dots and the cells must be on screen");
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x, cells.y + cells.height + 20, { steps: 5 });
  await expect.poll(() => scroller.evaluate((element) => element.scrollTop)).toBeGreaterThan(150);
  await page.mouse.up();

  const after = await dates(page);
  expect(after.indexOf(before[1])).toBeGreaterThan(5);
  expect(after.filter((date) => date !== before[1])).toEqual(
    before.filter((date) => date !== before[1]),
  );

  await page.keyboard.press("ControlOrMeta+z");
  expect(await dates(page)).toEqual(before);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("a selected row shows no dots, and Move Down moves it", async ({ page }) => {
    await open(page);
    const before = await dates(page);
    // The freeze bar's touch target covers the first two rows' numbers.
    const number = await row_number(page, 4);
    await page.touchscreen.tap(number.x, number.y);
    await expect
      .poll(() => page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getSelection()?.kind))
      .toBe("row");
    await expect(page.locator(".sheetwrite-move-grip")).toBeHidden();

    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.moveRowDown());
    expect(await dates(page)).toEqual([
      ...before.slice(0, 4),
      before[5],
      before[4],
      ...before.slice(6),
    ]);
  });
});
