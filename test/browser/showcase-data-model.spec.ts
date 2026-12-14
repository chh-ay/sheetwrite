import type { Page } from "@playwright/test";

import { expect, gridCellTexts, test } from "./fixtures.js";
import { downloadShowcaseXlsx } from "./xlsx-parts.js";

test("the model pivot regroups by related fields and reports broken keys", async ({ page }) => {
  await page.goto("/showcases/data-model/");
  const products = page.getByTestId("model-relationship-orders-products");
  const revenue = page.getByTestId("model-read-Revenue");
  await expect(products.getByText("Keys match")).toBeVisible({ timeout: 30_000 });
  const total = (await revenue.textContent()) ?? "";
  expect(total).toMatch(/^\$[\d,]+$/);
  // The grid shows what the store holds: the pivot's rows and the reads'
  // values, not the cells it drew before the pivot family arrived.
  await expect
    .poll(() => gridCellTexts(page), { timeout: 10_000 })
    .toEqual(expect.arrayContaining(["Hardware", "Grand Total", total]));
  expect(await gridCellTexts(page)).not.toContain("Loading");

  // Grouping by a column of another related table keeps the grand total.
  await page.getByRole("radio", { name: "Manager" }).click();
  await expect(page.getByRole("radio", { name: "Manager" })).toBeChecked();
  await expect(revenue).toHaveText(total);

  // A repeated lookup key is reported, and the pivot cannot read the totals.
  await page.getByRole("radio", { name: "Category" }).click();
  await page.getByRole("button", { name: "Repeat a product ID" }).click();
  await expect(products.getByText("A lookup key repeats")).toBeVisible();
  await expect(revenue).not.toHaveText(total);
  await page.getByRole("group", { name: "Try it" }).getByRole("button", { name: "Undo" }).click();
  await expect(products.getByText("Keys match")).toBeVisible();
  await expect(revenue).toHaveText(total);

  // An order whose product is in no row of Products is counted as unmatched.
  await page.getByRole("button", { name: /Order product/ }).click();
  await expect(products.getByText("1 order without a match")).toBeVisible();
});

test("a DAX measure added with CALCULATE and ALL gives each group its share, and Undo removes it", async ({
  page,
}) => {
  await page.goto("/showcases/data-model/");
  const add = page.getByTestId("model-add-measure");
  await expect(add).toBeEnabled({ timeout: 30_000 });
  await add.click();
  await expect(add).toBeDisabled();
  await expect(
    page.getByText("The pivot has a Share of revenue column; the total is 100%"),
  ).toBeVisible();
  await expect
    .poll(() => gridCellTexts(page), { timeout: 10_000 })
    .toEqual(expect.arrayContaining(["Share of revenue", "100.0%"]));

  await page.getByRole("group", { name: "Try it" }).getByRole("button", { name: "Undo" }).click();
  await expect(add).toBeEnabled();
  await expect.poll(() => gridCellTexts(page)).not.toContain("Share of revenue");

  // Grouping by another table keeps the measure's column.
  await add.click();
  await page.getByRole("radio", { name: "Region" }).click();
  await expect(page.getByRole("radio", { name: "Region" })).toBeChecked();
  await expect
    .poll(() => gridCellTexts(page))
    .toEqual(expect.arrayContaining(["EMEA", "Share of revenue", "100.0%"]));
});

test("the step opens the ribbon's Data Model panel with both relationships", async ({ page }) => {
  await page.goto("/showcases/data-model/");
  const open = page.getByRole("button", { name: "Open Data › Relationships" });
  await expect(open).toBeEnabled({ timeout: 30_000 });
  await open.click();
  const panel = page.getByRole("complementary", { name: "Data Model" });
  await expect(
    panel.getByRole("list", { name: "Relationships" }).getByRole("listitem"),
  ).toHaveCount(2);
});

test("the old Data model tab's address opens the Data Model page", async ({ page }) => {
  await page.goto("/showcases/analysis/#data-model");
  await expect(page).toHaveURL(/\/showcases\/data-model\/$/u);
});

const MONEY = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});

/**
 * The DAX measure `DIVIDE(SUM(Orders[Amount]), COUNTROWS(Orders))` in the
 * pivot's grand total equals the total revenue over the order count that the
 * GETPIVOTDATA reads show: the same WASM engine computes it in every browser.
 */
async function expect_average_order(page: Page): Promise<void> {
  await page.goto("/showcases/data-model/");
  const revenue = page.getByTestId("model-read-Revenue");
  await expect(revenue).toHaveText(/^\$[\d,]+$/, { timeout: 30_000 });
  const total = Number(((await revenue.textContent()) ?? "").replaceAll(/[$,]/gu, ""));
  const orders = Number(
    ((await page.getByTestId("model-read-Orders").textContent()) ?? "").replaceAll(",", ""),
  );
  await expect
    .poll(() => gridCellTexts(page), { timeout: 10_000 })
    .toContain(MONEY.format(Math.round(total / orders)));
}

test("@portability a DAX measure computes in the model pivot", async ({ page }) => {
  await expect_average_order(page);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("the formula bar shows the opening GETPIVOTDATA read whole", async ({ page }) => {
    await page.goto("/showcases/data-model/");
    const formula_bar = page.getByRole("textbox", { name: "Formula bar" });
    await expect(formula_bar).toHaveValue(/^=GETPIVOTDATA\(/, { timeout: 30_000 });
    const hidden_width = await formula_bar.evaluate(
      (field) => field.scrollWidth - field.clientWidth,
    );
    expect(hidden_width).toBeLessThanOrEqual(0);
  });

  test("@portability a DAX measure computes in the model pivot", async ({ page }) => {
    await expect_average_order(page);
  });
});

test("Download .xlsx writes Excel's data model, and the model pivot as a PivotTable over it", async ({
  page,
}) => {
  await page.goto("/showcases/data-model/");
  await expect(
    page.getByTestId("model-relationship-orders-products").getByText("Keys match"),
  ).toBeVisible({ timeout: 30_000 });

  const parts = await downloadShowcaseXlsx(page, "sheetwrite-data-model.xlsx");
  const names = [...parts.keys()];
  expect(names.filter((name) => name.startsWith("xl/tables/"))).toHaveLength(3);
  expect(names).toEqual(expect.arrayContaining(["xl/model/item.data", "xl/connections.xml"]));
  expect(names).toEqual(
    expect.arrayContaining([
      "xl/pivotTables/pivotTable1.xml",
      "xl/pivotCache/pivotCacheDefinition1.xml",
    ]),
  );
  await expect(page.getByTestId("excel-download-warnings")).toHaveCount(0);
});
