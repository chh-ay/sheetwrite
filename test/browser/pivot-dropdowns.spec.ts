import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

// Excel's PivotTable field buttons on the Analysis showcase's pivot, driven
// with a real pointer and keyboard: the painted button's place and its hit
// area, which the unit tests cannot reach.

declare global {
  interface Window {
    __sheetwriteAnalysisGrid?: Grid;
  }
}

const SUMMARY = "summary";

test("opens a pivot field's dropdown from its header button and with Alt+Down, and filters the pivot", async ({
  page,
}) => {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();

  // Row Labels in A2 and Column Labels in B1, as Excel's compact pivot shows them.
  const buttons = page.locator(".sheetwrite-autofilter-button[data-pivot]");
  await expect(buttons).toHaveCount(2);
  // The button is painted in the overlay; the grid hit-tests a press at its place.
  const box = await buttons.first().boundingBox();
  if (!box) throw new Error("the Row Labels button is not laid out");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  const dropdown = page.getByRole("dialog", { name: "Filter Month" });
  await expect(dropdown).toBeVisible();
  await dropdown.getByRole("option").nth(1).click();
  await dropdown.getByRole("button", { name: "OK" }).click();
  await expect(dropdown).toHaveCount(0);

  // The unchecked month leaves the pivot's Month keep-list, and its button shows the filter.
  await expect
    .poll(() =>
      page.evaluate(
        (sheet) => window.__sheetwriteAnalysisGrid?.getPivots(sheet)[0]?.filters?.[0]?.field,
        SUMMARY,
      ),
    )
    .toBe(2);
  await expect(
    page.locator('.sheetwrite-autofilter-button[data-pivot][data-filtered="true"]'),
  ).toHaveCount(1);

  // Alt+Down on Column Labels opens the Region dropdown; Escape closes it.
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill("B1");
  await name_box.press("Enter");
  await page.keyboard.press("Alt+ArrowDown");
  const regions = page.getByRole("dialog", { name: "Filter Region" });
  await expect(regions).toBeVisible();
  await expect(regions.getByRole("button", { name: "Label Filters" })).toBeVisible();
  await expect(regions.getByRole("button", { name: "Value Filters" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(regions).toHaveCount(0);
});
