import type { Browser, Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import type { ChartDefinition } from "../../packages/core/src/types/chart.js";
import { expect, nextFrames, siteUrl, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
  }
}

// Screenshot assertions for chart types on the spreadsheet showcase: each
// chart at 1440 in both themes and at 390, the phone layout.

/** The widget font of the spreadsheet showcase (docs/src/styles/tokens.css). */
const SHOWCASE_FONT = '13px "Instrument Sans Variable"';
const BOOT_TIMEOUT_MS = 40_000;
/**
 * The share of pixels a screenshot may differ by: antialiasing at glyph and
 * curve edges, never a changed size, colour or state.
 */
const MAX_DIFF_PIXEL_RATIO = 0.002;
/** The first row of the data the charts plot, under the showcase's own table. */
const DATA_ROW = 43;

const LOOKS = [
  { width: 1_440, height: 900, theme: "light", chartWidth: 470 },
  { width: 1_440, height: 900, theme: "dark", chartWidth: 470 },
  { width: 390, height: 844, theme: "light", chartWidth: 340 },
] as const;

type Look = (typeof LOOKS)[number];

/** A chart to shoot: its id, kind and the fields past its series. */
type ChartCase = readonly [
  id: string,
  kind: ChartDefinition["kind"],
  fields: Partial<ChartDefinition>,
];

const CHARTS: readonly ChartCase[] = [
  ["stacked-column-labels", "column", { grouping: "stacked", dataLabels: { value: true } }],
  ["percent-bar-right", "bar", { grouping: "percentStacked", legend: "right" }],
  ["stacked-area", "area", { grouping: "stacked" }],
  ["percent-line", "line", { grouping: "percentStacked" }],
];

/**
 * The spreadsheet showcase in one width and theme, its webfont in the
 * cache: the site loads it with `font-display: optional`, so the page is
 * opened twice and the second load draws with it from the start.
 */
async function open_showcase(browser: Browser, look: Look): Promise<Page> {
  const touch = look.width < 600;
  const context = await browser.newContext({
    baseURL: siteUrl(),
    viewport: { width: look.width, height: look.height },
    colorScheme: look.theme,
    hasTouch: touch,
    isMobile: touch,
  });
  await context.addInitScript(
    (theme) => localStorage.setItem("sheetwrite-theme", theme),
    look.theme,
  );
  const page = await context.newPage();
  for (let load = 0; load < 2; load++) {
    await page.goto("/showcases/spreadsheet/");
    await page.evaluate((font) => document.fonts.load(font), SHOWCASE_FONT);
  }
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteSpreadsheetGrid !== undefined), {
      timeout: BOOT_TIMEOUT_MS,
    })
    .toBe(true);
  return page;
}

/** Two quarters' series, North and South, below the showcase's table. */
async function seed_data(page: Page): Promise<void> {
  await page.evaluate((first) => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (grid === undefined) throw new Error("the showcase grid is not mounted");
    const sheet = grid.getActiveSheet();
    const rows = [
      ["", "North", "South"],
      ["Q1", 4, 3],
      ["Q2", 6, 5],
      ["Q3", 5, 2],
      ["Q4", 8, 6],
    ];
    grid.applyTransaction({
      patches: rows.flatMap((row, r) =>
        row.map((value, col) => ({
          op: "set" as const,
          addr: { sheet, row: first + r, col },
          value: { kind: "literal" as const, value },
        })),
      ),
    });
  }, DATA_ROW);
}

test.describe("charts look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const look of LOOKS) {
    const tag = `${look.width}-${look.theme}`;

    test(`stacked and 100% stacked types, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await seed_data(page);
      for (const [id, kind, fields] of CHARTS) {
        await page.evaluate(
          ({ id, kind, fields, first, width }) => {
            const grid = window.__sheetwriteSpreadsheetGrid;
            if (grid === undefined) throw new Error("the showcase grid is not mounted");
            const sheet = grid.getActiveSheet();
            const range = (r0: number, c0: number, r1: number, c1: number) => ({
              sheet,
              start: { row: r0, col: c0 },
              end: { row: r1, col: c1 },
            });
            const series = [1, 2].map((col) => ({
              nameRange: range(first, col, first, col),
              values: range(first + 1, col, first + 4, col),
              categories: range(first + 1, 0, first + 4, 0),
            }));
            grid.setChart({
              id,
              kind,
              series,
              ...fields,
              anchor: { row: 1, col: 0, offsetX: 0, offsetY: 0, width, height: 230 },
            });
            grid.scrollToCell({ sheet, row: 1, col: 0 });
          },
          { id, kind, fields, first: DATA_ROW, width: look.chartWidth },
        );
        const chart = page.locator(`.sheetwrite-object[data-chart-id="${id}"]`);
        await expect(chart.locator("svg")).toBeVisible();
        await nextFrames(page);
        await expect(chart).toHaveScreenshot(`${id}-${tag}.png`, {
          animations: "disabled",
          maxDiffPixelRatio: MAX_DIFF_PIXEL_RATIO,
        });
        await page.evaluate((id) => window.__sheetwriteSpreadsheetGrid?.removeChart(id), id);
      }
      await page.context().close();
    });
  }
});
