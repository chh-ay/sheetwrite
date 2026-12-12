import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";
import { downloadShowcaseXlsx } from "./xlsx-parts.js";

test("a slicer filters the dashboard and each change is one undo step", async ({ page }) => {
  await page.goto("/showcases/analysis/#dashboards");
  const controls = page.getByRole("group", { name: "Try it" });
  const item = (id: string) => page.getByTestId(`dashboard-item-${id}`);
  // The Revenue KPI card's value, as the dashboard draws it.
  const revenue_card = page
    .getByTestId("dashboard-grid")
    .locator(".sheetwrite-dashboard-kpi")
    .filter({ hasText: /^\$/ })
    .first();
  await expect(revenue_card).toHaveText(/^\$[\d,]+$/, { timeout: 30_000 });
  const all_regions = (await revenue_card.textContent()) ?? "";

  // The slicer narrows the KPI card it filters; undo brings every region back.
  await controls.getByRole("button", { name: /in the Region slicer/ }).click();
  await expect(page.getByTestId("dashboard-region-selection")).toHaveText("Americas");
  await expect(revenue_card).not.toHaveText(all_regions);
  await controls.getByRole("button", { name: "Undo" }).click();
  await expect(page.getByTestId("dashboard-region-selection")).toHaveText("Every region");
  await expect(revenue_card).toHaveText(all_regions);

  await controls.getByRole("button", { name: "Swap the chart and the pivot" }).click();
  await expect(item("channel-pivot")).toHaveText(/^col 1, row 4/);
  await expect(item("region-chart")).toHaveText(/^col 7, row 4/);
  await controls.getByRole("button", { name: "Add a product pivot" }).click();
  await expect(item("product-pivot")).toBeVisible();
  await controls.getByRole("button", { name: "Undo" }).click();
  await expect(item("product-pivot")).toHaveCount(0);
});

test("Insert › PivotTable adds a pivot beside the dashboard's pivots", async ({ page }) => {
  await page.goto("/showcases/analysis/#dashboards");
  await expect(page.getByTestId("dashboard-item-channel-pivot")).toBeVisible({ timeout: 30_000 });
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Insert" }).click();
  await ribbon.getByRole("button", { name: "PivotTable", exact: true }).click();

  const dialog = page.getByRole("dialog", { name: "PivotTable" });
  await expect(dialog.getByRole("combobox", { name: "Choose the table to analyze" })).toBeVisible();
  await dialog.getByRole("button", { name: "OK" }).click();
  await expect(page.locator(".sheetwrite-panel-title")).toHaveText("PivotTable Fields");
  await expect(dialog).toBeHidden();
});

const PHONE = { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true } as const;

/** Each slicer value chip's rectangle against the parts of its item that clip it. */
function slicer_chips(page: Page) {
  return page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>(".sheetwrite-dashboard-slicer-value")].map(
      (chip) => {
        const item = chip.closest(".sheetwrite-dashboard-item")!.getBoundingClientRect();
        const body = chip.closest(".sheetwrite-dashboard-item-body")!.getBoundingClientRect();
        const box = chip.getBoundingClientRect();
        const bottom = Math.min(item.bottom, body.bottom);
        const visible = box.top >= body.top - 0.5 && box.bottom <= bottom + 0.5;
        return { value: chip.textContent, visible: visible && box.right <= item.right + 0.5 };
      },
    ),
  );
}

async function expect_every_chip_visible(page: Page): Promise<void> {
  await expect(page.locator(".sheetwrite-dashboard-slicer-value").first()).toBeVisible({
    timeout: 30_000,
  });
  const chips = await slicer_chips(page);
  expect(chips.length).toBeGreaterThan(0);
  expect(chips.filter((chip) => !chip.visible)).toEqual([]);
}

test("every slicer value shows in a slicer 300 px wide", async ({ page }) => {
  await page.goto("/showcases/analysis/#dashboards");
  const grid = page.getByTestId("dashboard-grid").locator(".sheetwrite-dashboard-grid");
  await expect(grid).toBeVisible({ timeout: 30_000 });
  // Narrow the grid so a slicer three columns wide is 300 px.
  await grid.evaluate((element) => {
    const gap = Number.parseFloat(getComputedStyle(element).columnGap) || 0;
    element.style.width = `${(300 - 2 * gap) * 4 + 11 * gap}px`;
  });
  await expect
    .poll(() =>
      page
        .locator(".sheetwrite-dashboard-item:has(.sheetwrite-dashboard-slicer)")
        .first()
        .evaluate((item) => Math.round(item.getBoundingClientRect().width)),
    )
    .toBe(300);
  await expect_every_chip_visible(page);
  // The values continue on Clear's line rather than starting a line under it.
  const slicer = page
    .locator(".sheetwrite-dashboard-item-body:has(> .sheetwrite-dashboard-slicer)")
    .first();
  const middle = (selector: string) =>
    slicer
      .locator(selector)
      .first()
      .evaluate((element) => {
        const box = element.getBoundingClientRect();
        return box.top + box.height / 2;
      });
  expect(await middle(".sheetwrite-dashboard-slicer-value")).toBeCloseTo(
    await middle(".sheetwrite-dashboard-slicer-clear"),
    0,
  );
});

test.describe("on a phone", () => {
  test.use(PHONE);

  test("the cards stack in one column inside the screen, and every slicer value shows", async ({
    page,
  }) => {
    await page.goto("/showcases/analysis/#dashboards");
    await expect_every_chip_visible(page);

    // No sideways scroll: each card spans the dashboard's width, in reading order.
    const layout = await page.locator(".sheetwrite-dashboard").evaluate((view) => ({
      overflow: view.scrollWidth - view.clientWidth,
      view: view.getBoundingClientRect().toJSON(),
      cards: [...view.querySelectorAll(".sheetwrite-dashboard-item")].map((card) =>
        card.getBoundingClientRect().toJSON(),
      ),
    }));
    expect(layout.overflow).toBeLessThanOrEqual(0);
    const lefts = new Set(layout.cards.map((card) => Math.round(card.left)));
    expect(lefts.size).toBe(1);
    for (const card of layout.cards) expect(card.right).toBeLessThanOrEqual(layout.view.right);
    const tops = layout.cards.map((card) => card.top);
    expect(tops).toEqual([...tops].sort((a, b) => a - b));
  });
});

test("Download .xlsx writes the dashboard as static values and a chart", async ({ page }) => {
  await page.goto("/showcases/analysis/#dashboards");
  await expect(page.getByTestId("dashboard-grid")).toBeVisible({ timeout: 30_000 });

  const parts = await downloadShowcaseXlsx(page, "sheetwrite-dashboard.xlsx");
  const names = [...parts.keys()];
  expect(names.some((name) => name.startsWith("xl/charts/"))).toBe(true);
  expect(names.some((name) => /slicer|pivot/i.test(name))).toBe(false);
  await expect(page.getByTestId("excel-download-warnings")).toContainText(
    "they are interactive only in Sheetwrite",
  );
});

test("the Items fact waits for the dashboard instead of showing 0", async ({ page, request }) => {
  // Before the island loads, the server-rendered page shows "…", never "0".
  const html = await (await request.get("/showcases/analysis/")).text();
  expect(html).not.toMatch(/>0 items</);
  await page.goto("/showcases/analysis/#dashboards");
  await expect(page.getByText(/^\d+ items$/)).toBeVisible({ timeout: 30_000 });
});
