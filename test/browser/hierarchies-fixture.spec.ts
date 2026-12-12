import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/**
 * The months and the grand total of the fixture's pivot over the levels of
 * `Sales[Period]`: what Excel 16.0.20625 showed in its PivotTable over the
 * same hierarchy, written by Sheetwrite, with every level expanded.
 */
const EXCEL_LEAVES = ["Feb|20", "Jan|10", "Apr|5", "Jan|7", "Aug|4", "Jul|3", "Grand Total|49"];
const MONTHS = /^(?:Jan|Feb|Apr|Jul|Aug|Grand Total)\|/u;

/** The same WASM engine groups by the hierarchy's levels in every browser and layout. */
async function expect_excel_values(page: Page): Promise<void> {
  await page.goto("/test/hierarchies/");
  await expect(page.locator("#hierarchies-status")).toHaveAttribute("data-status", "ready", {
    timeout: 30_000,
  });
  const cells = (await page.locator("#hierarchies-cells").textContent()) ?? "";
  expect(cells.split("\n").filter((row) => MONTHS.exec(row) !== null)).toEqual(EXCEL_LEAVES);
}

/**
 * Opens PivotTable Fields from the pivot's first cell: the hierarchy shows
 * ticked, as its levels are the pivot's rows in order.
 */
async function expect_field_list(page: Page, touch = false): Promise<void> {
  await expect_excel_values(page);
  await page.getByRole("tab", { name: "Pivot sheet" }).click();
  const grid = page.locator('[aria-label="Hierarchies grid"]');
  const ribbon = await page.getByRole("region", { name: "Ribbon" }).boundingBox();
  const box = await grid.boundingBox();
  if (box === null || ribbon === null) throw new Error("the grid is not laid out");
  // Cell A2, one row under the column headers below the ribbon.
  const cell = { x: box.x + 80, y: ribbon.y + ribbon.height + 75 };
  if (touch) await page.touchscreen.tap(cell.x, cell.y);
  else await page.mouse.click(cell.x, cell.y);
  // On a phone the pane stays closed: PivotTable Analyze › Show › Field List opens it.
  if (touch) {
    await page.getByRole("button", { name: "More tabs" }).click();
    await page.getByText("PivotTable Analyze", { exact: true }).last().click();
    const command = page.getByRole("button", { name: "Field List", exact: true });
    if (!(await command.isVisible()))
      await page.getByRole("button", { name: "More groups" }).click();
    await command.locator("visible=true").first().click();
  }
  const hierarchies = page.getByRole("list", { name: "Hierarchies" });
  await expect(hierarchies.getByRole("checkbox", { name: "Period" })).toBeChecked();
}

/**
 * Opens Data › Measures › Hierarchies and edits `Sales[Period]`: each level
 * row centres its name on its Move Up, Move Down and Remove icon buttons, as
 * the Name Manager's rows centre theirs.
 */
async function expect_level_rows(page: Page, touch = false): Promise<void> {
  await expect_excel_values(page);
  if (touch) {
    await page.getByRole("button", { name: "More tabs" }).click();
    await page.getByText("Data", { exact: true }).last().click();
  } else await page.getByRole("tab", { name: "Data", exact: true }).click();
  const arrow = page.getByRole("button", { name: "Measures options" }).locator("visible=true");
  // On a phone the Data tab's groups are buttons under More groups.
  if (touch) {
    await page.getByRole("button", { name: "More groups" }).click();
    await page.getByRole("button", { name: "Data Tools", exact: true }).click();
  }
  await arrow.first().click();
  await page.getByRole("menuitem", { name: /Hierarchies/u }).click();
  await page.getByRole("button", { name: "Edit Sales › Period" }).click();
  const levels = page.getByRole("list", { name: "Levels" });
  for (const level of ["Year", "Quarter", "Month"]) {
    const name = await levels.getByText(level, { exact: true }).boundingBox();
    const icons = ["up", "down"].map((way) =>
      levels.getByRole("button", { name: `Move ${level} ${way}` }),
    );
    icons.push(levels.getByRole("button", { name: `Remove level ${level}` }));
    for (const icon of icons) {
      const box = await icon.boundingBox();
      if (name === null || box === null) throw new Error(`the ${level} row is not laid out`);
      expect(Math.abs(name.y + name.height / 2 - (box.y + box.height / 2))).toBeLessThan(1.5);
    }
  }
  await expect(levels.getByRole("button", { name: "Move Year up" })).toBeDisabled();
  await expect(levels.getByRole("button", { name: "Move Month down" })).toBeDisabled();
}

test("@portability a model pivot over a hierarchy's levels shows Excel's values @fixture", async ({
  page,
}) => {
  await expect_excel_values(page);
});

test("@portability the Hierarchies panel's level rows centre each name on its buttons @fixture", async ({
  page,
}) => {
  await expect_level_rows(page);
});

test("@portability PivotTable Fields lists the hierarchy @fixture", async ({ page }) => {
  await expect_field_list(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("@portability a model pivot over a hierarchy's levels shows Excel's values @fixture", async ({
    page,
  }) => {
    await expect_excel_values(page);
  });

  test("@portability PivotTable Fields lists the hierarchy @fixture", async ({ page }) => {
    await expect_field_list(page, true);
  });

  test("@portability the Hierarchies panel's level rows centre each name on its buttons @fixture", async ({
    page,
  }) => {
    await expect_level_rows(page, true);
  });
});
