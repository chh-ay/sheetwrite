import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/**
 * The fixture's pivot below its header, size by size: what Excel 16.0.20625
 * showed in its PivotTable over the same model, with the same calculated
 * columns, after it refreshed the model and calculated them itself.
 */
const EXCEL_ROWS = ["big|12|48", "small|3|40", "Grand Total|15|88"];

/** The same WASM engine computes calculated columns in every browser and layout. */
async function expect_excel_values(page: Page): Promise<void> {
  await page.goto("/test/calculated-columns/");
  await expect(page.locator("#calculated-columns-status")).toHaveAttribute("data-status", "ready", {
    timeout: 30_000,
  });
  const cells = (await page.locator("#calculated-columns-cells").textContent()) ?? "";
  expect(cells.split("\n").slice(1)).toEqual(EXCEL_ROWS);
}

test("@portability a model pivot groups by a calculated column as in Excel @fixture", async ({
  page,
}) => {
  await expect_excel_values(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("@portability a model pivot groups by a calculated column as in Excel @fixture", async ({
    page,
  }) => {
    await expect_excel_values(page);
  });
});
