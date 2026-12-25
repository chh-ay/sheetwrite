/** Every showcase: its name in the code, its address, and the tabs of a page that holds several. */
export const CAPABILITY_OWNERS = [
  { id: "vanilla", href: "/vanilla/", tabs: [] },
  { id: "react", href: "/react/", tabs: [] },
  { id: "vue", href: "/vue/", tabs: [] },
  { id: "svelte", href: "/svelte/", tabs: [] },
  { id: "interoperability", href: "/showcases/interoperability/", tabs: [] },
  { id: "formatting", href: "/showcases/formatting/", tabs: [] },
  { id: "formulas", href: "/showcases/formulas/", tabs: ["analysis", "functions"] },
  { id: "performance", href: "/showcases/performance/", tabs: ["scale", "recalculation"] },
  { id: "collaboration", href: "/showcases/collaboration/", tabs: ["collaboration", "database"] },
  { id: "host-rows", href: "/showcases/host-rows/", tabs: [] },
  { id: "data-tools", href: "/showcases/data-tools/", tabs: ["filter", "sort"] },
  { id: "spreadsheet", href: "/showcases/spreadsheet/", tabs: [] },
  { id: "analysis", href: "/showcases/analysis/", tabs: ["pivots", "dashboards"] },
  { id: "data-model", href: "/showcases/data-model/", tabs: [] },
  { id: "charts", href: "/showcases/charts/", tabs: [] },
  { id: "formula-assist", href: "/showcases/formula-assist/", tabs: [] },
  { id: "queries", href: "/showcases/queries/", tabs: [] },
  { id: "version-history", href: "/showcases/version-history/", tabs: [] },
] as const satisfies readonly { id: string; href: string; tabs: readonly string[] }[];

export type CapabilityOwnerId = (typeof CAPABILITY_OWNERS)[number]["id"];
