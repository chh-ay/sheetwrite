import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
  }
}

// Excel's KeyTips: pressing and releasing Alt (Option on a Mac, as Excel for
// Mac offers) badges the ribbon tabs with their letters; a tab's letter badges
// its commands, and a command's letter runs it or opens its menu. Esc steps
// back one level, and a click anywhere dismisses them.

const badge = (page: Page, letters: string) =>
  page.locator(".sheetwrite-key-tip:visible", { hasText: new RegExp(`^${letters}$`) });

test("Alt, H, B opens Borders; Esc steps back; a click dismisses", async ({ page }) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await page.locator(".sheetwrite").first().focus();

  // An existing Alt shortcut is not a KeyTips press.
  await page.keyboard.press("Alt+ArrowDown");
  await page.keyboard.press("Escape");
  await expect(page.locator(".sheetwrite-key-tip")).toHaveCount(0);

  await page.keyboard.press("Alt");
  for (const letter of ["H", "N", "M", "A", "R", "W"])
    await expect(badge(page, letter)).toBeVisible();

  // Insert's letter selects Insert; Esc returns to the tab letters.
  await page.keyboard.press("n");
  await expect(page.getByRole("tab", { name: "Insert" })).toHaveAttribute("aria-selected", "true");
  await expect(badge(page, "N")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(badge(page, "H")).toBeVisible();

  await page.keyboard.press("h");
  await expect(page.getByRole("tab", { name: "Home" })).toHaveAttribute("aria-selected", "true");
  await expect(badge(page, "B")).toBeVisible();
  await expect(badge(page, "O")).toBeVisible();

  await page.keyboard.press("b");
  const borders = page.getByRole("menu", { name: "Borders" });
  await expect(borders).toBeVisible();

  // Esc closes the menu and shows Home's command letters again.
  await page.keyboard.press("Escape");
  await expect(borders).toHaveCount(0);
  await expect(badge(page, "B")).toBeVisible();

  await page.keyboard.press("o");
  await expect(page.getByRole("menu", { name: "Format" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(badge(page, "H")).toBeVisible();

  // A click anywhere dismisses them.
  await page
    .locator(".sheetwrite")
    .first()
    .click({ position: { x: 300, y: 300 } });
  await expect(page.locator(".sheetwrite-key-tip")).toHaveCount(0);
});

test("in a narrow window a collapsed group has a KeyTip that opens it: Alt, H, ZF, B", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/showcases/spreadsheet/");
  await page.locator(".sheetwrite").first().focus();
  const font = page.locator('.sheetwrite-ribbon-group[aria-label="Font"]');
  await expect(font).toHaveAttribute("data-size", "collapsed");

  await page.keyboard.press("Alt");
  await page.keyboard.press("h");
  // The collapsed groups' buttons carry the letters; their commands are hidden.
  await expect(badge(page, "ZF")).toBeVisible();
  // Verified in Excel 16.0.20625: Clipboard is ZL, not its first letter.
  await expect(badge(page, "ZL")).toBeVisible();
  await expect(badge(page, "B")).toHaveCount(0);

  await page.keyboard.press("z");
  await page.keyboard.press("f");
  const group = page.locator(".sheetwrite-ribbon-group-popup");
  await expect(font.locator(".sheetwrite-ribbon-group-button")).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  await expect(badge(page, "B")).toBeVisible();

  await page.keyboard.press("b");
  const borders = page.getByRole("menu", { name: "Borders" });
  await expect(borders).toBeVisible();
  // Esc steps back one level: to the open group and its letters.
  await page.keyboard.press("Escape");
  await expect(borders).toHaveCount(0);
  await expect(group).toBeVisible();
  await expect(badge(page, "B")).toBeVisible();
});

test("a two-key KeyTip runs its command: Alt, H, A, C centers the cell", async ({ page }) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await expect
    .poll(() => page.evaluate(() => Boolean(window.__sheetwriteSpreadsheetGrid)))
    .toBe(true);
  // An empty cell past the sample data, so it starts unaligned.
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("the spreadsheet grid is unavailable");
    grid.setSelection({ kind: "cell", addr: { sheet: grid.getActiveSheet(), row: 30, col: 12 } });
  });
  await page.locator(".sheetwrite").first().focus();
  const center = page.locator('.sheetwrite-ribbon [data-command="alignCenter"]');
  await expect(center).toHaveAttribute("aria-pressed", "false");

  await page.keyboard.press("Alt");
  await page.keyboard.press("h");
  await page.keyboard.press("a");
  // The prefix leaves only the Alignment letters that start with it.
  await expect(badge(page, "AC")).toBeVisible();
  await expect(badge(page, "B")).toHaveCount(0);
  await page.keyboard.press("c");
  await expect(center).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator(".sheetwrite-key-tip")).toHaveCount(0);
  // The command ran from the keyboard, so focus goes back to the grid.
  const in_ribbon = await page.evaluate(
    () => document.activeElement?.closest(".sheetwrite-ribbon") !== null,
  );
  expect(in_ribbon).toBe(false);
});
