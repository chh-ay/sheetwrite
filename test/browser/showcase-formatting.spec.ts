import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, fitsViewport, test } from "./fixtures.js";
import { downloadShowcaseXlsx } from "./xlsx-parts.js";

declare global {
  interface Window {
    __sheetwriteFormattingGrid?: Grid;
  }
}

const REVENUE = { sheet: "budget", row: 2, col: 1 };

/** Picks `option` in the try bar's select labelled `label`. */
async function pick(page: Page, label: string, option: string) {
  await page.getByRole("combobox", { name: label }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
}

test("formatting controls change the live budget and XLSX preserves the edited styles", async ({
  page,
}) => {
  await page.goto("/showcases/formatting/");
  await expect(page.getByTestId("formatting-status")).toContainText("Ready");
  await expect(page.locator(".sw-showcase__demo canvas").first()).toBeAttached();

  await page.getByRole("button", { name: "Bold, fill and outline B3:C3", exact: true }).click();
  await pick(page, "Font", "Georgia");
  await pick(page, "Number format", "Percentage");
  const styled = await page.evaluate((address) => {
    const grid = window.__sheetwriteFormattingGrid;
    if (!grid) throw new Error("Formatting grid missing");
    return grid.store.getCell(address);
  }, REVENUE);
  expect(styled.resolved).toBe(84250);
  expect(styled.style).toMatchObject({
    bold: true,
    fontFamily: "Georgia",
    numberFormat: "0.00%",
    border: { top: { width: 2 }, left: { style: "dashed" }, right: { style: "dotted" } },
  });

  await pick(page, "Number format", "General");
  expect(
    await page.evaluate(
      (address) => window.__sheetwriteFormattingGrid?.store.getCell(address).style?.numberFormat,
      REVENUE,
    ),
  ).toBe("General");

  // Format Cells opens on B3:C3 with Excel's tabs; Ctrl+1 in the grid opens it too.
  const format_cells = page.getByRole("dialog", { name: "Format Cells", exact: true });
  await page.getByRole("button", { name: "Format Cells (Ctrl+1)", exact: true }).click();
  await expect(format_cells).toBeVisible();
  for (const tab of ["Number", "Alignment", "Font", "Border", "Fill"]) {
    await expect(format_cells.getByRole("tab", { name: tab, exact: true })).toBeVisible();
  }
  await page.keyboard.press("Escape");
  await expect(format_cells).toBeHidden();
  await page.keyboard.press("ControlOrMeta+Digit1");
  await expect(format_cells).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(format_cells).toBeHidden();
  await page.getByRole("button", { name: "Export, then re-import XLSX", exact: true }).click();
  await expect(page.getByTestId("formatting-roundtrip")).toContainText("Verified");
  await expect(page.getByTestId("formatting-roundtrip")).toContainText("0 differences");
  await expect(page.locator(".sw-formatting-imported canvas")).toBeAttached();

  for (const color_theme of ["light", "dark"]) {
    await page.evaluate((value) => {
      document.documentElement.dataset.theme = value;
    }, color_theme);
    await expect(page.locator("html")).toHaveAttribute("data-theme", color_theme);
    expect(
      await page
        .locator(".sw-showcase")
        .evaluate((element) => getComputedStyle(element).backgroundColor),
    ).not.toBe("rgba(0, 0, 0, 0)");
  }
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await fitsViewport(page)).toBe(true);
});

test("Download .xlsx writes the edited styles and the conditional rule for Excel", async ({
  page,
}) => {
  await page.goto("/showcases/formatting/");
  await expect(page.getByTestId("formatting-status")).toContainText("Ready");
  await page.getByRole("button", { name: "Bold, fill and outline B3:C3", exact: true }).click();
  await pick(page, "Font", "Georgia");

  const parts = await downloadShowcaseXlsx(page, "sheetwrite-formatting.xlsx");
  const styles = parts.get("xl/styles.xml") ?? "";
  expect(styles).toContain('<name val="Georgia"/>');
  expect(styles).toContain('rgb="FFDDF2E7"');
  expect(parts.get("xl/worksheets/sheet1.xml")).toContain(
    '<cfRule type="cellIs" dxfId="0" priority="1" operator="lessThan"><formula>0</formula>',
  );
});
