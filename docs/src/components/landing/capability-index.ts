import { functionCount } from "@docs/generated/formula-summary.json";

/*
 * The landing's index of what Sheetwrite does: one row per live example,
 * grouped under the question a visitor comes with. A row is listed only when
 * its example exists; the site's link check follows every address.
 */

export interface IndexedCapability {
  readonly name: string;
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

export const CAPABILITY_INDEX: readonly CapabilityGroup[] = [
  {
    question: "Can it replace our Excel files?",
    items: [
      {
        name: "The spreadsheet app",
        summary: "Ribbon, name box, formula bar and sheet tabs around one grid.",
        proof: "Type a formula, name a range, press Alt for KeyTips",
        href: "/showcases/spreadsheet/",
      },
      {
        name: "Excel files",
        summary: "Open and save .xlsx with formulas, styles, charts and pivot tables.",
        proof: "Import a workbook; every lossy case is a named warning",
        href: "/showcases/interoperability/",
      },
      {
        name: "Formatting",
        summary: "Number formats, conditional formatting, tables and table styles.",
        proof: "Pick a number format and watch the cells change",
        href: "/showcases/formatting/",
      },
      {
        name: "Filter, sort and validate",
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
        name: "Formulas",
        summary: `${functionCount} functions, dynamic arrays and LAMBDA; results spill.`,
        proof: "Group 20,000 orders with one GROUPBY",
        href: "/showcases/formulas/",
      },
      {
        name: "Pivot tables",
        summary: "Drag fields, group dates, add slicers and timelines.",
        proof: "Edit an order; the pivot and its chart follow",
        href: "/showcases/analysis/",
      },
      {
        name: "The Data Model",
        summary: "Relationships between tables and measures written in DAX.",
        proof: "Add a DAX measure and read it in the model's pivot",
        href: "/showcases/analysis/#data-model",
      },
      {
        name: "Dashboards",
        summary: "KPI cards, charts and slicers that filter each other.",
        proof: "Press a slicer; every card recalculates",
        href: "/showcases/analysis/#dashboards",
      },
      {
        name: "Formula assist",
        summary: "The formula bar suggests the rest of a formula from the sheet's own patterns.",
        proof: "Type = under a column of totals, then press Tab",
        href: "/showcases/formula-assist/",
      },
      {
        name: "Saved queries",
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
        name: "1,000,000 rows",
        summary: "A billion addressable cells, paged from your server as they scroll into view.",
        proof: "Jump to the last of 1,000,000 rows",
        href: "/showcases/performance/",
      },
      {
        name: "Collaboration",
        summary: "Ordered commits through your server, with every conflict recovered in the open.",
        proof: "Take one of two clients offline, edit, reconnect",
        href: "/showcases/collaboration/",
      },
      {
        name: "Version history",
        summary: "Save versions, compare two of them cell by cell, restore a range.",
        proof: "Compare two versions and restore a range",
        href: "/showcases/version-history/",
      },
    ],
  },
  {
    question: "Does it fit our stack?",
    items: [
      {
        name: "React, Vue, Svelte, plain TypeScript",
        summary: "One engine, four adapters, one lifecycle.",
        proof: "The same workbook in each framework's own workbench",
        href: "/react/",
      },
      {
        name: "Your rows, your store",
        summary: "Sort, filter and edit; every change names your record's ID.",
        proof: "Edit a cell; the change names your record",
        href: "/showcases/host-rows/",
      },
    ],
  },
];
