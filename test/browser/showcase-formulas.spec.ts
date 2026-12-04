import type { Page } from "@playwright/test";

import {
  ANALYSIS_SHEET_ID,
  buildOrdersLedger,
  FORMULA_PANELS,
  LEDGER_YEAR,
  ORDER_ROWS,
  PLAYGROUND,
  REGIONS,
} from "../../docs/src/showcases/scenarios/formulas.js";
import { PEAK_MONTHS_OF_YEAR } from "../../docs/src/showcases/scenarios/orders-story.js";
import type { Grid } from "../../packages/core/src/types.js";
import { expect, siteUrl, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteFormulasGrid?: Grid;
  }
}

const ROUTE = siteUrl("/showcases/formulas/");
const LEDGER_MONTHS = 12;

function panel(id: string) {
  const found = FORMULA_PANELS.find((candidate) => candidate.id === id);
  if (!found) throw new Error(`Unknown panel ${id}`);
  return found;
}

/** Reads `rows` × `cols` resolved values from the Analysis sheet in the live Grid. */
async function read_block(page: Page, row: number, col: number, rows: number, cols: number) {
  return page.evaluate(
    ({ sheet, row, col, rows, cols }) => {
      const grid = window.__sheetwriteFormulasGrid;
      if (!grid) throw new Error("Formula Grid is not mounted");
      return Array.from({ length: rows }, (_, r) =>
        Array.from(
          { length: cols },
          (_, c) => grid.store.getCell({ sheet, row: row + r, col: col + c }).resolved,
        ),
      );
    },
    { sheet: ANALYSIS_SHEET_ID, row, col, rows, cols },
  );
}

/** Revenue per region straight from the generated ledger, independent of the engine. */
function region_revenue(apac_unit_factor = 1): Map<string, number> {
  const ledger = buildOrdersLedger();
  const totals = new Map<string, number>();
  for (let row = 0; row < ORDER_ROWS; row++) {
    const region = ledger.region[row]!;
    const units =
      region === "APAC"
        ? Math.round((ledger.units[row] ?? 0) * apac_unit_factor)
        : (ledger.units[row] ?? 0);
    totals.set(region, (totals.get(region) ?? 0) + units * (ledger.price[row] ?? 0));
  }
  return totals;
}

async function boot_formulas(page: Page): Promise<void> {
  await expect(page.getByTestId("formulas-promotion")).toBeEnabled({ timeout: 30_000 });
}

test("the full engine computes the dashboard and every panel follows one edit", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(ROUTE);
  await boot_formulas(page);

  // GROUPBY: one row per region (sorted) plus a total, equal to sums over the raw ledger.
  const region = panel("region");
  const expected = region_revenue();
  const block = await read_block(page, region.row, region.col, REGIONS.length + 1, 2);
  const by_region = new Map(block.map(([label, value]) => [String(label), value]));
  for (const name of REGIONS) expect(by_region.get(name)).toBe(expected.get(name));
  expect(by_region.get("Total")).toBe([...expected.values()].reduce((sum, value) => sum + value));

  // Every panel shows a result: an error at its anchor means the formula or its data are wrong.
  const failing: string[] = [];
  for (const candidate of FORMULA_PANELS) {
    const anchor = (await read_block(page, candidate.row, candidate.col, 1, 1))[0]?.[0];
    if (typeof anchor === "string" && anchor.startsWith("#")) {
      failing.push(`${candidate.id}: ${anchor}`);
    }
  }
  expect(failing).toEqual([]);

  // The monthly panel shows the story: its best month falls in the Q4 peak.
  // Months are date serials, as in Excel: days since 1899-12-30.
  const monthly = panel("monthly");
  const months = await read_block(page, monthly.row, monthly.col, LEDGER_MONTHS, 2);
  const [best_month] = [...months].sort((a, b) => Number(b[1]) - Number(a[1]));
  const peak_months = PEAK_MONTHS_OF_YEAR.map(
    (month) => (Date.UTC(LEDGER_YEAR, month, 1) - Date.UTC(1899, 11, 30)) / 86_400_000,
  );
  expect(peak_months).toContain(Number(best_month?.[0]));

  // The APAC promotion is one transaction; GROUPBY and the A11# spill reference follow it.
  const top = panel("top");
  const best = panel("best");
  await page.getByTestId("formulas-promotion").click();
  await expect(page.getByTestId("formulas-recalc")).toContainText("APAC promotion");
  const promoted = region_revenue(1.2);
  const after = new Map(
    (await read_block(page, region.row, region.col, REGIONS.length + 1, 2)).map(
      ([label, value]) => [String(label), value],
    ),
  );
  expect(after.get("APAC")).toBe(promoted.get("APAC"));
  expect(after.get("EMEA")).toBe(expected.get("EMEA"));
  const [ranked] = await read_block(page, top.row, top.col, 1, 2);
  const [best_row] = await read_block(page, best.row, best.col, 1, 2);
  expect(best_row).toEqual(ranked);

  // A visitor formula evaluates in the playground cell after the promotion.
  const draft = "=ROWS(UNIQUE(Orders!B1:B20000))";
  await page.getByTestId("formulas-draft").fill(draft);
  await page.getByTestId("formulas-run").click();
  await expect(page.getByTestId("formulas-draft-result")).toContainText(`${REGIONS.length} ·`);

  // Undo removes the promotion, not the later playground formula.
  await page.getByTestId("formulas-promotion").click();
  await expect
    .poll(async () => (await read_block(page, region.row + 1, region.col + 1, 1, 1))[0]?.[0])
    .toBe(block[1]?.[1]);
  expect(
    await page.evaluate((addr) => window.__sheetwriteFormulasGrid?.store.getFormula(addr), {
      sheet: ANALYSIS_SHEET_ID,
      row: PLAYGROUND.row,
      col: PLAYGROUND.col,
    }),
  ).toBe(draft);
});

test("arriving from a default-engine page loads the full engine", async ({ page }) => {
  // The performance page selects the default engine. Follow the real links to
  // the formula page: the hub card opens it as a new document.
  await page.goto(siteUrl("/showcases/performance/"));
  await page.waitForSelector('[data-testid="scale-grid"] canvas', { state: "attached" });
  await page
    .getByRole("navigation", { name: "Site" })
    .getByRole("link", { name: "Showcases" })
    .click();
  await expect(page).toHaveURL(/\/showcases\/$/);
  await page.locator('main a[data-owner="formulas"]').click();
  await expect(page).toHaveURL(new RegExp(`${new URL(ROUTE).pathname}$`));
  await boot_formulas(page);
  await expect(page.getByTestId("formulas-recalc")).toContainText("First calculation");
});
