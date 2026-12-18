import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";
import { downloadShowcaseXlsx } from "./xlsx-parts.js";

// The charts showcase: one chart over live cells, switched between Excel's
// chart types, given chart elements, edited through its cells, and saved to
// .xlsx and opened again in the same grid.

/** The chart on the sheet: a group named by its title and its kind. */
function chart(page: Page) {
  return page.getByTestId("charts-grid").getByRole("group", { name: /^Sales by region, / });
}

async function open_charts(page: Page): Promise<void> {
  await page.goto("/showcases/charts/");
  await expect(page.getByTestId("charts-edit-button")).toBeEnabled({ timeout: 30_000 });
  await expect(chart(page)).toBeVisible();
}

async function pick(page: Page, label: "Chart type" | "Legend", option: string): Promise<void> {
  await page.getByRole("combobox", { name: label }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
}

test("an edited cell redraws the chart's data labels", async ({ page }) => {
  await open_charts(page);
  const labels = page.getByTestId("charts-labels");
  await labels.click();
  await expect(labels).toHaveAttribute("aria-pressed", "true");
  await expect(chart(page).locator("svg text", { hasText: /^\$126$/ })).toHaveCount(1);

  await page.getByTestId("charts-edit-button").click();
  await expect(page.getByTestId("charts-edit")).toHaveText("B7: 126 → 171; the chart redrew");
  await expect(chart(page).locator("svg text", { hasText: /^\$171$/ })).toHaveCount(1);
  await expect(chart(page).locator("svg text", { hasText: /^\$126$/ })).toHaveCount(0);
});

test("each chart type draws, and a radar takes no data table", async ({ page }) => {
  await open_charts(page);
  await expect(chart(page)).toHaveAccessibleName("Sales by region, column chart");
  await pick(page, "Chart type", "Stacked area");
  await expect(chart(page)).toHaveAccessibleName("Sales by region, area chart");
  await page.getByTestId("charts-table").click();
  await expect(page.getByTestId("charts-table")).toHaveAttribute("aria-pressed", "true");

  await pick(page, "Chart type", "Filled radar");
  await expect(chart(page)).toHaveAccessibleName("Sales by region, radar chart");
  await expect(page.getByTestId("charts-table")).toBeDisabled();
  await expect(page.getByTestId("charts-table")).toHaveAttribute("aria-pressed", "false");
  await expect(page.getByTestId("charts-axis")).toBeDisabled();
});

test("Save as .xlsx and open it again brings the chart back with its elements @portability", async ({
  page,
}) => {
  await open_charts(page);
  await page.getByTestId("charts-labels").click();
  await page.getByTestId("charts-table").click();
  await page.getByTestId("charts-axis").click();
  await pick(page, "Legend", "Top");
  await page.getByTestId("charts-round-trip-button").click();
  await expect(page.getByTestId("charts-round-trip")).toHaveText(
    /^Opened again from [\d.]+ KB: the chart came back as it was saved$/,
    { timeout: 20_000 },
  );
  // The opened workbook takes the next steps too.
  await pick(page, "Chart type", "100% stacked");
  await expect(chart(page)).toHaveAccessibleName("Sales by region, column chart");
});

test("a chart type picked while the chart saves and opens again applies after it", async ({
  page,
}) => {
  await open_charts(page);
  // Hold the code the round trip loads on first use, so the pick lands while it runs.
  const release = Promise.withResolvers<void>();
  let held = 0;
  await page.route(/\.js(?:\?|$)/u, async (route) => {
    held += 1;
    await release.promise;
    await route.continue();
  });
  await page.getByTestId("charts-round-trip-button").click();
  await expect.poll(() => held).toBeGreaterThan(0);
  await pick(page, "Chart type", "Stacked area");
  release.resolve();
  await expect(page.getByTestId("charts-round-trip")).toHaveText(/^Opened again/u, {
    timeout: 20_000,
  });
  await expect(chart(page)).toHaveAccessibleName("Sales by region, area chart");
});

test("Download .xlsx writes the chart as an Excel chart part", async ({ page }) => {
  await open_charts(page);
  await pick(page, "Chart type", "Filled radar");
  const parts = await downloadShowcaseXlsx(page, "sheetwrite-charts.xlsx");
  const chart_parts = [...parts.keys()].filter((name) =>
    /^xl\/charts\/(?:sheetwrite-)?chart[\d-]+\.xml$/u.test(name),
  );
  expect(chart_parts, [...parts.keys()].join(", ")).toHaveLength(1);
  expect(parts.get(chart_parts[0] ?? "")).toContain('<c:radarStyle val="filled"/>');
  await expect(page.getByTestId("excel-download-warnings")).toHaveCount(0);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("the chart sits under the table, inside the grid's width", async ({ page }) => {
    await open_charts(page);
    const grid = await page.getByTestId("charts-grid").boundingBox();
    const drawn = await chart(page).boundingBox();
    expect(grid).not.toBeNull();
    expect(drawn).not.toBeNull();
    if (grid === null || drawn === null) return;
    expect(drawn.x).toBeGreaterThanOrEqual(grid.x);
    expect(drawn.x + drawn.width).toBeLessThanOrEqual(grid.x + grid.width);
  });
});
