import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/**
 * The fixture's pivot below its header, year by year, with YTD, LY, Fiscal
 * YTD and January 5: what Excel 16.0.20625 returned for the same model
 * through COM. A relationship by date makes the dates a date table, so the
 * January 5 filter replaces each year's.
 */
const EXCEL_ROWS = ["2025|38||5|10", "2026|37|38|8|10", "Grand Total|37|38|8|10"];

/** The same WASM engine computes time intelligence in every browser and layout. */
async function expect_excel_values(page: Page): Promise<void> {
  await page.goto("/test/time-intelligence/");
  await expect(page.locator("#time-intelligence-status")).toHaveAttribute("data-status", "ready", {
    timeout: 30_000,
  });
  const cells = (await page.locator("#time-intelligence-cells").textContent()) ?? "";
  expect(cells.split("\n").slice(1)).toEqual(EXCEL_ROWS);
}

test("@portability time intelligence measures compute as in Excel @fixture", async ({ page }) => {
  await expect_excel_values(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("@portability time intelligence measures compute as in Excel @fixture", async ({ page }) => {
    await expect_excel_values(page);
  });
});
