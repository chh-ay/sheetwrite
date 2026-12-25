import { expect, test } from "./fixtures.js";
import { downloadShowcaseXlsx } from "./xlsx-parts.js";

test("an in-place sort moves the cells and a view sort does not", async ({ page }) => {
  await page.goto("/showcases/data-tools/#sort");
  const first_order = page.getByTestId("sort-watch-Order in row 1");
  const sort_view = page.getByRole("button", { name: /^Sort the view/ });
  await expect(sort_view).toBeEnabled({ timeout: 30_000 });
  const start_order = (await first_order.textContent()) ?? "";
  expect(start_order).toMatch(/^ORD-/);

  // The view sort reorders what the grid shows, but row 1 still holds the first order.
  await sort_view.click();
  await expect(sort_view).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText("Cells in their original rows")).toBeVisible();
  await expect(first_order).toHaveText(start_order);

  // The in-place sort clears the view sort and moves another order into row 1; the Watch formula follows.
  await page.getByRole("button", { name: /^Sort the cells/ }).click();
  await expect(first_order).not.toHaveText(start_order);
  await expect(page.getByText(/orders on new rows/)).toBeVisible();
  await expect(sort_view).toHaveAttribute("aria-pressed", "false");

  // One undo step puts every order back.
  await page
    .getByRole("region", { name: "Ribbon" })
    .getByRole("button", { name: "Undo", exact: true })
    .click();
  await expect(first_order).toHaveText(start_order);

  // Data › Custom Sort opens Excel's Sort dialog; Add Level adds a Then by level.
  await page.getByRole("button", { name: /^Data › Custom Sort/ }).click();
  const sort = page.getByRole("dialog", { name: "Sort" });
  await expect(sort).toBeVisible();
  const pick = async (label: string, option: string) => {
    await sort.getByRole("combobox", { name: label }).click();
    await page.getByRole("option", { name: option, exact: true }).click();
  };
  await pick("Sort by Column", "Column B");
  await sort.getByRole("button", { name: "Add Level" }).click();
  await pick("Then by Column", "Column C");
  await sort.getByRole("button", { name: "OK", exact: true }).click();
  await expect(sort).toBeHidden();
  // Region, then Rep: ORD-1001 (Americas, Ana Ruiz) stays first, but other orders move.
  await expect(page.getByText(/orders on new rows/)).toBeVisible();
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("Download .xlsx saves a view sort as the sheet's sort state", async ({ page }) => {
    await page.goto("/showcases/data-tools/#sort");
    await page.getByRole("button", { name: "Try it", exact: true }).filter({ visible: true }).tap();
    const sort_view = page.getByRole("button", { name: /^Sort the view/ });
    await expect(sort_view).toBeEnabled({ timeout: 30_000 });
    await sort_view.tap();
    await expect(sort_view).toHaveAttribute("aria-pressed", "true");

    const parts = await downloadShowcaseXlsx(page, "sheetwrite-sort.xlsx");
    const orders = parts.get("xl/worksheets/sheet1.xml");
    // The rows stay in their original order under the sort state: A1 holds the
    // first shared string, ORD-1001.
    expect(orders).toContain('<row r="1"><c r="A1" t="s"><v>0</v></c>');
    expect(parts.get("xl/sharedStrings.xml")).toContain("<si><t>ORD-1001</t></si>");
    expect(orders).toContain(
      '<sortState ref="A1:F40"><sortCondition ref="F1:F40" descending="1"/></sortState>',
    );
  });
});
