import type { Locator, Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, spreadsheetShowcaseReady, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
  }
}

// Excel's View › Split on the spreadsheet showcase, which publishes its grid
// as `window.__sheetwriteSpreadsheetGrid`: the bars, the panes that scroll on
// their own, and selection, editing, keys and overlays in each pane.

/** A point on the page, in CSS pixels. */
interface Point {
  readonly x: number;
  readonly y: number;
}

async function open(page: Page, width = 1_440): Promise<void> {
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await spreadsheetShowcaseReady(page);
}

async function select(page: Page, reference: string): Promise<void> {
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill(reference);
  await name_box.press("Enter");
}

/** The ribbon's View › Split toggle. */
async function split_button(page: Page): Promise<Locator> {
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "View", exact: true }).click();
  return ribbon.getByRole("button", { name: "Split", exact: true });
}

/** The active sheet's split as a save writes it. */
function saved_split(page: Page) {
  return page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
    const sheet = grid.exportSnapshot().sheets.find(({ id }) => id === grid.getActiveSheet());
    return sheet?.split ?? null;
  });
}

/** The cell the grid hit-tests at a page point. */
function cell_at(page: Page, point: Point) {
  return page.evaluate(
    ({ x, y }) => window.__sheetwriteSpreadsheetGrid?.getCellAtPoint(x, y),
    point,
  );
}

function selected_cell(page: Page) {
  return page.evaluate(() => {
    const selection = window.__sheetwriteSpreadsheetGrid?.getSelection();
    return selection?.kind === "cell" ? { row: selection.addr.row, col: selection.addr.col } : null;
  });
}

async function box_of(locator: Locator) {
  const box = await locator.boundingBox();
  if (!box) throw new Error("The element must have a box");
  return box;
}

/** Points inside the top-left and bottom-right panes, a little past their cells' edges. */
async function panes(page: Page): Promise<{ top_left: Point; bottom_right: Point }> {
  const rows = await box_of(page.locator('.sheetwrite-split-bar[data-axis="rows"]'));
  const columns = await box_of(page.locator('.sheetwrite-split-bar[data-axis="columns"]'));
  return {
    top_left: { x: columns.x - 20, y: rows.y - 10 },
    bottom_right: { x: columns.x + columns.width + 20, y: rows.y + rows.height + 10 },
  };
}

test("View › Split splits at the active cell into panes that scroll, select, edit and move by keys on their own, and the split saves and goes", async ({
  page,
}) => {
  await open(page);
  await select(page, "E12");
  const split = await split_button(page);
  await split.click();
  await expect(split).toHaveAttribute("aria-pressed", "true");
  const row_bar = page.locator('.sheetwrite-split-bar[data-axis="rows"]');
  const column_bar = page.locator('.sheetwrite-split-bar[data-axis="columns"]');
  await expect(row_bar).toBeVisible();
  await expect(column_bar).toBeVisible();
  // The bottom-right pane starts at the active cell, which a save writes as Excel's topLeftCell.
  expect((await saved_split(page))?.topLeftCell).toEqual({ row: 11, col: 4 });

  const { top_left, bottom_right } = await panes(page);
  const top_left_cell = await cell_at(page, top_left);
  const bottom_right_cell = await cell_at(page, bottom_right);
  expect(top_left_cell?.row).toBeLessThan(11);
  expect(bottom_right_cell).toMatchObject({ row: 11, col: 4 });

  // Verified in Excel 16.0.20625: the wheel scrolls the active pane, here the
  // bottom-right one, wherever the pointer is, and only that pane.
  await page.mouse.move(top_left.x, top_left.y);
  await page.mouse.wheel(0, 600);
  await expect.poll(async () => (await cell_at(page, bottom_right))?.row).toBeGreaterThan(11);
  expect(await cell_at(page, top_left)).toEqual(top_left_cell);
  const scrolled_top_left = await cell_at(page, top_left);

  // A click selects the cell under it in its own pane, and typing edits that cell.
  await page.mouse.click(top_left.x, top_left.y);
  expect(await selected_cell(page)).toEqual({
    row: scrolled_top_left?.row,
    col: scrolled_top_left?.col,
  });
  await page.keyboard.type("in the top pane");
  await page.keyboard.press("Enter");
  const typed = await page.evaluate(
    ({ row, col }) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      return grid?.getCellInput(row, col)?.text;
    },
    { row: scrolled_top_left?.row ?? 0, col: scrolled_top_left?.col ?? 0 },
  );
  expect(typed).toBe("in the top pane");

  // The keys move the active cell in the active pane, which scrolls; the other panes stay.
  const before_keys = await cell_at(page, bottom_right);
  for (let step = 0; step < 30; step++) await page.keyboard.press("ArrowDown");
  await nextFrames(page);
  expect((await cell_at(page, top_left))?.row).toBeGreaterThan(scrolled_top_left?.row ?? 0);
  expect(await cell_at(page, bottom_right)).toEqual(before_keys);
  // The active cell's ring, the overlay's 2 px outline, shows in the top pane, above the bar.
  const row_bar_box = await box_of(row_bar);
  const ring_bottoms = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>(".sheetwrite-overlay div")]
      .filter((element) => getComputedStyle(element).outlineWidth === "2px")
      .map((element) => element.getBoundingClientRect().bottom),
  );
  expect(ring_bottoms.some((bottom) => bottom <= row_bar_box.y + 1)).toBe(true);

  // A double-click removes one bar; View › Split removes the split.
  // At the bar's top, in the column headers, away from where the bars cross.
  await column_bar.dblclick({ position: { x: 3, y: 10 } });
  await expect(column_bar).toBeHidden();
  await expect(row_bar).toBeVisible();
  expect((await saved_split(page))?.x).toBe(0);
  await split.click();
  await expect(split).toHaveAttribute("aria-pressed", "false");
  await expect(row_bar).toBeHidden();
  expect(await saved_split(page)).toBeNull();
});

test("a split bar moves by drag and goes when dragged out of the cells, and touch leaves it in place", async ({
  page,
}) => {
  await open(page);
  await select(page, "E12");
  await (await split_button(page)).click();
  const row_bar = page.locator('.sheetwrite-split-bar[data-axis="rows"]');
  await expect(row_bar).toBeVisible();
  const start = await saved_split(page);
  const bar = await box_of(row_bar);
  const x = bar.x + 200;
  const y = bar.y + bar.height / 2;

  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + 60, { steps: 4 });
  await page.mouse.up();
  expect((await saved_split(page))?.y).toBeCloseTo((start?.y ?? 0) + 60, 0);

  // Touch shows a split but does not move it, as Excel's phone and tablet apps.
  const moved = await saved_split(page);
  await row_bar.dispatchEvent("pointerdown", {
    pointerType: "touch",
    pointerId: 7,
    clientX: x,
    clientY: y + 60,
  });
  await row_bar.dispatchEvent("pointermove", {
    pointerType: "touch",
    pointerId: 7,
    clientX: x,
    clientY: y + 160,
  });
  await row_bar.dispatchEvent("pointerup", { pointerType: "touch", pointerId: 7 });
  expect(await saved_split(page)).toEqual(moved);

  // Dragged into the column headers, the bar goes, and the split with its last bar.
  const viewport = await box_of(page.locator(".sheetwrite-viewport").first());
  await page.mouse.move(x, y + 60);
  await page.mouse.down();
  await page.mouse.move(x, viewport.y + 2, { steps: 4 });
  await page.mouse.up();
  await expect(row_bar).toBeHidden();
  expect((await saved_split(page))?.y ?? 0).toBe(0);
});

test("splitting and freezing are exclusive: Freeze Panes freezes at the split, Split then removes the freeze and splits nothing", async ({
  page,
}) => {
  await open(page);
  await select(page, "E12");
  const split = await split_button(page);
  await split.click();
  await expect(page.locator('.sheetwrite-split-bar[data-axis="rows"]')).toBeVisible();
  const frozen = () =>
    page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const sheet = grid?.exportSnapshot().sheets.find(({ id }) => id === grid.getActiveSheet());
      return { rows: sheet?.frozenRows ?? 0, cols: sheet?.frozenCols ?? 0 };
    });

  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.freezePanes());
  await expect(split).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator('.sheetwrite-split-bar[data-axis="rows"]')).toBeHidden();
  expect(await frozen()).toEqual({ rows: 11, cols: 4 });
  expect(await saved_split(page)).toBeNull();

  // Verified in Excel 16.0.20625: one pane is left.
  await split.click();
  await expect.poll(frozen).toEqual({ rows: 0, cols: 0 });
  await expect(split).toHaveAttribute("aria-pressed", "false");
  expect(await saved_split(page)).toBeNull();
});

/** The first row the grid hit-tests going down from `top` at `x`: a pane's top row. */
async function first_row_below(page: Page, x: number, top: number): Promise<number | null> {
  for (let y = top; y < top + 200; y += 2) {
    const cell = await cell_at(page, { x, y });
    if (cell) return cell.row;
  }
  return null;
}

/** Boxes of the active cell's ring, the overlay's 2 px outline, in every pane that shows it. */
function rings(page: Page) {
  return page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>(".sheetwrite-overlay div")]
      .filter((element) => getComputedStyle(element).outlineWidth === "2px")
      .map((element) => element.getBoundingClientRect().toJSON() as DOMRect),
  );
}

test("a split sheet zooms: each pane keeps its first cell and the bars move with the cells", async ({
  page,
}) => {
  await open(page);
  // Four rows and two columns lead, as in the Excel run, so the bars stay in
  // the window at 200%: Excel keeps a split in cells even past the window's edge.
  await select(page, "C5");
  await (await split_button(page)).click();
  const row_bar = page.locator('.sheetwrite-split-bar[data-axis="rows"]');
  const column_bar = page.locator('.sheetwrite-split-bar[data-axis="columns"]');
  await expect(row_bar).toBeVisible();
  const { top_left } = await panes(page);
  // The wheel scrolls the active pane, so a click makes the top-left one active first.
  await page.mouse.click(top_left.x, top_left.y);
  await page.mouse.wheel(0, 400);
  await nextFrames(page);
  const viewport = await box_of(page.locator(".sheetwrite-viewport").first());
  const top_row = await first_row_below(page, top_left.x, viewport.y);
  expect(top_row).toBeGreaterThan(0);
  const rows_before = await box_of(row_bar);
  const columns_before = await box_of(column_bar);
  const bottom_x = columns_before.x + columns_before.width + 20;
  const bottom_top = rows_before.y + rows_before.height;
  const bottom_row = await first_row_below(page, bottom_x, bottom_top);
  const split_before = await saved_split(page);

  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.setZoom(2));
  await nextFrames(page);
  // Verified in Excel 16.0.20625: at 200% xSplit and ySplit double, so the
  // leading panes keep their rows and columns.
  const split_after = await saved_split(page);
  expect([split_after?.x, split_after?.y]).toEqual([
    Math.round((split_before?.x ?? 0) * 2),
    Math.round((split_before?.y ?? 0) * 2),
  ]);
  const rows_after = await box_of(row_bar);
  const columns_after = await box_of(column_bar);
  expect(rows_after.y).toBeGreaterThan(rows_before.y);
  expect(columns_after.x).toBeGreaterThan(columns_before.x);
  // Each pane still starts at the row it was scrolled to, now twice as tall.
  expect(await first_row_below(page, top_left.x, viewport.y)).toBe(top_row);
  expect(
    await first_row_below(
      page,
      columns_after.x + columns_after.width + 20,
      rows_after.y + rows_after.height,
    ),
  ).toBe(bottom_row);

  // A click in each pane selects the cell under it, and the ring is drawn around that point.
  const after = await panes(page);
  for (const point of [after.top_left, after.bottom_right]) {
    await page.mouse.click(point.x, point.y);
    const cell = await cell_at(page, point);
    expect(await selected_cell(page)).toEqual({ row: cell?.row, col: cell?.col });
    await nextFrames(page);
    const around = (await rings(page)).filter(
      (box) =>
        box.left <= point.x && point.x <= box.right && box.top <= point.y && point.y <= box.bottom,
    );
    expect(around.length, JSON.stringify({ point, rings: await rings(page) })).toBeGreaterThan(0);
  }
});

/** Whether the element at a page point belongs to the chart `id`, in whichever pane draws it. */
function chart_at(page: Page, point: Point, id: string) {
  return page.evaluate(
    ({ x, y, id }) =>
      document
        .elementFromPoint(x, y)
        ?.closest(".sheetwrite-object")
        ?.getAttribute("data-chart-id") === id,
    { ...point, id },
  );
}

test("a chart shows in every pane that shows its cells, clipped by each, and a press on any copy selects it", async ({
  page,
}) => {
  await open(page);
  // From B3 across where the bars go, left of and above E12.
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
    const sheet = grid.getActiveSheet();
    grid.setChart({
      id: "split-chart",
      kind: "column",
      title: "Across the split",
      anchor: { row: 2, col: 1, offsetX: 0, offsetY: 0, width: 560, height: 420 },
      series: [
        {
          name: "Values",
          values: { sheet, start: { row: 1, col: 1 }, end: { row: 6, col: 1 } },
        },
      ],
    });
  });
  await select(page, "E12");
  await (await split_button(page)).click();
  await expect(page.locator('.sheetwrite-split-bar[data-axis="rows"]')).toBeVisible();
  const rows = await box_of(page.locator('.sheetwrite-split-bar[data-axis="rows"]'));
  const columns = await box_of(page.locator('.sheetwrite-split-bar[data-axis="columns"]'));
  const left = columns.x - 12;
  const right = columns.x + columns.width + 12;
  const top = rows.y - 8;
  const bottom = rows.y + rows.height + 8;
  const points = {
    top_left: { x: left, y: top },
    top_right: { x: right, y: top },
    bottom_left: { x: left, y: bottom },
    bottom_right: { x: right, y: bottom },
  };
  for (const point of Object.values(points)) {
    await expect.poll(() => chart_at(page, point, "split-chart")).toBe(true);
  }
  // No pane draws the chart over a split bar.
  expect(await chart_at(page, { x: columns.x + columns.width / 2, y: top }, "split-chart")).toBe(
    false,
  );

  // Scrolled out of the bottom panes, it still shows in the top ones.
  await page.mouse.move(points.bottom_right.x, points.bottom_right.y);
  await page.mouse.wheel(0, 900);
  await expect.poll(() => chart_at(page, points.bottom_right, "split-chart")).toBe(false);
  expect(await chart_at(page, points.bottom_left, "split-chart")).toBe(false);
  expect(await chart_at(page, points.top_left, "split-chart")).toBe(true);
  expect(await chart_at(page, points.top_right, "split-chart")).toBe(true);

  // A press on the copy in another pane selects the one chart.
  await page.mouse.click(points.top_right.x, points.top_right.y);
  expect(
    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getSelectedChart()?.id),
  ).toBe("split-chart");
});

test("a split on a right-to-left sheet mirrors its bars and panes", async ({ page }) => {
  await open(page, 1_760);
  // The keys below move the selection twelve columns out, and the blank
  // columns a window shows are fewer.
  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.setMinColumns(26));
  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.sheetRightToLeft());
  await select(page, "E12");
  const split = await split_button(page);
  await split.click();
  const row_bar = page.locator('.sheetwrite-split-bar[data-axis="rows"]');
  const column_bar = page.locator('.sheetwrite-split-bar[data-axis="columns"]');
  await expect(row_bar).toBeVisible();
  await expect(column_bar).toBeVisible();
  expect((await saved_split(page))?.topLeftCell).toEqual({ row: 11, col: 4 });

  // Column A is at the right, so the leading panes are right of the vertical bar.
  const rows = await box_of(row_bar);
  const columns = await box_of(column_bar);
  const lead = { x: columns.x + columns.width + 20, y: rows.y - 10 };
  const trailing = { x: columns.x - 20, y: rows.y + rows.height + 10 };
  const lead_cell = await cell_at(page, lead);
  expect(lead_cell?.row).toBeLessThan(11);
  expect(lead_cell?.col).toBeLessThan(4);
  expect(await cell_at(page, trailing)).toMatchObject({ row: 11, col: 4 });
  // A chart across the bars shows in all four panes, mirrored with them.
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
    const sheet = grid.getActiveSheet();
    grid.setChart({
      id: "rtl-chart",
      kind: "column",
      anchor: { row: 2, col: 1, offsetX: 0, offsetY: 0, width: 560, height: 420 },
      series: [{ values: { sheet, start: { row: 1, col: 1 }, end: { row: 6, col: 1 } } }],
    });
  });
  for (const point of [
    { x: columns.x + columns.width + 12, y: rows.y - 8 },
    { x: columns.x - 12, y: rows.y - 8 },
    { x: columns.x + columns.width + 12, y: rows.y + rows.height + 8 },
    { x: columns.x - 12, y: rows.y + rows.height + 8 },
  ]) {
    await expect.poll(() => chart_at(page, point, "rtl-chart")).toBe(true);
  }
  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.removeChart("rtl-chart"));

  // The row bar spans the cells, which run from the right edge.
  const viewport = await box_of(page.locator(".sheetwrite-viewport").first());
  expect(rows.x + rows.width).toBeCloseTo(viewport.x + viewport.width, -1);

  // The wheel scrolls the active pane, the trailing one here, wherever the
  // pointer is; sideways, as the browser scrolls a right-to-left page, a
  // wheel to the left shows later columns.
  await page.mouse.move(lead.x, lead.y);
  await page.mouse.wheel(0, 400);
  await expect.poll(async () => (await cell_at(page, trailing))?.row).toBeGreaterThan(11);
  expect(await cell_at(page, lead)).toEqual(lead_cell);
  await page.mouse.move(trailing.x, trailing.y);
  await page.mouse.wheel(-300, 0);
  await expect.poll(async () => (await cell_at(page, trailing))?.col).toBeGreaterThan(4);

  // A click selects the cell under the pointer in each pane.
  for (const point of [lead, trailing]) {
    await page.mouse.click(point.x, point.y);
    const cell = await cell_at(page, point);
    expect(await selected_cell(page)).toEqual({ row: cell?.row, col: cell?.col });
  }

  // Dragging the vertical bar left widens the leading panes, which start at the right.
  const start = await saved_split(page);
  const y = columns.y + 10;
  await page.mouse.move(columns.x + columns.width / 2, y);
  await page.mouse.down();
  await page.mouse.move(columns.x + columns.width / 2 - 60, y, { steps: 4 });
  await page.mouse.up();
  expect((await saved_split(page))?.x).toBeCloseTo((start?.x ?? 0) + 60, 0);
  const moved = await box_of(column_bar);
  expect(moved.x).toBeCloseTo(columns.x - 60, 0);

  // The keys scroll the active pane sideways in reading order: in the right
  // pane, Right Arrow goes back toward column A and Left Arrow on past the bar.
  const right_pane = { x: moved.x + moved.width + 12, y: rows.y - 10 };
  const left_pane = { x: moved.x - 12, y: rows.y - 10 };
  await page.mouse.click(right_pane.x, right_pane.y);
  const clicked = await selected_cell(page);
  const before_keys = await cell_at(page, left_pane);
  for (let step = 0; step < 12; step++) await page.keyboard.press("ArrowLeft");
  await nextFrames(page);
  const moved_to = await selected_cell(page);
  expect(moved_to?.row).toBe(clicked?.row);
  expect(moved_to?.col).toBeGreaterThan((clicked?.col ?? 0) + 8);
  // The right pane scrolled to show it; the left pane stayed.
  const viewport_box = await box_of(page.locator(".sheetwrite-viewport").first());
  const shown: number[] = [];
  for (let x = right_pane.x; x < viewport_box.x + viewport_box.width; x += 16) {
    const cell = await cell_at(page, { x, y: right_pane.y });
    if (cell) shown.push(cell.col);
  }
  expect(shown).toContain(moved_to?.col);
  expect(await cell_at(page, left_pane)).toEqual(before_keys);

  // A double-click removes the vertical bar.
  await column_bar.dblclick({ position: { x: 3, y: 10 } });
  await expect(column_bar).toBeHidden();
  expect((await saved_split(page))?.x).toBe(0);
});

test("the fill handle shows only while the active cell's corner shows in its pane", async ({
  page,
}) => {
  await open(page);
  await select(page, "E12");
  await (await split_button(page)).click();
  await expect(page.locator('.sheetwrite-split-bar[data-axis="rows"]')).toBeVisible();
  const handle = page.locator(".sheetwrite-fill-handle");
  await expect(handle).toBeVisible();

  // Scrolled out of the bottom pane, E12 shows in no pane, and neither does its handle.
  const { bottom_right } = await panes(page);
  await page.mouse.move(bottom_right.x, bottom_right.y);
  // A little: the corner would land in the top pane, which shows rows above E12.
  await page.mouse.wheel(0, 120);
  await expect.poll(async () => (await cell_at(page, bottom_right))?.row).toBeGreaterThan(11);
  await nextFrames(page);
  await expect(handle).toBeHidden();
});
