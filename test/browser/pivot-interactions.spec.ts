import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

// Excel's PivotTable interactions on the Analysis showcase's pivot, driven
// with a real pointer: a double-click's Show Details, the right-click
// PivotTable menu and Generate GetPivotData while pointing, which the unit
// tests cannot reach through the grid's hit-testing and editor.

declare global {
  interface Window {
    __sheetwriteAnalysisGrid?: Grid;
  }
}

const SUMMARY = "summary";

/**
 * The page point over cell `row`, `col` of the Summary sheet, found through the grid's own hit-test.
 * It looks from the right, because the hit-test also gives column A for a point over the row numbers.
 */
async function point_of(page: Page, row: number, col: number): Promise<{ x: number; y: number }> {
  const point = await page.evaluate(
    ([sheet, target_row, target_col]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      const host = document.querySelector<HTMLElement>(".sheetwrite-viewport");
      if (!grid || !host) return null;
      const rect = host.getBoundingClientRect();
      for (let y = rect.top + 4; y < rect.bottom; y += 6) {
        for (let x = rect.right - 4; x > rect.left; x -= 12) {
          const cell = grid.getCellAtPoint(x, y);
          if (cell?.sheet === sheet && cell.row === target_row && cell.col === target_col) {
            return { x: x - 6, y: y + 3 };
          }
        }
      }
      return null;
    },
    [SUMMARY, row, col] as const,
  );
  if (!point) throw new Error(`cell ${row}, ${col} is not in view`);
  return point;
}

/** The first value cell of the Summary pivot, below its header and right of its labels. */
async function first_value(page: Page): Promise<{ row: number; col: number }> {
  const cell = await page.evaluate((sheet) => {
    const grid = window.__sheetwriteAnalysisGrid;
    const pivot = grid?.getPivots(sheet)[0];
    const result = pivot ? grid?.getPivotResult(sheet, pivot.id) : null;
    if (!result || result.status !== "ok") return null;
    return {
      row: result.anchor.row + result.headerRows,
      col: result.anchor.col + result.labelCols,
    };
  }, SUMMARY);
  if (!cell) throw new Error("the Summary pivot has no computed output");
  return cell;
}

const sheet_count = (page: Page) =>
  page.evaluate(() => window.__sheetwriteAnalysisGrid?.store.getWorkbook().sheets.length ?? 0);

test("shows a value's details on a new sheet, offers the PivotTable menu, and points at a value with GETPIVOTDATA", async ({
  page,
}) => {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  const value = await first_value(page);
  const at = await point_of(page, value.row, value.col);
  const sheets = await sheet_count(page);

  // The right-click menu is Excel's PivotTable menu, without the cell commands.
  await page.mouse.click(at.x, at.y, { button: "right" });
  const menu = page.getByRole("menu").first();
  await expect(menu.getByRole("menuitem", { name: "Show Details" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Value Field Settings…" })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Insert", exact: true })).toHaveCount(0);
  await page.keyboard.press("Escape");

  // A double-click lists the value's source rows on a new sheet, never the editor.
  await page.mouse.dblclick(at.x, at.y);
  await expect.poll(() => sheet_count(page)).toBe(sheets + 1);
  await expect(page.locator("textarea.sheetwrite-editor:visible")).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteAnalysisGrid?.getActiveSheet()))
    .not.toBe(SUMMARY);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(() => sheet_count(page)).toBe(sheets);

  // Pointing at a value while entering a formula inserts its GETPIVOTDATA call.
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  // A cell right of the pivot, so the pivot stays in view.
  await page.evaluate((sheet) => {
    const grid = window.__sheetwriteAnalysisGrid;
    const pivot = grid?.getPivots(sheet)[0];
    const result = pivot ? grid?.getPivotResult(sheet, pivot.id) : null;
    if (!grid || !result) return;
    const col = result.anchor.col + result.cols + 1;
    grid.setSelection({ kind: "cell", addr: { sheet, row: result.anchor.row, col } });
  }, SUMMARY);
  await page.evaluate(() =>
    document.querySelector(".sheetwrite-viewport")?.closest<HTMLElement>(".sheetwrite")?.focus(),
  );
  await page.keyboard.type("=");
  const pointed = await point_of(page, value.row, value.col);
  await page.mouse.click(pointed.x, pointed.y);
  await expect(page.locator("textarea.sheetwrite-editor")).toHaveValue(/^=GETPIVOTDATA\("/);
  await page.keyboard.press("Escape");
});

test("collapses and expands an outer item from its +/- button", async ({ page }) => {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  // Regions down with months inside them, so each region has a button.
  await page.evaluate((sheet) => {
    const grid = window.__sheetwriteAnalysisGrid;
    const pivot = grid?.getPivots(sheet)[0];
    if (!grid || !pivot) return;
    grid.setPivot({ ...pivot, rows: [...pivot.columns, ...pivot.rows], columns: [] }, sheet);
  }, SUMMARY);

  const button = page.locator(".sheetwrite-pivot-expand-button").first();
  await expect(button).toHaveAttribute("data-icon", "pivotCollapse");
  const box = await button.boundingBox();
  if (!box) throw new Error("the +/- button is not in view");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  const collapsed = () =>
    page.evaluate(
      (sheet) => window.__sheetwriteAnalysisGrid?.getPivots(sheet)[0]?.collapsed?.length ?? 0,
      SUMMARY,
    );
  await expect.poll(collapsed).toBe(1);
  await expect(page.locator(".sheetwrite-pivot-expand-button").first()).toHaveAttribute(
    "data-icon",
    "pivotExpand",
  );
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect.poll(collapsed).toBe(0);
});

test("a double-click on an innermost item opens Show Detail, which adds the chosen field under it", async ({
  page,
}) => {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  const value = await first_value(page);
  // The month label left of the first value: the innermost row field.
  const label = await point_of(page, value.row, value.col - 1);
  await page.mouse.dblclick(label.x, label.y);

  const dialog = page.getByRole("dialog", { name: "Show Detail" });
  await expect(dialog).toBeVisible();
  await dialog.getByRole("option", { name: "Product" }).click();
  await dialog.getByRole("button", { name: "OK" }).click();
  await expect(dialog).toBeHidden();
  await expect
    .poll(() =>
      page.evaluate(
        (sheet) => window.__sheetwriteAnalysisGrid?.getPivots(sheet)[0]?.rows.length ?? 0,
        SUMMARY,
      ),
    )
    .toBe(2);
});
