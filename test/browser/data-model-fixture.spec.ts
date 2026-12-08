import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/**
 * The fixture's pivot below its header, week by week: what Excel 16.0.20625
 * showed in its PivotTable over the same model, read through COM. `Shipped`
 * follows the inactive ship-day relationship that its `USERELATIONSHIP`
 * turns on, and the order shipped on day 9, which the days table lacks, is
 * the "(blank)" week.
 */
const EXCEL_ROWS = ["1|42|35", "2|101|8", "(blank)||100", "Grand Total|143|143"];

/** The same WASM engine computes the DAX measures in every browser and layout. */
async function expect_excel_values(page: Page): Promise<void> {
  await page.goto("/test/data-model/");
  await expect(page.locator("#data-model-status")).toHaveAttribute("data-status", "ready", {
    timeout: 30_000,
  });
  const cells = (await page.locator("#data-model-cells").textContent()) ?? "";
  expect(cells.split("\n").slice(1)).toEqual(EXCEL_ROWS);
}

test("@portability a measure turns on an inactive relationship with USERELATIONSHIP @fixture", async ({
  page,
}) => {
  await expect_excel_values(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("@portability a measure turns on an inactive relationship with USERELATIONSHIP @fixture", async ({
    page,
  }) => {
    await expect_excel_values(page);
  });
});
