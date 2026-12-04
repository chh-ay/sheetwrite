import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

// Excel's worksheet slicer on the Analysis showcase's pivot, driven with a
// real pointer: the floating object's buttons, their hit areas and their
// touch size, which the unit tests cannot reach.

declare global {
  interface Window {
    __sheetwriteAnalysisGrid?: Grid;
  }
}

const SUMMARY = "summary";

/** Opens the Summary sheet and places a Region slicer over its pivot beside the chart. */
async function region_slicer(page: Page): Promise<void> {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  await page.evaluate((sheet) => {
    const grid = window.__sheetwriteAnalysisGrid;
    const pivot = grid?.getPivots(sheet)[0];
    const field = pivot?.columns[0];
    if (!grid || !pivot || field === undefined) throw new Error("the Summary pivot is missing");
    grid.setSlicer(
      {
        kind: "slicer",
        id: "region",
        name: "Region",
        anchor: { row: 1, col: 1, offsetX: 0, offsetY: 0, width: 180, height: 240 },
        pivots: [pivot.id],
        field,
      },
      sheet,
    );
  }, SUMMARY);
}

test("filters the pivot from a slicer button, adds an item with Ctrl+click and clears the filter", async ({
  page,
}) => {
  await region_slicer(page);
  const items = page.locator(".sheetwrite-slicer .sheetwrite-slicer-item");
  await expect(items.first()).toBeVisible();
  const count = await items.count();
  expect(count).toBeGreaterThan(1);

  const kept = () =>
    page.evaluate(
      (sheet) => window.__sheetwriteAnalysisGrid?.getPivots(sheet)[0]?.filters?.[0]?.values.length,
      SUMMARY,
    );
  await items.nth(0).click();
  await expect.poll(kept).toBe(1);
  await items.nth(1).click({ modifiers: ["ControlOrMeta"] });
  await expect.poll(kept).toBe(2);
  await expect(items.nth(1)).toHaveAttribute("aria-selected", "true");

  await page.getByRole("button", { name: "Clear Filter" }).click();
  await expect.poll(kept).toBeUndefined();
});

test.describe("on touch", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("gives every slicer button a 44 px target", async ({ page }) => {
    await region_slicer(page);
    const items = page.locator(".sheetwrite-slicer .sheetwrite-slicer-item");
    await expect(items.first()).toBeVisible();
    for (const box of await items.evaluateAll((buttons) =>
      buttons.map((button) => button.getBoundingClientRect().height),
    )) {
      expect(box).toBeGreaterThanOrEqual(44);
    }
  });
});
