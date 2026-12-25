/* The sales plan that the social cards draw, the same as on the home page (home/plan.ts). */

/** Each region's units and unit price; revenue is their product. */
export const PLAN_REGIONS = [
  ["North", 128, 42],
  ["West", 140, 48],
  ["South", 112, 44],
  ["East", 104, 46],
] as const;

export const PLAN_HEADERS = ["Region", "Units", "Price", "Revenue"] as const;

export const PLAN_TOTAL_LABEL = "Total";

export const PLAN_CHART_TITLE = "Revenue by region";

export interface PlanTotals {
  readonly revenues: readonly number[];
  readonly units: number;
  readonly revenue: number;
}

/** What the sheet's formulas return for the starting numbers. */
export function planTotals(): PlanTotals {
  const revenues = PLAN_REGIONS.map(([, units, price]) => units * price);
  return {
    revenues,
    units: PLAN_REGIONS.reduce((sum, [, units]) => sum + units, 0),
    revenue: revenues.reduce((sum, revenue) => sum + revenue, 0),
  };
}

/** A whole-dollar amount as the sheet's `$#,##0` format shows it. */
export function planCurrency(amount: number): string {
  return `$${amount.toLocaleString("en")}`;
}
