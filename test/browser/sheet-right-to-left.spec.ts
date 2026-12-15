import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, screenshotPixels, test } from "./fixtures.js";

// Page Layout › Sheet Right-to-Left in the spreadsheet showcase: the cells,
// the pointer, the keys, the fill handle, frozen panes and touch follow the
// mirrored sheet, column A at the right edge.

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
  }
}

/** Turn the active sheet right to left from the ribbon. */
async function sheet_right_to_left(page: Page): Promise<void> {
  const tab = page.getByRole("tab", { name: "Page Layout", exact: true });
  // The ribbon loads in its own chunk, after the grid, and a placeholder
  // without tabs stands in until it arrives; a phone's ribbon keeps the tab,
  // hidden, under More tabs. Ask where the tab is only once it exists.
  await expect(
    page.getByRole("tab", { name: "Page Layout", exact: true, includeHidden: true }),
  ).toBeAttached();
  if (await tab.isVisible()) await tab.click();
  else {
    // A phone's ribbon lists the tabs that do not fit under More tabs.
    await page.getByRole("button", { name: "More tabs" }).click();
    await page.getByText("Page Layout", { exact: true }).last().click();
  }
  const command = page.getByRole("button", { name: "Sheet Right-to-Left", exact: true });
  await command.click();
  await expect(command).toHaveAttribute("aria-pressed", "true");
  await nextFrames(page);
}

async function go_to(page: Page, reference: string): Promise<void> {
  const name_box = page.getByRole("textbox", { name: "Cell reference" });
  await name_box.fill(reference);
  await name_box.press("Enter");
}

/** The screen middle of view `row`, `col`, found by the grid's own hit testing. */
function cell_middle(page: Page, row: number, col: number): Promise<{ x: number; y: number }> {
  return page.evaluate(
    ([target_row, target_col]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const scroller = document.querySelector(".sheetwrite-scroller");
      if (!grid || !scroller)
        throw new Error("The spreadsheet showcase has not published its grid");
      const box = scroller.getBoundingClientRect();
      const span = (from: number, to: number, hits: (at: number) => boolean) => {
        const found: number[] = [];
        for (let at = Math.ceil(from); at < to; at++) if (hits(at)) found.push(at);
        if (found.length === 0)
          throw new Error(`No cell at row ${target_row}, column ${target_col}`);
        return (Math.min(...found) + Math.max(...found)) / 2;
      };
      const y = span(
        box.top,
        box.bottom,
        (at) => grid.getCellAtPoint(box.left + box.width / 2, at)?.row === target_row,
      );
      const x = span(box.left, box.right, (at) => grid.getCellAtPoint(at, y)?.col === target_col);
      return { x, y };
    },
    [row, col] as const,
  );
}

function active_cell(page: Page): Promise<{ row: number; col: number } | undefined> {
  return page.evaluate(() => {
    const cell = window.__sheetwriteSpreadsheetGrid?.getActiveSheetCell();
    return cell ? { row: cell.row, col: cell.col } : undefined;
  });
}

function column_values(page: Page, col: number, rows: number): Promise<unknown[]> {
  return page.evaluate(
    ([target_col, count]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
      const values: unknown[] = [];
      for (let row = 0; row < count; row++) {
        values.push(
          grid.store.getCell({ sheet: grid.getActiveSheet(), row, col: target_col }).resolved,
        );
      }
      return values;
    },
    [col, rows] as const,
  );
}

test("Sheet Right-to-Left puts column A at the right, and clicks, arrows, the fill handle and a column's edge follow it @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await sheet_right_to_left(page);

  // A1 is in the right part of the cells and B1 left of it; the row numbers
  // are past A1, at the right edge, where a click selects the row.
  const scroller = await page.locator(".sheetwrite-scroller").first().boundingBox();
  if (!scroller) throw new Error("The grid must have a scroller");
  const a1 = await cell_middle(page, 0, 0);
  const b1 = await cell_middle(page, 0, 1);
  expect(a1.x).toBeGreaterThan(scroller.x + scroller.width / 2);
  expect(b1.x).toBeLessThan(a1.x);
  await page.mouse.click(scroller.x + scroller.width - 4, a1.y);
  expect(await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getSelection()?.kind)).toBe(
    "row",
  );
  await page.mouse.click(a1.x, a1.y);
  expect(await active_cell(page)).toEqual({ row: 0, col: 0 });

  // The canvas paints A1 where the pointer finds it: a fill on A1 shows there.
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) return;
    const sheet = grid.getActiveSheet();
    grid.setSelection({ kind: "cell", addr: { sheet, row: 0, col: 0 } });
    grid.actions.setFillColor("#ff0000");
    grid.setSelection({ kind: "cell", addr: { sheet, row: 5, col: 5 } });
  });
  await nextFrames(page);
  const pixel = await screenshotPixels(
    page,
    await page.screenshot({ clip: { x: a1.x - 1, y: a1.y + 4, width: 1, height: 1 } }),
  );
  const [red = 0, green = 0, blue = 0] = pixel;
  expect(red > 200 && green < 60 && blue < 60, `${red},${green},${blue}`).toBe(true);

  // Right Arrow moves toward the screen's right, from B1 to A1, and Left back.
  await go_to(page, "B1");
  await page.keyboard.press("ArrowRight");
  expect(await active_cell(page)).toEqual({ row: 0, col: 0 });
  await page.keyboard.press("ArrowLeft");
  expect(await active_cell(page)).toEqual({ row: 0, col: 1 });

  // The fill handle is at the selection's lower left; dragged down it fills.
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) return;
    const sheet = grid.getActiveSheet();
    grid.applyTransaction({
      patches: [1, 2].map((value, row) => ({
        op: "set" as const,
        addr: { sheet, row, col: 20 },
        value: { kind: "literal" as const, value },
      })),
    });
  });
  await go_to(page, "U1:U2");
  await expect.poll(() => active_cell(page)).toEqual({ row: 0, col: 20 });
  // The drag below needs rows 2 to 5 on screen: bring the grid's top into the window.
  await page
    .locator(".sheetwrite-scroller")
    .first()
    .evaluate((scroller) => scroller.scrollIntoView({ block: "start" }));
  await nextFrames(page);
  const u2 = await cell_middle(page, 1, 20);
  // The handle moves with the next overlay frame.
  const fill_handle = page.locator(".sheetwrite-fill-handle").first();
  await expect
    .poll(async () => {
      const box = await fill_handle.boundingBox();
      return box === null ? Number.POSITIVE_INFINITY : Math.abs(box.y + box.height / 2 - u2.y);
    })
    .toBeLessThan(40);
  await nextFrames(page);
  const handle = await fill_handle.boundingBox();
  if (!handle) throw new Error("The selection must show a fill handle");
  const handle_x = handle.x + handle.width / 2;
  const handle_y = handle.y + handle.height / 2;
  expect(handle_x).toBeLessThan(u2.x);
  expect(handle_y).toBeGreaterThan(u2.y);
  const u5 = await cell_middle(page, 4, 20);
  await page.mouse.move(handle_x, handle_y);
  await page.mouse.down();
  await page.mouse.move(handle_x, u5.y, { steps: 8 });
  await page.mouse.up();
  expect(await column_values(page, 20, 5)).toEqual([1, 2, 3, 4, 5]);

  // A column's edge in the header is at its left on screen: dragging it
  // further left widens the column.
  const width = () =>
    page.evaluate(
      () =>
        window.__sheetwriteSpreadsheetGrid?.store.getWorkbook().sheets[0]?.columns[0]?.width ?? 0,
    );
  const before = await width();
  await go_to(page, "A1");
  await nextFrames(page);
  const header = await page.locator(".sheetwrite-scroller").first().boundingBox();
  if (!header) throw new Error("The grid must have a scroller");
  const a1_now = await cell_middle(page, 0, 0);
  const edge = await page.evaluate(
    ([y, from, to]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      for (let x = Math.round(from); x > to; x--) {
        if (grid?.getCellAtPoint(x, y)?.col !== 0) return x + 1;
      }
      throw new Error("A1 must have a left edge on screen");
    },
    [a1_now.y, a1_now.x, header.x] as const,
  );
  const header_y = header.y + 4;
  await page.mouse.move(edge, header_y);
  await page.mouse.down();
  await page.mouse.move(edge - 40, header_y, { steps: 4 });
  await page.mouse.up();
  await expect.poll(width).toBeGreaterThan(before + 30);
});

test("frozen columns stay at the right edge of a right-to-left sheet while it scrolls @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await sheet_right_to_left(page);
  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.setFrozen(0, 1));
  const a1 = await cell_middle(page, 0, 0);

  await go_to(page, "Z1");
  await nextFrames(page);
  // The page may scroll to show Z1, so A1 keeps its x, not its y.
  const pinned = await cell_middle(page, 0, 0);
  expect(pinned.x).toBe(a1.x);
  const z1 = await cell_middle(page, 0, 25);
  expect(z1.x).toBeLessThan(pinned.x);
  // The sheet scrolled toward the left, past the columns between A and Z.
  await expect
    .poll(() =>
      page.evaluate(([x, y]) => window.__sheetwriteSpreadsheetGrid?.getCellAtPoint(x, y)?.col, [
        pinned.x - 120,
        pinned.y,
      ] as const),
    )
    .toBeGreaterThan(1);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("the tab row shows Page Layout whole, a tap picks the mirrored cell and a finger drags the fill handle at its lower left", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
    await page.locator(".sheetwrite-scroller").first().scrollIntoViewIfNeeded();
    await sheet_right_to_left(page);

    // The selected tab keeps its whole name inside the tab row, as Excel's phone app shows it.
    const tab = page.getByRole("tab", { name: "Page Layout", exact: true });
    const clipped = await tab.evaluate((element) => {
      const list = element.parentElement?.getBoundingClientRect();
      const box = element.getBoundingClientRect();
      return (
        element.scrollWidth > element.clientWidth + 1 ||
        list === undefined ||
        box.right > list.right + 0.5
      );
    });
    expect(clipped).toBe(false);
    // The page's "more columns" fade sits on the far edge, the left, clear of the row numbers.
    const viewport = page.locator(".sheetwrite-viewport").first();
    await expect(viewport).toHaveAttribute("data-more-left", "");
    await expect(viewport).not.toHaveAttribute("data-more-right");

    const a2 = await cell_middle(page, 1, 0);
    const b2 = await cell_middle(page, 1, 1);
    expect(b2.x).toBeLessThan(a2.x);
    await page.touchscreen.tap(b2.x, b2.y);
    expect(await active_cell(page)).toEqual({ row: 1, col: 1 });
    await nextFrames(page);

    const handle = await page.locator(".sheetwrite-fill-handle").first().boundingBox();
    if (!handle) throw new Error("The selection must show a fill handle");
    const x = Math.round(handle.x + handle.width / 2);
    const start_y = Math.round(handle.y + handle.height / 2);
    expect(x).toBeLessThan(b2.x);
    // About three rows down.
    const end_y = start_y + 100;
    const touch_steps = 8;
    const session = await page.context().newCDPSession(page);
    await session.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [{ x, y: start_y, id: 1 }],
    });
    for (let step = 1; step <= touch_steps; step += 1) {
      await session.send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [
          { x, y: Math.round(start_y + ((end_y - start_y) * step) / touch_steps), id: 1 },
        ],
      });
    }
    await expect(page.locator(".sheetwrite-fill-tip")).toBeVisible();
    await session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });

    const selection = await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getSelection());
    expect(selection?.kind === "range" && selection.range.start).toEqual({ row: 1, col: 1 });
    expect(selection?.kind === "range" && selection.range.end.col).toBe(1);
  });
});
