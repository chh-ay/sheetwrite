import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/** The sums of the Sales rows by customer region, as the stored rows hold them. */
const REGION_TOTALS = ["East|215", "North|270", "South|125", "West|205", "Grand Total|815"];

/**
 * Opens the fixture: Sales' rows come from the kept model part, read by the
 * XLSX add-on's worker, and the model pivot on Report sums them.
 */
async function open_fixture(page: Page): Promise<string[]> {
  const workers: string[] = [];
  page.on("worker", (worker) => workers.push(worker.url()));
  await page.goto("/test/stored-tables/");
  await expect(page.locator("#stored-tables-status")).toHaveAttribute("data-status", "ready", {
    timeout: 30_000,
  });
  return workers;
}

test("a table only Excel's model holds loads in its own worker and a model pivot sums its rows @fixture", async ({
  page,
}) => {
  const workers = await open_fixture(page);
  const cells = (await page.locator("#stored-tables-cells").textContent()) ?? "";
  expect(cells.split("\n").slice(1)).toEqual(REGION_TOTALS);
  expect(workers.some((url) => url.includes("stored-table-worker"))).toBe(true);
});

test("the Data Model panel and PivotTable Fields list the stored table read-only with its rows @fixture", async ({
  page,
}) => {
  await open_fixture(page);
  await page.getByRole("tab", { name: "Data", exact: true }).click();
  await page.getByRole("button", { name: "Data Model", exact: true }).click();
  const tables = page.getByRole("list", { name: "Tables" });
  const sales = tables.getByRole("listitem").filter({ hasText: "Sales" });
  await expect(sales).toContainText(/read-only/iu);
  await expect(sales).toContainText("8 rows");

  const grid = page.locator('[aria-label="Stored tables grid"]');
  const ribbon = await page.getByRole("region", { name: "Ribbon" }).boundingBox();
  const box = await grid.boundingBox();
  if (box === null || ribbon === null) throw new Error("the grid is not laid out");
  // Cell A2, one row under the column headers below the ribbon: the pivot's first item.
  await page.mouse.click(box.x + 80, ribbon.y + ribbon.height + 75);
  const mark = page.getByRole("list", { name: "Sales table" });
  await expect(mark).toContainText(/read-only/iu);
  await expect(mark).toContainText("8 rows");
});
