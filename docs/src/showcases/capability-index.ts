import { functionCount } from "@docs/generated/formula-summary.json";

import type { GlyphName } from "../lib/glyphs.js";
import type { CapabilityOwnerId } from "./capabilities.js";

/*
 * The index of what Sheetwrite does: one row per live example, grouped under
 * the question a visitor comes with. The landing and the showcase hub both
 * list it. A row is listed only when its example exists; the site's link
 * check follows every address, and the hub's own check holds every showcase
 * to a row.
 */

export interface IndexedCapability {
  /** The showcase that owns the example (showcases/capabilities.ts). */
  readonly owner: CapabilityOwnerId;
  readonly name: string;
  /** The product glyph beside the name (lib/glyphs.ts): the command the example shows. */
  readonly glyph: GlyphName;
  readonly summary: string;
  /** What the live example lets a visitor do in its first seconds. */
  readonly proof: string;
  readonly href: string;
}

export interface CapabilityGroup {
  /** The visitor's question the group answers. */
  readonly question: string;
  readonly items: readonly IndexedCapability[];
}

/** The four framework workbenches as one row, for the landing. */
const FRAMEWORKS_ROW: IndexedCapability = {
  owner: "react",
  name: "React, Vue, Svelte, plain TypeScript",
  glyph: "site:frameworks",
  summary: "The same grid and the same API in each.",
  proof: "The same workbook in each framework",
  href: "/react/",
};

/** The framework workbenches, a row each, for the showcase hub. */
const FRAMEWORK_ROWS: readonly IndexedCapability[] = [
  {
    owner: "react",
    name: "React",
    glyph: "site:frameworks",
    summary: "A shift planner in React, with a finished spreadsheet inside.",
    proof: "Close the gap, pull a shift, change a rule",
    href: "/react/",
  },
  {
    owner: "vue",
    name: "Vue",
    glyph: "site:frameworks",
    summary: "Validation, locked cells, notes and saving to your server.",
    proof: "Switch sheets; your app hears every change",
    href: "/vue/",
  },
  {
    owner: "svelte",
    name: "Svelte",
    glyph: "site:frameworks",
    summary: "Edits saved offline and sent when the connection returns.",
    proof: "Edit offline, reconnect, watch the edits go out",
    href: "/svelte/",
  },
  {
    owner: "vanilla",
    name: "Plain TypeScript",
    glyph: "site:frameworks",
    summary: "Create and remove grids, draw in a worker, import and export.",
    proof: "Draw in a worker and keep editing",
    href: "/vanilla/",
  },
];

export const CAPABILITY_INDEX: readonly CapabilityGroup[] = [
  {
    question: "Can it replace our Excel files?",
    items: [
      {
        owner: "spreadsheet",
        name: "The spreadsheet app",
        glyph: "table",
        summary: "Ribbon, name box, formula bar and sheet tabs around one grid.",
        proof: "Type a formula, name a range, press Alt for KeyTips",
        href: "/showcases/spreadsheet/",
      },
      {
        owner: "interoperability",
        name: "Excel files",
        glyph: "importXlsx",
        summary: "Open and save .xlsx with formulas, styles, charts and pivot tables.",
        proof: "Open a workbook; anything it cannot keep is named",
        href: "/showcases/interoperability/",
      },
      {
        owner: "formatting",
        name: "Formatting",
        glyph: "formatCells",
        summary: "Number formats, conditional formatting, tables and table styles.",
        proof: "Pick a number format and watch the cells change",
        href: "/showcases/formatting/",
      },
      {
        owner: "charts",
        name: "Charts",
        glyph: "chart",
        summary: "Combo, stacked, area and radar charts with data labels, data tables and legends.",
        proof: "Switch a combo chart to radar, then edit a number",
        href: "/showcases/charts/",
      },
      {
        owner: "data-tools",
        name: "Filter, sort and validate",
        glyph: "sortFilter",
        summary: "AutoFilter, sorting in place, data validation and protected ranges.",
        proof: "Filter 4,800 orders, then type a value the rule rejects",
        href: "/showcases/data-tools/",
      },
    ],
  },
  {
    question: "Can our users analyse data in it?",
    items: [
      {
        owner: "formulas",
        name: "Formulas",
        glyph: "insertFunction",
        summary: `${functionCount} functions, dynamic arrays and LAMBDA; results spill.`,
        proof: "Group 20,000 orders with one GROUPBY",
        href: "/showcases/formulas/",
      },
      {
        owner: "analysis",
        name: "Pivot tables",
        glyph: "pivotTable",
        summary: "Drag fields, group dates, add slicers and timelines.",
        proof: "Edit an order; the pivot and its chart follow",
        href: "/showcases/analysis/",
      },
      {
        owner: "data-model",
        name: "The Data Model",
        glyph: "dataModel",
        summary: "Relationships between tables and measures written in DAX.",
        proof: "Add a DAX measure and read it in the model's pivot",
        href: "/showcases/data-model/",
      },
      {
        owner: "analysis",
        name: "Dashboards",
        glyph: "dashboard",
        summary: "KPI cards, charts and slicers that filter each other.",
        proof: "Press a slicer; every card recalculates",
        href: "/showcases/analysis/#dashboards",
      },
      {
        owner: "formula-assist",
        name: "Formula assist",
        glyph: "explainFormula",
        summary: "The formula bar suggests the rest of a formula from the sheet's own patterns.",
        proof: "Type = under a column of totals, then press Tab",
        href: "/showcases/formula-assist/",
      },
      {
        owner: "queries",
        name: "Saved queries",
        glyph: "queries",
        summary: "Load CSV, JSON or your own data into tables and refresh them.",
        proof: "Run a saved query over the orders feed",
        href: "/showcases/queries/",
      },
    ],
  },
  {
    question: "Will it hold up?",
    items: [
      {
        owner: "performance",
        name: "1,000,000 rows",
        glyph: "selectAllRows",
        summary: "A billion cells, loaded from your server as they scroll into view.",
        proof: "Jump to the last of 1,000,000 rows",
        href: "/showcases/performance/",
      },
      {
        owner: "collaboration",
        name: "Collaboration",
        glyph: "refreshAll",
        summary:
          "Several people edit one workbook through your server. Conflicts are shown, never hidden.",
        proof: "Take one person offline, edit, reconnect",
        href: "/showcases/collaboration/",
      },
      {
        owner: "version-history",
        name: "Version history",
        glyph: "versionHistory",
        summary: "Save versions, compare two of them cell by cell, restore a range.",
        proof: "Compare two versions and restore a range",
        href: "/showcases/version-history/",
      },
    ],
  },
  {
    question: "Does it fit our stack?",
    items: [
      FRAMEWORKS_ROW,
      {
        owner: "host-rows",
        name: "Your rows, your store",
        glyph: "getData",
        summary: "Sort, filter and edit; every change names your record's ID.",
        proof: "Edit a cell; the change names your record",
        href: "/showcases/host-rows/",
      },
    ],
  },
];

/** The index with each framework workbench on a row of its own: the showcase hub's list. */
export const HUB_INDEX: readonly CapabilityGroup[] = CAPABILITY_INDEX.map((group) => ({
  ...group,
  items: group.items.flatMap((item) => (item === FRAMEWORKS_ROW ? FRAMEWORK_ROWS : [item])),
}));
