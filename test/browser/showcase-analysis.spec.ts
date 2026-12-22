import type { Page } from "@playwright/test";

import type { CellScalar, Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteAnalysisGrid?: Grid;
  }
}

const SUMMARY = "summary";
const PIVOT = "revenue-by-month";
const CHART = "revenue-trend";
/** The story's dip: EMEA in its price-change month. */
const DIP_REGION = "EMEA";
/** Its month's label: the serial of 1 March 2026, as the Month column holds each month's first day. */
const DIP_MONTH = Date.UTC(2026, 2, 1) / 86_400_000 + 25_569;
const REVENUE_INCREASE = 50_000;
/** A chart about as wide as the docs figure workbook, in a window that shows all of it. */
const WIDE_CHART = { width: 1_200, height: 420 };
const WIDE_VIEWPORT = { width: 1_920, height: 1_080 };

async function open(page: Page) {
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
}

/** The pivot's value for one month and region, found by its labels, not its position. */
function pivot_value(page: Page, month: number, region: string) {
  return page.evaluate(
    ([sheet, id, row_label, col_label]) => {
      const result = window.__sheetwriteAnalysisGrid?.getPivotResult(sheet, id);
      if (!result || result.status !== "ok") return null;
      const at = (row: number, col: number) => result.cells[row * result.cols + col];
      // Column labels and value captions share the header rows: search them all.
      let col = -1;
      for (let c = result.labelCols; c < result.cols; c++) {
        for (let r = 0; r < result.headerRows; r++) if (at(r, c) === col_label) col = c;
      }
      let row = -1;
      for (let r = result.headerRows; r < result.rows; r++) {
        if (at(r, result.labelCols - 1) === row_label) row = r;
      }
      return row < 0 || col < 0 ? null : Number(at(row, col));
    },
    [SUMMARY, PIVOT, month, region] as const,
  );
}

function charts(page: Page) {
  return page.evaluate((sheet) => window.__sheetwriteAnalysisGrid?.getCharts(sheet) ?? [], SUMMARY);
}

const chart = (page: Page) => page.getByRole("group", { name: /Revenue by region/ });
const chart_image = (page: Page) => chart(page).getByRole("img", { name: /Revenue by region/ });
const chart_objects = (page: Page) => page.locator('[aria-roledescription="chart"]');

test("editing an order moves its pivot total and redraws the chart", async ({ page }) => {
  await open(page);
  // One series per region, named from the pivot's region labels. A PivotChart
  // draws its series once the pivot views load, after the page is ready.
  const description = () => chart_image(page).locator("desc").textContent();
  for (const region of ["Americas", "APAC", DIP_REGION, "LATAM"]) {
    await expect.poll(description).toContain(`${region} (`);
  }
  const before = (await pivot_value(page, DIP_MONTH, DIP_REGION)) ?? 0;
  expect(before).toBeGreaterThan(0);
  const drawn_before = await chart_image(page).innerHTML();

  await page.getByRole("button", { name: "Go to the order" }).click();
  const revenue = Number(await page.getByRole("textbox", { name: "Formula bar" }).inputValue());
  await page.keyboard.type(String(revenue + REVENUE_INCREASE));
  await page.keyboard.press("Enter");
  await expect
    .poll(() => pivot_value(page, DIP_MONTH, DIP_REGION))
    .toBeCloseTo(before + REVENUE_INCREASE, 6);
  await page.getByRole("tab", { name: "Summary" }).click();
  await expect.poll(() => chart_image(page).innerHTML()).not.toBe(drawn_before);
});

test("the Quarterly mix groups dates by year and quarter, shares each channel's revenue, and has a PivotChart", async ({
  page,
}) => {
  await open(page);
  const mix = await page.evaluate(() => {
    const grid = window.__sheetwriteAnalysisGrid;
    const result = grid?.getPivotResult("mix", "quarterly-mix");
    if (!grid || result?.status !== "ok") return null;
    const row = (index: number) =>
      result.cells.slice(index * result.cols, (index + 1) * result.cols);
    return {
      // The Region report filter's row, then the tabular header with the grouped fields' names.
      filter: row(0).slice(0, 2),
      header: row(result.headerRows - 1).slice(0, 2),
      grandTotal: row(result.rows - 1).slice(result.labelCols),
      charts: grid.getCharts("mix").map((chart) => chart.pivot),
    };
  });
  expect(mix?.filter).toEqual(["Region", "(All)"]);
  expect(mix?.header).toEqual(["Year", "Quarter"]);
  // % of Column Total: each channel's quarters add up to all of its revenue.
  expect(mix?.grandTotal).toHaveLength(4);
  for (const share of mix?.grandTotal ?? []) expect(share).toBeCloseTo(1, 10);
  expect(mix?.charts).toEqual(["quarterly-mix"]);
});

test("filtering the pivot's first month leaves the chart every kept month and no total", async ({
  page,
}) => {
  await open(page);
  // Keep every month but the first, as the Month filter does when it is unchecked.
  const kept = await page.evaluate(
    ([sheet, id]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      const pivot = grid?.getPivots(sheet).find((entry) => entry.id === id);
      const result = grid?.getPivotResult(sheet, id);
      if (!grid || !pivot || result?.status !== "ok") throw new Error(`Pivot ${id} is missing`);
      const label_col = result.labelCols - 1;
      // The last row is the grand total.
      const months: CellScalar[] = [];
      for (let row = result.headerRows; row < result.rows - 1; row++) {
        months.push(result.cells[row * result.cols + label_col] ?? null);
      }
      const field = pivot.rows[0] ?? -1;
      grid.setPivot({ ...pivot, filters: [{ field, values: months.slice(1) }] }, sheet);
      return months.length - 1;
    },
    [SUMMARY, PIVOT] as const,
  );

  // Each region plots one point per kept month: none is lost and the total is not one.
  const counts = async () => {
    const description = (await chart_image(page).locator("desc").textContent()) ?? "";
    return [...description.matchAll(/\((\d+) points?\)/gu)].map((match) => Number(match[1]));
  };
  await expect.poll(counts).toEqual([kept, kept, kept, kept]);

  // The value axis stops below the smallest region's grand total, so no total is drawn.
  const smallest_total = await page.evaluate(
    ([sheet, id]) => {
      const result = window.__sheetwriteAnalysisGrid?.getPivotResult(sheet, id);
      if (result?.status !== "ok") return 0;
      const totals = result.cells
        .slice((result.rows - 1) * result.cols + result.labelCols)
        .map(Number);
      return Math.min(...totals);
    },
    [SUMMARY, PIVOT] as const,
  );
  const axis_values = await chart_image(page)
    .locator(".sheetwrite-chart-value-axis text")
    .allTextContents();
  const top = Math.max(...axis_values.map((text) => Number(text.replace(/[^\d.-]/gu, ""))));
  expect(top).toBeGreaterThan(0);
  expect(top).toBeLessThan(smallest_total);
});

test("a selected chart moves with the arrow keys, deletes from its menu, stays at its cells on focus, and undo works", async ({
  page,
}) => {
  await open(page);
  const anchor = async () => (await charts(page)).find((entry) => entry.id === CHART)?.anchor;
  const start = await anchor();
  await chart(page).click();
  await page.keyboard.press("ArrowRight");
  await expect.poll(async () => (await anchor())?.offsetX).toBe((start?.offsetX ?? 0) + 1);
  await page.keyboard.press("ControlOrMeta+z");
  await expect.poll(anchor).toEqual(start);

  // The chart's context menu deletes it, focus stays in the grid, and undo
  // brings it back.
  await chart(page).click({ button: "right" });
  const menu = page.locator(".sheetwrite-context-menu");
  await expect(menu.getByText("Edit chart")).toBeVisible();
  await menu.getByText("Delete chart").click();
  await expect(chart_objects(page)).toHaveCount(0);
  await expect
    .poll(() => page.evaluate(() => document.activeElement?.closest(".sheetwrite") != null))
    .toBe(true);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(chart_objects(page)).toHaveCount(1);

  // Narrow enough that the chart runs past the grid's right edge. Focus and
  // scrollIntoView, as keyboard users and find-in-page do, must not slide the
  // chart away from its anchor cell.
  await page.setViewportSize({ width: 1100, height: 900 });
  const box = chart(page);
  const before = await box.boundingBox();
  await box.evaluate((element) => {
    element.focus();
    element.scrollIntoView({ inline: "end" });
  });
  expect((await box.boundingBox())?.x).toBe(before?.x);
});

/** Pixels two boxes may share at their edges and still count as apart. */
const EDGE_SLACK = 1;
/** Least room between two chart buttons, so a finger tells them apart. */
const TARGET_SPACING = 8;
/** Pixels between the points tried for a press on a chart, clear of its edges and handles. */
const PRESS_STEP = 40;

/** Move the PivotChart to `anchor`, keeping the rest of it, and select it by a press or a tap. */
async function select_chart_at(
  page: Page,
  anchor: { col: number; row?: number; width?: number; height?: number },
  how: "click" | "tap",
): Promise<void> {
  await page.evaluate(
    ([sheet, id, next]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      const current = grid?.getCharts(sheet).find((entry) => entry.id === id);
      if (!grid || !current) throw new Error(`Chart ${id} is missing`);
      grid.selectChart(null, sheet);
      const moved = { ...current.anchor, offsetX: 0, ...next };
      grid.setChart({ ...current, anchor: moved }, sheet);
      grid.scrollToCell({ sheet, row: moved.row, col: moved.col });
    },
    [SUMMARY, CHART, anchor] as const,
  );
  const frame = page.locator(`[data-chart-id="${CHART}"]`);
  await nextFrames(page);
  await page
    .locator(".sheetwrite-viewport")
    .first()
    .evaluate((element) => element.scrollIntoView());
  await nextFrames(page);
  // A point of the drawing on screen that no slicer or button covers.
  const point = await frame.evaluate((element, step) => {
    const { left, top, right, bottom } = element.getBoundingClientRect();
    for (let y = Math.max(top, 0) + step; y < Math.min(bottom, innerHeight); y += step) {
      for (let x = Math.max(left, 0) + step; x < Math.min(right, innerWidth); x += step) {
        const hit = document.elementFromPoint(x, y);
        if (hit?.closest(".sheetwrite-object-host") && element.contains(hit)) return { x, y };
      }
    }
    return null;
  }, PRESS_STEP);
  if (!point) throw new Error("The chart must show on screen");
  if (how === "tap") await page.touchscreen.tap(point.x, point.y);
  else await page.mouse.click(point.x, point.y);
  await expect(frame).toHaveAttribute("data-selected");
}

/**
 * Expect the selected chart's buttons and field buttons in full view, inside
 * the window, apart from each other, and its own buttons clear of its field
 * buttons, title and legend, as Excel puts them outside the chart.
 */
async function expect_chart_buttons_clear(page: Page): Promise<void> {
  await nextFrames(page);
  const found = await page.locator(`[data-chart-id="${CHART}"]`).evaluate((frame) => {
    const box = (node: Element) => {
      const { left, top, right, bottom } = node.getBoundingClientRect();
      return { left, top, right, bottom };
    };
    const buttons = [
      ...frame.querySelectorAll(
        ".sheetwrite-object-elements, .sheetwrite-object-edit, .sheetwrite-chart-field",
      ),
    ]
      .filter((button) => button.checkVisibility())
      .map((button) => {
        const pane = frame.parentElement?.getBoundingClientRect();
        const { left, top, right, bottom } = box(button);
        // Nothing clips or covers the button where a press lands.
        const hit = document.elementFromPoint((left + right) / 2, (top + bottom) / 2);
        return {
          label: button.textContent || button.getAttribute("aria-label"),
          left,
          top,
          right,
          bottom,
          isOwn: !button.classList.contains("sheetwrite-chart-field"),
          isShown:
            hit !== null &&
            button.contains(hit) &&
            pane !== undefined &&
            left >= Math.max(0, pane.left) &&
            top >= Math.max(0, pane.top) &&
            right <= Math.min(innerWidth, pane.right) &&
            bottom <= Math.min(innerHeight, pane.bottom),
        };
      });
    const parts = [
      ...frame.querySelectorAll(
        ".sheetwrite-chart-field, .sheetwrite-chart-title, .sheetwrite-chart-legend",
      ),
    ].map((part) => ({ name: part.textContent?.trim().slice(0, 20), ...box(part) }));
    return { buttons, parts };
  });
  const where = JSON.stringify(found);
  type Box = { left: number; top: number; right: number; bottom: number };
  const apart = (one: Box, other: Box, room: number) =>
    one.right + room <= other.left + EDGE_SLACK ||
    other.right + room <= one.left + EDGE_SLACK ||
    one.bottom + room <= other.top + EDGE_SLACK ||
    other.bottom + room <= one.top + EDGE_SLACK;
  expect(found.buttons.filter((button) => button.isOwn).length, where).toBeGreaterThan(0);
  expect(found.parts.length, where).toBeGreaterThan(0);
  for (const [at, button] of found.buttons.entries()) {
    expect(button.isShown, `${button.label} in full view: ${where}`).toBe(true);
    for (const other of found.buttons.slice(at + 1)) {
      const is_apart = apart(button, other, TARGET_SPACING);
      expect(is_apart, `${button.label} beside ${other.label}: ${where}`).toBe(true);
    }
    if (!button.isOwn) continue;
    for (const part of found.parts) {
      expect(apart(button, part, 0), `${button.label} over ${part.name}: ${where}`).toBe(true);
    }
  }
}

test("a selected PivotChart's buttons sit outside it, clear of its field buttons, wherever it is", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await open(page);
  // As the showcase places it, past the right edge of the cells; with room on its right; at the first column.
  for (const anchor of [{ col: 6 }, { col: 2 }, { col: 0 }]) {
    await select_chart_at(page, anchor, "click");
    await expect_chart_buttons_clear(page);
  }
});

test("a PivotChart at the edge of the cells shown keeps its field buttons whole while it shows, and takes them out of view with it", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await open(page);
  const frame = page.locator(`[data-chart-id="${CHART}"]`);
  // `open` waits for the story's controls, which can come before the grid draws its PivotChart.
  await expect(frame.locator(".sheetwrite-chart-field").first()).toBeAttached();
  // The page fits the sheet to its window until the reader first works in
  // it, and would fit it again around the chart moved below: a scroll over
  // the cells ends that.
  const cells = await page.locator(".sw-showcase__demo canvas").first().boundingBox();
  if (!cells) throw new Error("The grid has no canvas");
  await page.mouse.move(cells.x + 60, cells.y + 60);
  await page.mouse.wheel(0, 1);
  await nextFrames(page);
  // The pane the chart is in at row 0, column 0; each step measures it, not the chart's element.
  const pane_name = await frame.evaluate((element) => element.parentElement?.dataset.pane);
  const pane = page.locator(`.sheetwrite-object-pane[data-pane="${pane_name}"]`);
  // How far of the chart the pane shows past its left or top: a strip
  // narrower than its field buttons, as a docked PivotTable Fields pane
  // leaves it at 1440 px, or none.
  for (const [side, shown] of [
    ["right", 30],
    ["bottom", 30],
    ["right", -2],
    ["bottom", -2],
  ] as const) {
    const size = await pane.evaluate((element) => element.getBoundingClientRect().toJSON());
    await page.evaluate(
      ([sheet, id, edge, strip, { width, height }]) => {
        const grid = window.__sheetwriteAnalysisGrid;
        const current = grid?.getCharts(sheet).find((entry) => entry.id === id);
        if (!grid || !current) throw new Error(`Chart ${id} is missing`);
        grid.scrollToCell({ sheet, row: 0, col: 0 });
        // An anchor is in the sheet's pixels and the pane in the screen's:
        // the showcase opens zoomed out to fit its sheet.
        const zoom = grid.getZoom();
        const anchor =
          edge === "right"
            ? { row: 0, col: 0, offsetX: (width - strip) / zoom, offsetY: 0 }
            : { row: 0, col: 0, offsetX: 0, offsetY: (height - strip) / zoom };
        grid.setChart({ ...current, anchor: { ...current.anchor, ...anchor } }, sheet);
      },
      [SUMMARY, CHART, side, shown, size] as const,
    );
    await nextFrames(page);
    const buttons = await pane.evaluate((element, id) => {
      const pane = element.getBoundingClientRect();
      const chart = element.querySelector(`[data-chart-id="${id}"]`);
      if (!chart) throw new Error(`Chart ${id} left its pane`);
      return [...chart.querySelectorAll(".sheetwrite-chart-field")].map((button) => {
        const box = button.getBoundingClientRect();
        return {
          whole:
            box.left >= pane.left - 1 &&
            box.right <= pane.right + 1 &&
            box.top >= pane.top - 1 &&
            box.bottom <= pane.bottom + 1,
          hidden:
            box.left >= pane.right - 1 ||
            box.right <= pane.left + 1 ||
            box.top >= pane.bottom - 1 ||
            box.bottom <= pane.top + 1,
        };
      });
    }, CHART);
    const where = `${side} ${shown}: ${JSON.stringify(buttons)}`;
    expect(buttons.length, where).toBeGreaterThan(0);
    for (const button of buttons) {
      expect(shown > 0 ? button.whole : button.hidden, where).toBe(true);
    }
  }
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("a tapped PivotChart's buttons stay in view and clear of its field buttons, even when it fills the cells", async ({
    page,
  }) => {
    // A phone shows the story one step at a time, so the order button `open` waits for is not there yet.
    await page.goto("/showcases/analysis/");
    await expect(chart_objects(page)).toHaveCount(1, { timeout: 30_000 });
    for (const width of [390, 320]) {
      await page.setViewportSize({ width, height: 844 });
      for (const scheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.evaluate((theme) => {
          document.documentElement.dataset.theme = theme;
        }, scheme);
        for (const anchor of [{ col: 0 }, { col: 0, row: 0, width: 360, height: 2_000 }]) {
          await test.step(`${width} px, ${scheme}, ${JSON.stringify(anchor)}`, async () => {
            await select_chart_at(page, anchor, "tap");
            await expect_chart_buttons_clear(page);
          });
        }
      }
    }
  });
});

test("the Chart menu inserts the picked kind", async ({ page }) => {
  await open(page);
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill("A2:C8");
  await name_box.press("Enter");
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Insert" }).click();
  // A2 is in the pivot, so PivotChart and its "PivotChart options" show too.
  await ribbon.getByRole("button", { name: "Chart options", exact: true }).click();
  await page.getByRole("menuitem", { name: "Pie" }).click();
  await expect
    .poll(async () => (await charts(page)).map((entry) => entry.kind))
    .toEqual(["line", "pie"]);
  await expect(chart_objects(page)).toHaveCount(2);
});

test("Insert › PivotTable reads the current region of one cell, as Excel's dialog shows it", async ({
  page,
}) => {
  await open(page);
  await page.getByRole("tab", { name: /^Orders/ }).click();
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill("D5");
  await name_box.press("Enter");
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Insert" }).click();
  await ribbon.getByRole("button", { name: "PivotTable", exact: true }).click();

  const dialog = page.getByRole("dialog", { name: "PivotTable" });
  await expect(dialog.getByRole("textbox", { name: "Table/Range" })).toHaveValue(
    /^Orders!\$A\$1:\$J\$\d{3,}$/,
  );
  await expect(
    dialog.getByRole("checkbox", { name: "Add this data to the Data Model" }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "OK" }).click();

  await expect(page.locator(".sheetwrite-panel-title")).toHaveText("PivotTable Fields");
  // The new sheet sits to the left of Orders, the sheet that was active.
  const names = await page.evaluate(() =>
    window.__sheetwriteAnalysisGrid?.store.getWorkbook().sheets.map((sheet) => sheet.name),
  );
  expect(names?.slice(0, 2)).toEqual(["Sheet4", "Orders"]);
});

test("a pivot by day grows the Summary sheet instead of showing #SPILL!", async ({ page }) => {
  await open(page);
  const outcome = await page.evaluate(
    ([sheet, id]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      const pivot = grid?.getPivots(sheet).find((candidate) => candidate.id === id);
      if (!grid || !pivot) return null;
      // Field 1 is the order date: one row per day, more than Summary's rows.
      grid.setPivot({ ...pivot, rows: [1] }, sheet);
      const result = grid.getPivotResult(sheet, id);
      const rows = grid.store.getWorkbook().sheets.find((entry) => entry.id === sheet)?.rowCount;
      return { status: result?.status, needed: result?.rows ?? 0, rows: rows ?? 0 };
    },
    [SUMMARY, PIVOT] as const,
  );
  expect(outcome?.status).toBe("ok");
  expect(outcome?.rows).toBeGreaterThanOrEqual(outcome?.needed ?? Number.POSITIVE_INFINITY);
});

test("a wide bar PivotChart keeps its value-axis labels apart", async ({ page }) => {
  await page.setViewportSize(WIDE_VIEWPORT);
  await open(page);
  await page.evaluate(
    ([sheet, id, pivot, size]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      const current = grid?.getCharts(sheet).find((entry) => entry.id === id);
      if (!grid || !current) throw new Error(`Chart ${id} is missing`);
      const anchor = { ...current.anchor, width: size.width, height: size.height };
      grid.setChart({ ...current, kind: "bar", pivot, series: [], anchor }, sheet);
    },
    [SUMMARY, CHART, PIVOT, WIDE_CHART] as const,
  );
  const image = page.getByRole("img", { name: /Revenue by region \(Bar chart\)/ });
  await expect(image.locator(".sheetwrite-chart-bar").first()).toBeAttached();

  const labels = await image.locator(".sheetwrite-chart-value-axis text").evaluateAll((nodes) =>
    nodes
      .map((node) => node.getBoundingClientRect())
      .map((box) => ({ left: box.left, right: box.right }))
      .sort((first, second) => first.left - second.left),
  );
  expect(labels.length).toBeGreaterThan(2);
  labels.slice(1).forEach((label, index) => {
    expect(label.left).toBeGreaterThanOrEqual(labels[index]?.right ?? Number.POSITIVE_INFINITY);
  });
});

test("a chart and a PivotChart sit on the grid's themed background", async ({ page }) => {
  await open(page);
  await page.evaluate(
    ([sheet, id, pivot]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      const current = grid?.getCharts(sheet).find((entry) => entry.id === id);
      if (!grid || !current) throw new Error(`Chart ${id} is missing`);
      const anchor = { ...current.anchor, row: current.anchor.row + 20 };
      grid.setChart(
        { ...current, id: "pivot-chart", kind: "column", pivot, series: [], anchor },
        sheet,
      );
    },
    [SUMMARY, CHART, PIVOT] as const,
  );
  await expect(chart_objects(page)).toHaveCount(2);

  /** The grid's effective background and text colour, and what each chart computes. */
  const colors = () =>
    page.evaluate(() => {
      const probe = document.createElement("span");
      document.body.append(probe);
      const resolve = (color: string | undefined) => {
        probe.style.color = color ?? "";
        return getComputedStyle(probe).color;
      };
      const effective = window.__sheetwriteAnalysisGrid?.getEffectiveTheme();
      const grid = { bg: resolve(effective?.bg), fg: resolve(effective?.fg) };
      probe.remove();
      const charts = [...document.querySelectorAll('[aria-roledescription="chart"]')].map(
        (frame) => {
          const style = getComputedStyle(frame);
          return { bg: style.backgroundColor, fg: style.color };
        },
      );
      return { grid, charts };
    });

  // The showcase themes its grid from the site's tokens and follows the site's
  // scheme. rgb(11, 11, 12) is the stylesheet's dark default, which the charts kept before.
  let previous_background = "rgb(11, 11, 12)";
  for (const scheme of ["light", "dark"]) {
    await page.evaluate((color_scheme) => {
      document.documentElement.dataset.theme = color_scheme;
    }, scheme);
    await expect.poll(async () => (await colors()).grid.bg).not.toBe(previous_background);
    const site = await colors();
    expect(site.grid.bg).not.toBe("rgb(11, 11, 12)");
    expect(site.charts).toEqual([site.grid, site.grid]);
    previous_background = site.grid.bg;
  }

  for (const [theme, computed] of [
    [
      { bg: "#101828", fg: "#e5e7eb" },
      { bg: "rgb(16, 24, 40)", fg: "rgb(229, 231, 235)" },
    ],
    [
      { bg: "#fdf6e3", fg: "#1f2937" },
      { bg: "rgb(253, 246, 227)", fg: "rgb(31, 41, 55)" },
    ],
  ] as const) {
    await page.evaluate((palette) => window.__sheetwriteAnalysisGrid?.setTheme(palette), theme);
    const themed = await colors();
    expect(themed.grid).toEqual(computed);
    expect(themed.charts).toEqual([themed.grid, themed.grid]);
  }
});

test("the note card and context menu that load after a theme switch keep the grid's theme", async ({
  page,
}) => {
  // Both load on first use and seed the grid's widget theme, which the charts
  // paint with: hold their code until the theme has changed.
  const release = Promise.withResolvers<void>();
  const lazy_ui = /\/(?:note-popover|context-menu)[.-][^/]*\.js$/;
  await page.route(lazy_ui, async (route) => {
    await release.promise;
    await route.continue();
  });
  await open(page);
  await expect(chart_objects(page).first()).toBeVisible();
  await page.evaluate((palette) => window.__sheetwriteAnalysisGrid?.setTheme(palette), {
    bg: "#101828",
    fg: "#e5e7eb",
  });

  const arrived = Promise.all([
    page.waitForResponse(/\/note-popover[.-][^/]*\.js$/),
    page.waitForResponse(/\/context-menu[.-][^/]*\.js$/),
  ]);
  release.resolve();
  await arrived;
  // On a cell of the pivot: the sheet opens zoomed to fit, with the chart over the grid's centre.
  await page
    .locator(".sheetwrite-scroller")
    .first()
    .click({ button: "right", position: { x: 150, y: 80 } });
  await expect(page.locator(".sheetwrite-context-menu").first()).toBeVisible();
  await page.keyboard.press("Escape");
  await nextFrames(page);

  const frame = await chart_objects(page)
    .first()
    .evaluate((element) => {
      const style = getComputedStyle(element);
      return { bg: style.backgroundColor, fg: style.color };
    });
  expect(frame).toEqual({ bg: "rgb(16, 24, 40)", fg: "rgb(229, 231, 235)" });
});
