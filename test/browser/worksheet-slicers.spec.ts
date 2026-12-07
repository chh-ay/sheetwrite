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

/** Opens the Summary sheet and brings its Region slicer into view with the name box. */
async function region_slicer(page: Page): Promise<void> {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  const anchor = await page.evaluate(
    (sheet) =>
      window.__sheetwriteAnalysisGrid?.getSlicers(sheet).find((slicer) => slicer.kind === "slicer")
        ?.anchor,
    SUMMARY,
  );
  if (!anchor) throw new Error("the Summary sheet has no slicer");
  // Selecting the slicer's anchor cell scrolls its top into view.
  const name_box = page.getByRole("textbox", { name: "Cell reference" });
  await name_box.fill(`${String.fromCharCode(65 + anchor.col)}${anchor.row + 1}`);
  await name_box.press("Enter");
}

// The showcase places the slicer right of its chart, which needs a desktop width.
test.use({ viewport: { width: 1440, height: 900 } });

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

  // The timeline beside it has its own Clear Filter.
  await page.locator(".sheetwrite-slicer").getByRole("button", { name: "Clear Filter" }).click();
  await expect.poll(kept).toBeUndefined();
});

test("Slicer › Buttons › Width shows the buttons' width while the width is automatic", async ({
  page,
}) => {
  await region_slicer(page);
  const region = page.locator(".sheetwrite-slicer").first();
  await region.locator(".sheetwrite-slicer-caption").click();
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Slicer", exact: true }).click();
  const width = ribbon.locator('[data-command="slicerButtonWidth"] input');
  if (!(await width.isVisible())) await ribbon.getByRole("button", { name: "Buttons" }).click();
  // Excel's box shows the width the buttons have, in inches, though the
  // slicer saves none until one is typed.
  const drawn = await region
    .locator(".sheetwrite-slicer-item")
    .first()
    .evaluate((button) => button.getBoundingClientRect().width);
  await expect(width).toHaveValue(`${(drawn / 96).toFixed(2)}"`);
  const saved = await page.evaluate(
    (sheet) =>
      window.__sheetwriteAnalysisGrid?.getSlicers(sheet).find((slicer) => slicer.kind === "slicer"),
    SUMMARY,
  );
  expect(saved !== undefined && "buttonWidth" in saved).toBe(false);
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
