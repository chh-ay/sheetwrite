import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

/** Region is a semantic combobox: open it, then pick the option. */
async function pick_region(page: Page, region: string) {
  await page.getByRole("combobox", { name: "Region" }).click();
  await page.getByRole("option", { name: region }).click();
}

/** Assert the newest event-log line's tone and the API it names, not its wording. */
async function expect_latest_event(page: Page, tone: string, api: string) {
  const latest = page.getByTestId("data-events").locator("li").first();
  await expect(latest).toHaveAttribute("data-tone", tone);
  await expect(latest.locator("code")).toHaveText(api);
}

/** Assert the probe outcome and stored value without coupling to display wording. */
async function expect_probe(page: Page, key: string, outcome: string, stored: string) {
  const probe = page.getByTestId(`data-probe-${key}`);
  await expect(probe).toHaveAttribute("data-outcome", outcome);
  await expect(probe).toHaveAttribute("data-stored", stored);
}

test("dispatch controls compose a view and report real policy outcomes", async ({ page }) => {
  await page.goto("/showcases/data-tools/");
  await expect(page.getByRole("button", { name: "Clear view", exact: true })).toBeEnabled();
  await expect(page.getByTestId("data-visible")).toHaveText("4,800 / 4,800 rows visible");
  await pick_region(page, "EMEA");
  await page.getByLabel("Customer").fill("Northstar");
  await expect(page.getByTestId("data-visible")).toHaveText("640 / 4,800 rows visible");
  await expect_latest_event(page, "info", "setColumnFilter");
  await page.getByRole("button", { name: "Clear view", exact: true }).click();
  await expect(page.getByTestId("data-visible")).toHaveText("4,800 / 4,800 rows visible");
  await expect(page.getByRole("combobox", { name: "Region" })).toHaveText("All regions");
  // A rejected and a host-authorized write: this test owns each probe's outcome.
  await page.getByRole("button", { name: "Try units −5" }).click();
  await expect_probe(page, "units", "rejected", "1");
  await expect_latest_event(page, "reject", "applyTransaction");
  await page.getByRole("button", { name: "Manager", exact: true }).click();
  await expect(page.getByRole("button", { name: "Manager", exact: true })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await expect_latest_event(page, "info", "Host role state");
  await page.getByRole("button", { name: "Try a new order ID" }).click();
  await expect_probe(page, "order", "saved", "MANAGER-REVIEW");
  // An Information rule keeps the value and says so.
  await page.getByRole("button", { name: "Try status Lost" }).click();
  await expect_probe(page, "status", "informed", "Lost");
});

/** Select a cell from the keyboard: zero-based `row` and `col` from A1. */
async function go_to(page: Page, row: number, col: number) {
  const grid = page.getByTestId("data-grid");
  await grid.focus();
  await page.keyboard.press("Control+Home");
  await page.keyboard.press("ArrowUp");
  for (let step = 0; step < row; step += 1) await page.keyboard.press("ArrowDown");
  for (let step = 0; step < col; step += 1) await page.keyboard.press("ArrowRight");
  await expect(grid).toHaveAttribute("aria-activedescendant", new RegExp(`-${row}-${col}$`));
}

test("Excel's AutoFilter, Data Validation and Warning alert work in the dispatch grid", async ({
  page,
}) => {
  await page.goto("/showcases/data-tools/");
  await expect(page.getByTestId("data-visible")).toHaveText("4,800 / 4,800 rows visible");
  const grid = page.getByTestId("data-grid");
  const ribbon = grid.getByRole("region", { name: "Ribbon" });
  // Data › Data Validation on Units (E2) shows the rule the page installed.
  await go_to(page, 1, 4);
  await ribbon.getByRole("tab", { name: "Data", exact: true }).click();
  await ribbon.getByRole("button", { name: "Data Validation" }).click();
  const dialog = page.getByRole("dialog", { name: "Data Validation" });
  await expect(dialog.getByRole("combobox", { name: "Allow" })).toHaveText("Whole number");
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  // Freight above $200 (F2) asks Excel's Warning question; Yes keeps the value.
  await go_to(page, 1, 5);
  await page.keyboard.type("350");
  await page.keyboard.press("Enter");
  const warning = page.getByRole("alertdialog", { name: "Data Validation" });
  await expect(warning).toContainText("Freight above $200 needs review.Continue?");
  await warning.getByRole("button", { name: "Yes" }).click();
  await expect(warning).toHaveCount(0);
  // A status off the list (D2) shows Excel's Information alert; OK keeps the value.
  await go_to(page, 1, 3);
  await page.keyboard.type("Lost");
  await page.keyboard.press("Enter");
  const note = page.getByRole("alertdialog", { name: "Data Validation" });
  await expect(note).toContainText("Statuses are Open, Packing, Shipped and Held.");
  await expect(note.getByRole("button", { name: "Yes" })).toHaveCount(0);
  await note.getByRole("button", { name: "OK" }).click();
  await expect(note).toHaveCount(0);
  // Row 1 is Excel's AutoFilter header: a region filter counts only orders below it.
  await pick_region(page, "EMEA");
  await expect(page.getByTestId("data-visible")).toHaveText("1,600 / 4,800 rows visible");
});
