import type { Page } from "@playwright/test";

import { expect, nextFrames, test } from "./fixtures.js";

// The layout of Excel's Move or Copy dialog, the Keyboard shortcuts panel with
// no command to show, and the AutoFilter value list, on the Vue workbench's
// grid.

const SHEET = "dialogs";

/** A sheet with a header and two items, active and with A1 selected. */
async function open(page: Page) {
  await page.goto("/vue/");
  await page.waitForSelector(".sheetwrite canvas", { state: "attached", timeout: 15_000 });
  await expect
    .poll(() => page.evaluate(() => Boolean(window.__sheetwriteVueWorkbench?.grid)))
    .toBe(true);
  await page.evaluate((sheet) => {
    const grid = window.__sheetwriteVueWorkbench?.grid;
    if (!grid) throw new Error("Vue grid is unavailable");
    grid.addSheet({
      id: sheet,
      name: "Dialogs",
      rowCount: 20,
      columns: [{ key: "item", header: "Item", width: 120, type: "text" }],
    });
    grid.setActiveSheet(sheet);
    grid.applyTransaction({
      patches: ["Item", "apple", "fig"].map((value, row) => ({
        op: "set" as const,
        addr: { sheet, row, col: 0 },
        value: { kind: "literal" as const, value },
      })),
    });
    grid.setSelection({ kind: "cell", addr: { sheet, row: 0, col: 0 } });
  }, SHEET);
  await page.locator(".sw-demo-grid .sheetwrite").focus();
}

test("Move or Copy is a modal dialog whose Before sheet list uses the widget font", async ({
  page,
}) => {
  await open(page);
  await page.locator(".sw-demo-grid .sheetwrite-tab-options-button").click();
  await page.getByRole("menuitem", { name: /^Move or copy/i }).click();
  const dialog = page.getByRole("dialog", { name: "Move or Copy" });
  await expect(dialog).toBeVisible();
  await expect(dialog.locator("select")).toHaveCount(0);
  const list = dialog.getByRole("listbox", { name: "Before sheet:" });
  await expect(list.getByRole("option", { name: "(move to end)" })).toBeVisible();
  await expect(dialog.getByRole("checkbox", { name: "Create a copy" })).toBeVisible();

  // The rows use the dialog's font, not the system list box's.
  const fonts = await dialog.evaluate((element) => {
    const option = element.querySelector('[role="option"]');
    if (!option) throw new Error("no option in the Before sheet list");
    return [getComputedStyle(element).fontFamily, getComputedStyle(option).fontFamily];
  });
  expect(fonts[1]).toBe(fonts[0]);

  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
});

// A drop-down list opens over the panel rather than inside its scroll box,
// and closes when the panel scrolls its field away, as Windows' drop-down
// lists do: https://learn.microsoft.com/en-us/windows/win32/uxguide/ctrl-drop
test("a panel's dropdown lists over the panel and closes when the panel scrolls", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_000, height: 520 });
  await open(page);
  await page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.actions.customSort());
  const body = page.locator(".sheetwrite-panel-body");
  for (let level = 0; level < 4; level += 1) {
    await body.getByRole("button", { name: "Add Level" }).click();
  }
  const field = body.getByRole("combobox", { name: "Sort by" });
  await field.click();
  await expect(field).toHaveAttribute("aria-expanded", "true");
  const list = page.getByRole("listbox");
  await expect(list.getByRole("option").first()).toBeVisible();
  expect(await list.evaluate((element) => element.closest(".sheetwrite-panel-body"))).toBeNull();
  const [field_box, list_box] = await Promise.all([field.boundingBox(), list.boundingBox()]);
  expect(list_box?.y).toBeGreaterThanOrEqual((field_box?.y ?? 0) + (field_box?.height ?? 0));

  await body.evaluate((element) => element.scrollBy(0, 40));
  await expect(list).toHaveCount(0);
  await expect(field).toHaveAttribute("aria-expanded", "false");
});

test("a dialog is centred in the window, whatever the page's scroll bar", async ({ page }) => {
  await open(page);
  await page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.actions.formatCells());
  const dialog = page.getByRole("dialog", { name: "Format Cells" });
  await expect(dialog).toBeVisible();
  const off_centre = await dialog.evaluate((element) => {
    const box = element.getBoundingClientRect();
    return box.left + box.width / 2 - window.innerWidth / 2;
  });
  expect(Math.abs(off_centre)).toBeLessThan(1);
});

test("Format Cells Fill reaches down to the buttons, as tall as the tallest tab", async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.actions.formatCells());
  const dialog = page.getByRole("dialog", { name: "Format Cells" });
  await dialog.getByRole("tab", { name: "Fill" }).click();
  // The Sample takes the height the tallest tab leaves, so no empty band
  // sits between the Fill tab's content and the buttons.
  const band = await dialog.getByRole("tabpanel", { name: "Fill" }).evaluate((panel) => {
    const content = Math.max(
      ...[...panel.querySelectorAll("*")].map((part) => part.getBoundingClientRect().bottom),
    );
    return panel.getBoundingClientRect().bottom - content;
  });
  expect(band).toBeLessThan(1);
});

test("Data Validation spaces the rows of its tabs as Format Cells does", async ({ page }) => {
  await open(page);
  const row_gap = (name: string) =>
    page
      .getByRole("dialog", { name })
      .locator("[role=tabpanel]:not([hidden])")
      .evaluate((panel) => getComputedStyle(panel).rowGap);
  await page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.actions.formatCells());
  const format_cells = await row_gap("Format Cells");
  await page
    .getByRole("dialog", { name: "Format Cells" })
    .getByRole("button", { name: "Cancel" })
    .click();
  await page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.actions.dataValidation());
  expect(await row_gap("Data Validation")).toBe(format_cells);
});

test("Keyboard shortcuts with no matching command shows one line, not an empty table", async ({
  page,
}) => {
  await open(page);
  await page.evaluate(() => {
    const grid = window.__sheetwriteVueWorkbench?.grid;
    if (!grid) throw new Error("Vue grid is unavailable");
    grid.setConfig({ keyboardSettings: true });
    grid.openKeyboardSettings();
  });
  const panel = page.getByRole("dialog", { name: "Keyboard shortcuts" });
  await expect(panel).toBeVisible();
  await panel.getByRole("searchbox", { name: "Search commands or press keys" }).fill("zzqx");

  const empty = panel.getByText("No command matches “zzqx”.");
  await expect(empty).toBeVisible();
  await expect(panel.getByRole("table", { name: "Commands and their keys" })).toBeHidden();
  // The panel keeps its height, and the line sits centred in the table's
  // place under the hint, not at its top over an empty band.
  const off_centre = await panel.evaluate((element) => {
    const hint = element.querySelector(".sheetwrite-keys-hint");
    const line = element.querySelector(".sheetwrite-keys-empty");
    const body = element.querySelector(".sheetwrite-keys");
    if (!hint || !line || !body) throw new Error("no hint, empty line or panel body");
    const words = document.createRange();
    words.selectNodeContents(line);
    const text = words.getBoundingClientRect();
    const free = (hint.getBoundingClientRect().bottom + body.getBoundingClientRect().bottom) / 2;
    return (text.top + text.bottom) / 2 - free;
  });
  expect(Math.abs(off_centre)).toBeLessThan(24);
});

test("Keyboard shortcuts on a phone keeps each column header inside its row @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  await page.evaluate(() => {
    const grid = window.__sheetwriteVueWorkbench?.grid;
    if (!grid) throw new Error("Vue grid is unavailable");
    grid.setConfig({ keyboardSettings: true });
    grid.openKeyboardSettings();
  });
  const panel = page.getByRole("dialog", { name: "Keyboard shortcuts" });
  await expect(panel).toBeVisible();
  // The headers are for screen readers there, but stay within their row.
  // The cells are read inside the dialog's own evaluate: Playwright 1.65's
  // Firefox crashes its content process on `evaluateAll` of a locator chained
  // from this named role locator (#1536).
  const past = await panel.evaluate((dialog) =>
    Array.from(dialog.querySelectorAll("thead th"), (cell) => {
      const row = cell.parentElement;
      if (!row) throw new Error("a header cell outside a row");
      const box = cell.getBoundingClientRect();
      const edge = row.getBoundingClientRect();
      return Math.max(box.right - edge.right, edge.left - box.left, 0);
    }),
  );
  expect(Math.max(...past)).toBeLessThan(0.5);
});

test("the AutoFilter value list is as tall as its rows", async ({ page }) => {
  await open(page);
  const grid = page.locator(".sw-demo-grid .sheetwrite");
  await grid.press("ControlOrMeta+Shift+L");
  await grid.press("Alt+ArrowDown");
  const values = page
    .getByRole("dialog", { name: "Filter Item" })
    .getByRole("listbox", { name: "Values of Item" });
  await expect(values).toBeVisible();
  await nextFrames(page);

  // (Select All), apple and fig: no empty space under the last row.
  const space = await values.evaluate((list) => {
    const spacer = list.querySelector<HTMLElement>(".sheetwrite-autofilter-spacer");
    if (!spacer) throw new Error("no spacer in the value list");
    const style = getComputedStyle(list);
    const padding = Number.parseFloat(style.paddingTop) + Number.parseFloat(style.paddingBottom);
    return list.clientHeight - padding - spacer.offsetHeight;
  });
  expect(Math.abs(space)).toBeLessThan(1);
});
