import { revenueAccountName } from "../../revenue.js";

export const cities = ["New York", "London", "Berlin", "Tokyo", "Paris"];

/** Each plan's lowest revenue in a month, and how far it goes up. */
const PLANS = [
  { plan: "Business", least: 2400, range: 5200 },
  { plan: "Team", least: 600, range: 1500 },
  { plan: "Starter", least: 40, range: 260 },
] as const;

/** 240 customers, the same on every visit. */
export const customers = Array.from({ length: 240 }, (_, row) => {
  // Large cities have more customers: 64, 56, 48, 40 and 32 of them.
  const place = (row * 89) % 240;
  const city = place < 64 ? 0 : place < 120 ? 1 : place < 168 ? 2 : place < 208 ? 3 : 4;
  const { plan, least, range } = PLANS[((row * 7 + city) % 3) as 0 | 1 | 2];
  return {
    customer: revenueAccountName((row * 1229) % 2048),
    city: cities[city] ?? "",
    plan,
    revenue: least + Math.round(((((row * 7919) % 997) / 997) * range) / 10) * 10,
  };
});

const text = { headerStyle: { font: { bold: true }, alignment: { horizontal: "left" } } } as const;

/** The widths are proportions: the columns fill the sheet. A phone has no room for the plan. */
export const columns = [
  { key: "customer", title: "Customer", width: 170, ...text },
  { key: "city", title: "City", width: 100, ...text },
  { key: "plan", title: "Plan", width: 100, visible: globalThis.innerWidth > 700, ...text },
  {
    key: "revenue",
    title: "Revenue",
    width: 110,
    numberFormat: "$#,##0",
    headerStyle: { font: { bold: true }, alignment: { horizontal: "right" } },
  },
] as const;
