import type { Locator, Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, fitsViewport, nextFrames, test } from "./fixtures.js";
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
    numberFormat: { code: "0.00%" },
    font: { name: "Georgia", bold: true },
    borders: { left: { style: "dashed" }, right: { style: "dotted" }, top: { style: "medium" } },
  });

  await pick(page, "Number format", "General");
  expect(
    await page.evaluate(
      (address) => window.__sheetwriteFormattingGrid?.store.getCell(address).style?.numberFormat,
      REVENUE,
    ),
  ).toEqual({ code: "General" });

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
  await page.getByRole("button", { name: "Save and reopen as .xlsx", exact: true }).click();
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

/**
 * The showcase opens zoomed out until its sheet fits; the scroll tests' pixel
 * geometry is for 100%. A press in the grid ends the fitting, as it does for
 * a reader.
 */
async function hold_at_full_size(page: Page): Promise<void> {
  await page.locator(".sw-showcase__demo .sheetwrite-scroller").first().click();
  await page.evaluate(() => window.__sheetwriteFormattingGrid?.setZoom(1));
}

// A sideways scroll shifts the last frame and paints only the strip it
// exposed, grown past the seam where the shift cut border strokes in half.
// What it leaves on the canvas must be what a full repaint paints.
test("a sideways scroll over bordered cells paints what a full repaint paints", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await page.goto("/showcases/formatting/");
  await expect(page.getByTestId("formatting-status")).toContainText("Ready");
  await hold_at_full_size(page);
  await page.evaluate(() => {
    const grid = window.__sheetwriteFormattingGrid;
    if (!grid) throw new Error("Formatting grid missing");
    const sheet = grid.store.getWorkbook().sheets[0];
    if (!sheet) throw new Error("Formatting sheet missing");
    const last_col = sheet.columns.length - 1;
    // Columns wider than the host, so the sheet scrolls sideways, and a number
    // in every cell, so no text spills and every sideways scroll shifts.
    const rows = Array.from({ length: sheet.rowCount }, (_, row) => row);
    grid.applyTransaction({
      patches: [
        ...sheet.columns.map((_, col) => ({
          op: "setColumn" as const,
          sheet: sheet.id,
          col,
          patch: { width: col % 2 === 0 ? 157 : 131 },
        })),
        ...rows.flatMap((row) =>
          sheet.columns.map((_, col) => ({
            op: "set" as const,
            addr: { sheet: sheet.id, row, col },
            value: { kind: "literal" as const, value: row * 10 + col },
          })),
        ),
      ],
    });
    const range = (start_col: number, end_col: number) => ({
      sheet: sheet.id,
      start: { row: 0, col: start_col },
      end: { row: sheet.rowCount - 1, col: end_col },
    });
    // Excel's All Borders, then thick right edges over fills: a right edge is
    // drawn by the cell left of it alone, so a half of it the shift cut off
    // stays missing unless the strip grows past the seam.
    grid.styleRange(range(0, last_col), {
      borders: {
        left: { style: "thin", color: "#1f4e79" },
        right: { style: "thin", color: "#1f4e79" },
        top: { style: "thin", color: "#1f4e79" },
        bottom: { style: "thin", color: "#1f4e79" },
      },
    });
    grid.styleRange(range(1, last_col), {
      fill: { solid: "#fde9d9" },
      borders: { right: { style: "thick", color: "#c00000" } },
    });
    grid.setSelection({ kind: "cell", addr: { sheet: sheet.id, row: 0, col: 0 } });
    // Frozen panes never shift; the budget's header row and labels are frozen.
    grid.setFrozen(0, 0);
  });
  const canvas = page.locator(".sw-showcase__demo canvas").first();
  await canvas.scrollIntoViewIfNeeded();
  const box = await canvas.boundingBox();
  if (!box) throw new Error("Grid canvas missing");
  // The wheel scrolls what is under the pointer: a point of the grid's first rows.
  await page.mouse.move(box.x + box.width / 2, box.y + 60);
  await nextFrames(page);
  const before = await canvas.screenshot();
  // Setting the theme repaints the whole canvas: no blit reuses the last frame.
  const repainted = async () => {
    await page.evaluate(() => {
      const grid = window.__sheetwriteFormattingGrid;
      if (!grid) throw new Error("Formatting grid missing");
      grid.replaceTheme(grid.getTheme());
    });
    await nextFrames(page);
    return canvas.screenshot();
  };
  // Steps of 3 px move the seam across every column edge on the way, right
  // and then back left.
  for (const step of [3, -3]) {
    for (let count = 0; count < 50; count++) {
      await page.mouse.wheel(step, 0);
      await nextFrames(page);
    }
    const shifted = await canvas.screenshot();
    // The first pass moved the view; the second brings it back.
    if (step > 0) expect(shifted.equals(before)).toBe(false);
    expect((await repainted()).equals(shifted), `after steps of ${step} px`).toBe(true);
  }
});

/**
 * The grid canvas's own pixels, as a PNG data URL: what the grid painted,
 * without the selection and other page layers over it.
 */
function canvas_pixels(canvas: Locator): Promise<string> {
  return canvas.evaluate((element: HTMLCanvasElement) => element.toDataURL());
}

// At a zoom other than 100% the column edges fall between pixels; the frame a
// sideways scroll shifts must still be the frame a full repaint draws. At 95%
// a scroll back left also shifts a glyph across the canvas's right edge.
for (const zoom of [0.67, 0.75, 0.9, 0.95, 1, 1.25, 1.3]) {
  test(`a sideways scroll at ${zoom * 100}% paints what a full repaint paints`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 900, height: 700 });
    await page.goto("/showcases/formatting/");
    await expect(page.getByTestId("formatting-status")).toContainText("Ready");
    await hold_at_full_size(page);
    await page.evaluate((scale) => {
      const grid = window.__sheetwriteFormattingGrid;
      if (!grid) throw new Error("Formatting grid missing");
      const sheet = grid.store.getWorkbook().sheets[0];
      if (!sheet) throw new Error("Formatting sheet missing");
      grid.applyTransaction({
        patches: [
          ...sheet.columns.map((_, col) => ({
            op: "setColumn" as const,
            sheet: sheet.id,
            col,
            patch: { width: col % 2 === 0 ? 157 : 131 },
          })),
          ...Array.from({ length: sheet.rowCount }, (_, row) => row).flatMap((row) =>
            sheet.columns.map((_, col) => ({
              op: "set" as const,
              addr: { sheet: sheet.id, row, col },
              value: { kind: "literal" as const, value: row * 10 + col },
            })),
          ),
        ],
      });
      grid.setSelection({ kind: "cell", addr: { sheet: sheet.id, row: 0, col: 0 } });
      grid.setFrozen(0, 0);
      grid.setZoom(scale);
    }, zoom);
    const canvas = page.locator(".sw-showcase__demo canvas").first();
    await canvas.scrollIntoViewIfNeeded();
    const box = await canvas.boundingBox();
    if (!box) throw new Error("Grid canvas missing");
    await page.mouse.move(box.x + box.width / 2, box.y + 60);
    await nextFrames(page);
    for (const step of [3, -3]) {
      for (let count = 0; count < 50; count++) {
        await page.mouse.wheel(step, 0);
        await nextFrames(page);
      }
      const shifted = await canvas_pixels(canvas);
      await page.evaluate(() => {
        const grid = window.__sheetwriteFormattingGrid;
        if (!grid) throw new Error("Formatting grid missing");
        grid.replaceTheme(grid.getTheme());
      });
      await nextFrames(page);
      expect((await canvas_pixels(canvas)) === shifted, `after steps of ${step} px`).toBe(true);
    }
  });
}

// A scroll shifts a glyph drawn whole across the canvas's bottom edge or the
// column headers' edge, where a full repaint draws it cut.
for (const zoom of [0.67, 0.95, 1.3]) {
  test(`a scroll down and back up at ${zoom * 100}% paints what a full repaint paints`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 900, height: 700 });
    await page.goto("/showcases/formatting/");
    await expect(page.getByTestId("formatting-status")).toContainText("Ready");
    await hold_at_full_size(page);
    await page.evaluate((scale) => {
      const grid = window.__sheetwriteFormattingGrid;
      if (!grid) throw new Error("Formatting grid missing");
      const sheet = grid.store.getWorkbook().sheets[0];
      if (!sheet) throw new Error("Formatting sheet missing");
      grid.setFrozen(0, 0);
      // Enough rows to scroll 150 px at any of the zooms.
      grid.insertRows(sheet.rowCount, 40);
      const row_count = grid.store.getWorkbook().sheets[0]!.rowCount;
      // A number in every cell, so no text spills and every scroll shifts.
      grid.applyTransaction({
        patches: Array.from({ length: row_count }, (_, row) => row).flatMap((row) =>
          sheet.columns.map((_, col) => ({
            op: "set" as const,
            addr: { sheet: sheet.id, row, col },
            value: { kind: "literal" as const, value: row * 10 + col },
          })),
        ),
      });
      grid.setSelection({ kind: "cell", addr: { sheet: sheet.id, row: 0, col: 0 } });
      grid.setZoom(scale);
    }, zoom);
    const canvas = page.locator(".sw-showcase__demo canvas").first();
    await canvas.scrollIntoViewIfNeeded();
    const box = await canvas.boundingBox();
    if (!box) throw new Error("Grid canvas missing");
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await nextFrames(page);
    for (const step of [3, -3]) {
      for (let count = 0; count < 50; count++) {
        await page.mouse.wheel(0, step);
        await nextFrames(page);
      }
      const shifted = await canvas_pixels(canvas);
      await page.evaluate(() => {
        const grid = window.__sheetwriteFormattingGrid;
        if (!grid) throw new Error("Formatting grid missing");
        grid.replaceTheme(grid.getTheme());
      });
      await nextFrames(page);
      expect((await canvas_pixels(canvas)) === shifted, `after steps of ${step} px`).toBe(true);
    }
  });
}

// Where a sideways scroll leaves a number's last glyph ending on the row
// gutter's edge, the shifted frame keeps the faint edge of its ink that
// subpixel text rendering leaves on the body's first pixel; a full repaint
// must draw it as well, not drop a glyph that ends on that edge.
test("a sideways scroll that leaves a number's ink on the row gutter's edge paints what a full repaint paints", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 700 });
  await page.goto("/showcases/formatting/");
  await expect(page.getByTestId("formatting-status")).toContainText("Ready");
  await hold_at_full_size(page);
  // Column A's width puts the ink's right edge of a bold, right-aligned "10"
  // in A2 within the pixel left of the gutter's edge at a whole scroll offset.
  const scroll_to = await page.evaluate(() => {
    const grid = window.__sheetwriteFormattingGrid;
    if (!grid) throw new Error("Formatting grid missing");
    const sheet = grid.store.getWorkbook().sheets[0];
    if (!sheet) throw new Error("Formatting sheet missing");
    grid.setFrozen(0, 0);
    const theme = grid.getTheme();
    const probe = document.createElement("canvas").getContext("2d");
    if (!probe) throw new Error("No canvas context");
    probe.font = `700 ${theme.font.replace(/^\d+\s+/, "")}`;
    probe.textAlign = "right";
    const ink_right = probe.measureText("10").actualBoundingBoxRight;
    const width = 160;
    const pad = 6;
    // The anchor sits `pad` left of A's right edge; the scroll that puts the
    // ink's edge at most a pixel left of the gutter's edge.
    const scroll = Math.ceil(width - pad + ink_right);
    grid.applyTransaction({
      patches: [
        ...sheet.columns.map((_, col) => ({
          op: "setColumn" as const,
          sheet: sheet.id,
          col,
          patch: { width },
        })),
        // Only A2 holds a value, so no text spills and the scroll shifts the frame.
        ...Array.from({ length: sheet.rowCount }, (_, row) => row).flatMap((row) =>
          sheet.columns.map((_, col) => ({
            op: "set" as const,
            addr: { sheet: sheet.id, row, col },
            value: { kind: "literal" as const, value: row === 1 && col === 0 ? 10 : null },
          })),
        ),
      ],
    });
    grid.styleRange(
      { sheet: sheet.id, start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
      { font: { bold: true }, fill: { solid: "#ddf2e7" }, alignment: { horizontal: "right" } },
    );
    grid.setSelection({ kind: "cell", addr: { sheet: sheet.id, row: 9, col: 3 } });
    return scroll;
  });
  const canvas = page.locator(".sw-showcase__demo canvas").first();
  await canvas.scrollIntoViewIfNeeded();
  const scroller = page.locator(".sw-showcase__demo .sheetwrite-scroller").first();
  const scroll_left = async (left: number) => {
    await scroller.evaluate((element, value) => {
      element.scrollLeft = value;
    }, left);
    await nextFrames(page);
  };
  // The glyph shows whole a few pixels further right, then the scroll moves it.
  await scroll_left(scroll_to - 3);
  await scroll_left(scroll_to);
  const shifted = await canvas.screenshot();
  await page.evaluate(() => {
    const grid = window.__sheetwriteFormattingGrid;
    if (!grid) throw new Error("Formatting grid missing");
    grid.replaceTheme(grid.getTheme());
  });
  await nextFrames(page);
  expect((await canvas.screenshot()).equals(shifted)).toBe(true);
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
