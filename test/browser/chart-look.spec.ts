import type { Browser, Locator, Page } from "@playwright/test";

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
const SHOWCASE_FONT = '13px "Archivo"';
const BOOT_TIMEOUT_MS = 40_000;
/**
 * The share of pixels a screenshot may differ by: antialiasing at glyph and
 * curve edges, never a changed size, colour or state.
 */
const MAX_DIFF_PIXEL_RATIO = 0.002;
/** The first row of the data the charts plot, under the showcase's own table. */
const DATA_ROW = 43;
/** The first column of the same series with negative values, beside them. */
const NEGATIVE_COLUMN = 4;
/** The first column of the series with a share on another scale, for combo charts. */
const COMBO_COLUMN = 8;
/** The first column of six categories' scores, for radar charts. */
const RADAR_COLUMN = 13;
/** The categories of every block but the radar's. */
const QUARTERS = 4;
/** The categories of the radar block. */
const RADAR_CATEGORIES = 6;

const LOOKS = [
  { width: 1_440, height: 900, theme: "light", chartWidth: 470 },
  { width: 1_440, height: 900, theme: "dark", chartWidth: 470 },
  { width: 390, height: 844, theme: "light", chartWidth: 240 },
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

/** Excel's combo charts: its presets and a custom one, a share on the secondary axis. */
const COMBO_CHARTS: readonly ChartCase[] = [
  [
    "combo-column-line-secondary",
    "column",
    { gapWidth: 150, overlap: 0, axes: { y2: { numberFormat: "0%" } } },
  ],
  ["combo-stacked-area-column", "area", { grouping: "stacked" }],
  ["combo-custom-right", "column", { legend: "right", axes: { y2Title: "Share" } }],
];
/** Excel's Radar with Markers and Filled Radar, as Insert › Radar makes them, and a Radar formatted. */
const RADAR_CHARTS: readonly ChartCase[] = [
  ["radar-markers", "radar", { legend: "top" }],
  ["radar-filled", "radar", { legend: "top", radarFilled: true }],
  [
    "radar-reverse-labels",
    "radar",
    { legend: "right", axes: { x: { reverse: true } }, dataLabels: { value: true } },
  ],
];
/** The series formats of the charts with more than North and South, or with their own, by series. */
const SERIES_FORMATS: Readonly<
  Record<string, readonly Partial<ChartDefinition["series"][number]>[]>
> = {
  "combo-column-line-secondary": [{}, {}, { kind: "line", secondaryAxis: true }],
  "combo-stacked-area-column": [{}, {}, { kind: "column" }],
  "combo-custom-right": [{}, { kind: "area" }, { kind: "line", marker: {}, secondaryAxis: true }],
  "radar-markers": [{ marker: {} }, { marker: {} }],
};

/** Format Axis › Label Position on charts with negative values. */
const LABEL_CHARTS: readonly ChartCase[] = [
  ["labels-low-bar", "bar", { axes: { y: { labelPosition: "low" } } }],
  [
    "labels-high-column",
    "column",
    { axes: { x: { labelPosition: "high" }, y: { labelPosition: "high" } } },
  ],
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

/**
 * Two quarters' series, North and South, below the showcase's table, the
 * same series with negative values beside them, larger ones with a share
 * for combo charts, and six categories' scores for radar charts.
 */
async function seed_data(page: Page): Promise<void> {
  await page.evaluate(
    ({ first, negative, combo, radar }) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (grid === undefined) throw new Error("the showcase grid is not mounted");
      const sheet = grid.getActiveSheet();
      const blocks: Array<[number, Array<Array<string | number>>]> = [
        [
          0,
          [
            ["", "North", "South"],
            ["Q1", 4, 3],
            ["Q2", 6, 5],
            ["Q3", 5, 2],
            ["Q4", 8, 6],
          ],
        ],
        [
          negative,
          [
            ["", "North", "South"],
            ["Q1", 4, -3],
            ["Q2", -2, 5],
            ["Q3", 5, -1],
            ["Q4", 3, 6],
          ],
        ],
        [
          combo,
          [
            ["", "North", "South", "Share"],
            ["Q1", 40, 30, 0.12],
            ["Q2", 60, 50, 0.18],
            ["Q3", 50, 70, 0.15],
            ["Q4", 80, 60, 0.25],
          ],
        ],
        [
          radar,
          [
            ["", "North", "South"],
            ["Speed", 4, 3],
            ["Power", 6, 5],
            ["Range", 5, 7],
            ["Cost", 8, 6],
            ["Comfort", 3, 4],
            ["Safety", 7, 5],
          ],
        ],
      ];
      grid.applyTransaction({
        patches: blocks.flatMap(([left, rows]) =>
          rows.flatMap((row, r) =>
            row.map((value, col) => ({
              op: "set" as const,
              addr: { sheet, row: first + r, col: left + col },
              value: { kind: "literal" as const, value },
            })),
          ),
        ),
      });
    },
    { first: DATA_ROW, negative: NEGATIVE_COLUMN, combo: COMBO_COLUMN, radar: RADAR_COLUMN },
  );
}

/** The id of the host that holds the copy of the chart being shot. */
const SHOT_HOST = "chart-look-shot";

/**
 * A copy of `chart` in a host fixed at the top left of the window, above
 * everything else, so its picture does not depend on where the chart sits on
 * the page: a change above the grid that moves the chart by part of a pixel
 * changes the antialiasing of every edge and glyph. The host takes the grid
 * root's classes and the chart's custom properties, font and colour, so the
 * copy draws with the same rules and tokens.
 */
async function fixed_copy(page: Page, chart: Locator): Promise<Locator> {
  await chart.evaluate((frame: HTMLElement, id: string) => {
    document.getElementById(id)?.remove();
    const host = document.createElement("div");
    host.id = id;
    host.className = frame.closest(".sheetwrite")?.className ?? "";
    const style = getComputedStyle(frame);
    for (const name of Array.from(style).filter((property) => property.startsWith("--"))) {
      host.style.setProperty(name, style.getPropertyValue(name));
    }
    Object.assign(host.style, {
      position: "fixed",
      inset: "0 auto auto 0",
      zIndex: "2147483647",
      font: style.font,
      color: style.color,
    });
    const copy = frame.cloneNode(true) as HTMLElement;
    copy.style.transform = "none";
    copy.style.position = "static";
    host.append(copy);
    document.body.append(host);
  }, SHOT_HOST);
  return page.locator(`#${SHOT_HOST} > .sheetwrite-object`);
}

/**
 * Each chart alone at the top of the sheet, plotting the block of `rows`
 * categories from column `left`, shot and removed.
 */
async function shoot_charts(
  page: Page,
  cases: readonly ChartCase[],
  left: number,
  look: Look,
  rows = QUARTERS,
): Promise<void> {
  const tag = `${look.width}-${look.theme}`;
  for (const [id, kind, fields] of cases) {
    const formats = SERIES_FORMATS[id] ?? [{}, {}];
    await page.evaluate(
      ({ id, kind, fields, formats, first, left, width, rows }) => {
        const grid = window.__sheetwriteSpreadsheetGrid;
        if (grid === undefined) throw new Error("the showcase grid is not mounted");
        const sheet = grid.getActiveSheet();
        const range = (r0: number, c0: number, r1: number, c1: number) => ({
          sheet,
          start: { row: r0, col: c0 },
          end: { row: r1, col: c1 },
        });
        const series = formats.map((format, index) => {
          const col = left + 1 + index;
          return {
            nameRange: range(first, col, first, col),
            values: range(first + 1, col, first + rows, col),
            categories: range(first + 1, left, first + rows, left),
            ...format,
          };
        });
        grid.setChart({
          id,
          kind,
          series,
          ...fields,
          anchor: { row: 1, col: 0, offsetX: 0, offsetY: 0, width, height: 230 },
        });
        grid.scrollToCell({ sheet, row: 1, col: 0 });
      },
      { id, kind, fields, formats, first: DATA_ROW, left, width: look.chartWidth, rows },
    );
    const chart = page.locator(`.sheetwrite-object[data-chart-id="${id}"]`);
    await expect(chart.locator("svg")).toBeVisible();
    await nextFrames(page);
    const shot = await fixed_copy(page, chart);
    await nextFrames(page);
    // Soft, so that one run shows every picture that changed.
    await expect.soft(shot).toHaveScreenshot(`${id}-${tag}.png`, {
      animations: "disabled",
      maxDiffPixelRatio: MAX_DIFF_PIXEL_RATIO,
    });
    await page.evaluate(
      ({ id, host }) => {
        document.getElementById(host)?.remove();
        window.__sheetwriteSpreadsheetGrid?.removeChart(id);
      },
      { id, host: SHOT_HOST },
    );
  }
}

test.describe("charts look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const look of LOOKS) {
    const tag = `${look.width}-${look.theme}`;

    test(`stacked and 100% stacked types, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await seed_data(page);
      await shoot_charts(page, CHARTS, 0, look);
      await page.context().close();
    });

    test(`axis label positions, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await seed_data(page);
      await shoot_charts(page, LABEL_CHARTS, NEGATIVE_COLUMN, look);
      await page.context().close();
    });

    test(`combo charts, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await seed_data(page);
      await shoot_charts(page, COMBO_CHARTS, COMBO_COLUMN, look);
      await page.context().close();
    });

    test(`radar charts, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await seed_data(page);
      await shoot_charts(page, RADAR_CHARTS, RADAR_COLUMN, look, RADAR_CATEGORIES);
      await page.context().close();
    });
  }
});
