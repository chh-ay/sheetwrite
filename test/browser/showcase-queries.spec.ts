import { expect, test } from "./fixtures.js";
import { downloadShowcaseXlsx } from "./xlsx-parts.js";

test("the try-it steps edit a saved query's steps and refresh new orders into the tables", async ({
  page,
}) => {
  await page.goto("/showcases/queries/");
  const orders_counted = page.getByTestId("queries-formula-Orders counted");
  const fetches = page.getByTestId("queries-fetches");
  const count = async () => Number((await orders_counted.textContent())?.replace(/,/g, ""));
  const open = page.getByTestId("queries-open");
  await expect(open).toBeEnabled({ timeout: 30_000 });
  const shipped = await count();
  expect(shipped).toBeGreaterThan(0);

  // Queries & Connections lists the saved queries; the step opens one in its editor.
  await expect(
    page.locator(".sheetwrite-panel-card-title", { hasText: "Large orders" }),
  ).toBeVisible();
  await open.click();
  await expect(page.getByText("Editing Region totals")).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Step" }).first()).toHaveValue(/Shipped/);

  // A changed step is saved at once and applied by the next refresh.
  await page.getByTestId("queries-all-statuses").click();
  await expect(page.getByText("All statuses saved; Refresh all applies it")).toBeVisible();
  expect(await count()).toBe(shipped);
  await page.getByTestId("queries-refresh").click();
  await expect(page.getByTestId("queries-refresh-change")).toHaveText(
    /^Orders counted: [\d,]+ → [\d,]+$/,
  );
  const all_statuses = await count();
  expect(all_statuses).toBeGreaterThan(shipped);

  // New orders reach the workbook only through the refresh the step runs.
  await page.getByTestId("queries-new-orders").click();
  await expect(page.getByTestId("queries-orders-change")).toHaveText(
    /^Large orders: [\d,]+ → [\d,]+$/,
  );
  expect(await count()).toBeGreaterThan(all_statuses);

  // Undo restores the recorded values without another source load.
  const loads = (await fetches.textContent()) ?? "";
  await page.getByRole("button", { name: "Undo", exact: true }).first().click();
  await expect(orders_counted).toHaveText(all_statuses.toLocaleString("en"));
  await expect(fetches).toHaveText(loads);
});

test("Download .xlsx writes the saved queries as Power Query parts", async ({ page }) => {
  await page.goto("/showcases/queries/");
  await expect(page.getByTestId("queries-open")).toBeEnabled({ timeout: 30_000 });

  const parts = await downloadShowcaseXlsx(page, "sheetwrite-queries.xlsx");
  expect(parts.get("customXml/item1.xml")).toContain("<DataMashup");
  const connections = parts.get("xl/connections.xml") ?? "";
  for (const query of ["Region totals", "Large orders"]) {
    expect(connections).toContain(`name="Query - ${query}"`);
  }
  // The sources are the host's, which Excel cannot load; the export says so.
  await expect(page.getByTestId("excel-download-warnings")).toContainText("source-locator");
});
