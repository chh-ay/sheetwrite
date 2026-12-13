import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/**
 * The fixture's pivot below its header, region by region, with Units and
 * Clients: what Excel 16.0.20625 showed in its PivotTable over the same data
 * model, read through COM. West has no sales and the "(blank)" item is the
 * unmatched customer.
 */
const EXCEL_ROWS = ["North|9|2", "South|1|1", "West||1", "(blank)|5|", "Grand Total|15|4"];

/** The same WASM engine lists Excel's items in every browser and layout. */
async function expect_excel_rows(page: Page): Promise<void> {
  await page.goto("/test/model-axis/");
  await expect(page.locator("#model-axis-status")).toHaveAttribute("data-status", "ready", {
    timeout: 30_000,
  });
  const cells = (await page.locator("#model-axis-cells").textContent()) ?? "";
  expect(cells.split("\n").slice(1)).toEqual(EXCEL_ROWS);
}

test("@portability a model pivot lists the items Excel lists @fixture", async ({ page }) => {
  await expect_excel_rows(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("@portability a model pivot lists the items Excel lists @fixture", async ({ page }) => {
    await expect_excel_rows(page);
  });
});
