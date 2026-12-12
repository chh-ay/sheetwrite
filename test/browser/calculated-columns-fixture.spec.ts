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

/**
 * Opens PivotTable Fields from the pivot's first cell. The base fields list
 * Size, ticked, and the base table's other calculated column, Revenue, has
 * its own section, as a related table's columns do.
 */
async function expect_field_list(page: Page, touch = false): Promise<void> {
  await expect_excel_values(page);
  await page.getByRole("tab", { name: "Pivot sheet" }).click();
  const grid = page.locator('[aria-label="Calculated columns grid"]');
  const ribbon = await page.getByRole("region", { name: "Ribbon" }).boundingBox();
  const box = await grid.boundingBox();
  if (box === null || ribbon === null) throw new Error("the grid is not laid out");
  // Cell A2, "big", one row under the column headers below the ribbon.
  const cell = { x: box.x + 80, y: ribbon.y + ribbon.height + 75 };
  if (touch) await page.touchscreen.tap(cell.x, cell.y);
  else await page.mouse.click(cell.x, cell.y);
  const fields = page.getByRole("list", { name: "Fields", exact: true });
  // On a phone the pane stays closed: PivotTable Analyze › Show › Field List opens it.
  if (touch) {
    await page.getByRole("button", { name: "More tabs" }).click();
    await page.getByText("PivotTable Analyze", { exact: true }).last().click();
    const command = page.getByRole("button", { name: "Field List", exact: true });
    if (!(await command.isVisible()))
      await page.getByRole("button", { name: "More groups" }).click();
    await command.locator("visible=true").first().click();
  }
  await expect(fields.getByRole("checkbox", { name: "Size" })).toBeChecked();
  await expect(fields.getByRole("checkbox", { name: "Size" })).toBeInViewport();
  const calculated = page.getByRole("list", { name: "Orders fields" });
  await expect(calculated.getByRole("checkbox", { name: "Revenue" })).not.toBeChecked();
}

test("@portability a model pivot groups by a calculated column as in Excel @fixture", async ({
  page,
}) => {
  await expect_excel_values(page);
});

test("@portability PivotTable Fields lists the calculated columns @fixture", async ({ page }) => {
  await expect_field_list(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("@portability a model pivot groups by a calculated column as in Excel @fixture", async ({
    page,
  }) => {
    await expect_excel_values(page);
  });

  test("@portability PivotTable Fields lists the calculated columns @fixture", async ({ page }) => {
    await expect_field_list(page, true);
  });
});
