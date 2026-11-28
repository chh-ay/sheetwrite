import { SHOT_SIZES, type ShotSize, shotUrl } from "@docs/lib/content-components.js";
import { pageMeta } from "@docs/lib/seo.js";
import { CAPABILITY_OWNERS, type CapabilityOwnerId } from "@docs/showcases/hub-inventory.js";
import { createFileRoute } from "@tanstack/solid-router";
import { For } from "solid-js";
import { NoHydration } from "solid-js/web";

import { Icon } from "../components/Icon.js";
import { SiteTopbar } from "../components/SiteTopbar.js";
import { Island } from "../islands/Island.js";
import { ALL_GROUPS, HubFilter } from "../showcases/hub/HubFilter.js";

import hubStylesheet from "../styles/showcases/hub.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";

export const Route = createFileRoute("/showcases/")({
  head: () => ({
    meta: pageMeta(
      "Showcases — evaluate Sheetwrite by feature",
      "Live examples of every Sheetwrite feature: editing, formulas, pivot tables and charts, million-row scale, XLSX/CSV, offline sync and collaboration.",
    ),
    links: [
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: hubStylesheet },
    ],
  }),
  component: ShowcaseHub,
});

const OWNER_BY_ID = new Map(CAPABILITY_OWNERS.map((owner) => [owner.id, owner]));

/** The featured app card followed by the capability launch cards. */
const SCENE_ORDER = [
  "spreadsheet",
  "analysis",
  "data-model",
  "dashboards",
  "queries",
  "sort",
  "functions",
  "recalculation",
  "version-history",
  "performance",
  "formulas",
  "formula-assist",
  "collaboration",
  "database",
  "host-rows",
  "interoperability",
  "formatting",
  "data-tools",
] as const satisfies readonly CapabilityOwnerId[];

type SceneOwnerId = (typeof SCENE_ORDER)[number];

/** Concise launch copy, distilled from each checked owner's responsibility. */
const SCENE_SUMMARY: Readonly<Record<SceneOwnerId, string>> = {
  performance: "Fly the live grid across a billion addresses and watch what stays loaded.",
  formulas: "GROUPBY, PIVOTBY, LAMBDA and regex over an order ledger, recalculated on every edit.",
  "formula-assist":
    "Type = under a column of totals and the formula bar suggests the next one. Tab takes it.",
  database: "IndexedDB snapshots, commits, compaction, and reload recovery.",
  "host-rows":
    "Your store owns the rows. Sort the view, filter and edit; every delta names the record.",
  interoperability: "XLSX and delimited exchange with fixture-backed fidelity warnings.",
  formatting: "A styled budget, mixed number formats, and a live XLSX fidelity check.",
  collaboration: "Sequencing, reconnects, conflicts, and recovery across two clients.",
  "data-tools": "Filter and organize dispatch orders; exercise validation and protection.",
  spreadsheet:
    "An Excel-style ribbon, formula bar and sheet tabs around one grid. Narrow it and watch the groups fold.",
  analysis: "A pivot table and a live chart over two years of orders. Edit an order and both move.",
  sort: "Sort the cells in place as Excel does, or only the view, and see which formulas follow.",
  queries: "Saved queries shape a CSV feed into tables. Refresh, change a step, refresh again.",
  "data-model": "Relate tables, pivot by a related column with a measure, then break a key.",
  dashboards: "KPI cards, a PivotChart and a pivot that one slicer filters together.",
  "version-history": "Edit with a teammate, compare versions by author, and restore a range.",
  functions: "Engineering, financial, statistics, lookup and regex functions, calculated live.",
  recalculation:
    "Edit a cell that a sheet full of formulas reads, and move its lookups, timed in your browser.",
};

const FRAMEWORK_SUMMARY: Readonly<Record<string, string>> = {
  vanilla: "Direct lifecycle, renderer choice, and workbook operations.",
  react: "Controlled analytics, formulas, clipboard, and reset semantics.",
  vue: "Validation, protection, notes, sheets, and host persistence.",
  svelte: "Durable offline edits, reconnect drain, and activity state.",
};

type HubGroup = "data" | "formulas" | "workbook" | "collaboration" | "framework";

const HUB_GROUPS: readonly { id: HubGroup; label: string }[] = [
  { id: "data", label: "Data & scale" },
  { id: "formulas", label: "Formulas" },
  { id: "workbook", label: "Workbook" },
  { id: "collaboration", label: "Collaboration" },
  { id: "framework", label: "Framework integration" },
];

type HubOwner = (typeof CAPABILITY_OWNERS)[number];

function owner_group(owner: HubOwner): HubGroup {
  if (owner.kind === "framework") return "framework";
  if (
    owner.id === "formulas" ||
    owner.id === "formula-assist" ||
    owner.id === "functions" ||
    owner.id === "recalculation" ||
    owner.id === "analysis" ||
    owner.id === "data-model" ||
    owner.id === "dashboards"
  ) {
    return "formulas";
  }
  if (owner.id === "interoperability" || owner.id === "formatting" || owner.id === "spreadsheet") {
    return "workbook";
  }
  if (owner.id === "collaboration" || owner.id === "version-history") return "collaboration";
  return "data";
}

/**
 * What each card's screenshot shows. The capture script (figures/capture.ts,
 * `SHOWCASE_SHOTS`) takes it from the live example; change both together.
 */
const SHOT_ALT: Readonly<Record<CapabilityOwnerId, string>> = {
  spreadsheet:
    "The spreadsheet app: the Home ribbon, the formula bar showing =E2*F2, the Sales sheet's orders by date, region, rep and product, and the sheet tabs.",
  analysis:
    "The analysis example: under the ribbon, a pivot of revenue by month and region, and a line chart of it.",
  "data-model":
    "The data model example: under the ribbon, a pivot of revenue, orders and average order by product category.",
  dashboards:
    "The dashboards example: Revenue and Orders KPI cards, a region slicer, a column chart of revenue by region and a pivot of revenue by channel.",
  queries:
    "The saved queries example: the Report sheet's revenue and orders by region and their totals, beside Queries & Connections listing the saved queries.",
  sort: "The sort example: an orders sheet sorted in place by region, then by revenue.",
  functions:
    "The functions example: engineering functions such as DEC2HEX and BESSELJ, their results and their formulas.",
  recalculation:
    "The recalculation example: SKUs with their price, units, revenue formulas and looked-up prices, under the ribbon.",
  "version-history":
    "The version history example: a shared budget's lines and owners with their Q1 and Q2 amounts, under the ribbon.",
  performance:
    "The performance example: a grid of a million rows of financial operations, scrolled past row 741,000.",
  formulas:
    "The formula analysis example: a GROUPBY formula in the formula bar over its revenue by region, with PIVOTBY, top products and largest orders beside it.",
  "formula-assist":
    "The formula assist example: = typed in the empty total C14, and SUM(C2:C13) suggested after it in the formula bar, over monthly revenue and cost.",
  collaboration:
    "The collaboration example: two clients, Ana and Bram, each editing the same forecast in their own grid.",
  database: "The database example: a subscription revenue ledger loaded from IndexedDB.",
  "host-rows":
    "The host-owned rows example: the host's accounts in the grid, with their ARR, region and owner.",
  interoperability:
    "The interoperability example: an equipment sales workbook opened from XLSX, with its sheet tabs.",
  formatting:
    "The formatting example: a budget with a large title, fills, borders, mixed fonts, highlighted negative variances and a column naming number formats.",
  "data-tools":
    "The data tools example: dispatch orders with their region, customer, status, units and freight.",
  vanilla:
    "The vanilla workbench: renderer, datasource and workbook ownership above a revenue pipeline grid.",
  react: "The React workbench: market and segment filters above a pipeline analytics grid.",
  vue: "The Vue workbench: a purchase order review grid with its reviewer role and challenge.",
  svelte:
    "The Svelte workbench: a dispatch grid of field tickets, with its connection switch and sync status.",
};

/** The featured card's screenshot is squarer: it fills the pane beside the copy. */
const FEATURED = "spreadsheet";

/**
 * The width each card's picture is drawn at, for the browser's pick of 1× or
 * 2×. On phones the picture is a 7.5rem column as tall as the card, and
 * filling that height draws it about 15rem wide. Then the card in pairs, then
 * in thirds (capabilities) or fourths (frameworks); the featured card's pane
 * is wider.
 */
const CARD_SHOT_SIZES = "(max-width: 39.999rem) 15rem, (max-width: 79.999rem) 50vw, 33vw";
const FRAMEWORK_SHOT_SIZES = "(max-width: 39.999rem) 15rem, (max-width: 79.999rem) 50vw, 25vw";
const FEATURED_SHOT_SIZES =
  "(max-width: 39.999rem) 15rem, (max-width: 51.999rem) 100vw, (max-width: 79.999rem) 60vw, 40vw";

/**
 * A card's screenshot of its live example, in the light and the dark theme;
 * hub.css shows the one that matches the page. Both are lazy, so the hidden
 * theme's file never loads, and the browser takes the 1× or 2× file the
 * card's width needs.
 */
function CardShot(props: Readonly<{ owner: HubOwner }>) {
  const size: ShotSize = props.owner.id === FEATURED ? "showcaseFeatured" : "showcase";
  const { width, height } = SHOT_SIZES[size];
  const sizes =
    props.owner.id === FEATURED
      ? FEATURED_SHOT_SIZES
      : props.owner.kind === "framework"
        ? FRAMEWORK_SHOT_SIZES
        : CARD_SHOT_SIZES;
  const name = `showcase-${props.owner.id}`;
  return (
    <span class="sw-hub-preview">
      <For each={["light", "dark"] as const}>
        {(theme) => (
          <img
            alt={SHOT_ALT[props.owner.id]}
            class={`sw-hub-shot sw-hub-shot--${theme}`}
            decoding="async"
            height={height}
            loading="lazy"
            sizes={sizes}
            src={shotUrl(name, theme, 1)}
            srcset={`${shotUrl(name, theme, 1)} ${width}w, ${shotUrl(name, theme, 2)} ${width * 2}w`}
            width={width}
          />
        )}
      </For>
    </span>
  );
}

function HubCard(props: Readonly<{ owner: HubOwner }>) {
  const is_framework = () => props.owner.kind === "framework";
  return (
    <li
      data-group={owner_group(props.owner)}
      data-kind={props.owner.kind}
      data-owner={props.owner.id}
    >
      <a class="sw-hub-launch" data-owner={props.owner.id} href={props.owner.href}>
        <CardShot owner={props.owner} />
        <span class="sw-hub-launch__body">
          <span class="sw-hub-launch__meta">
            {HUB_GROUPS.find((item) => item.id === owner_group(props.owner))?.label}
          </span>
          <strong>{props.owner.label}</strong>
          <span class="sw-hub-launch__summary">
            {is_framework()
              ? FRAMEWORK_SUMMARY[props.owner.id]
              : SCENE_SUMMARY[props.owner.id as SceneOwnerId]}
          </span>
          <span class="sw-hub__owner-count">
            Open live example
            <Icon name="arrow-right" size="sm" />
          </span>
        </span>
      </a>
    </li>
  );
}

function HubSection(
  props: Readonly<{ id: string; title: string; note: string; owners: readonly HubOwner[] }>,
) {
  return (
    <section aria-labelledby={props.id} class="sw-hub__group">
      <div class="sw-hub__group-head">
        <h3 id={props.id}>{props.title}</h3>
        <p>{props.note}</p>
      </div>
      <ol class="sw-hub-scenes" data-group={ALL_GROUPS}>
        <For each={props.owners}>{(owner) => <HubCard owner={owner} />}</For>
      </ol>
    </section>
  );
}

const CAPABILITY_CARDS = SCENE_ORDER.map((id) => OWNER_BY_ID.get(id)).filter(
  (owner): owner is NonNullable<typeof owner> => owner !== undefined,
);
const FRAMEWORK_CARDS = CAPABILITY_OWNERS.filter((owner) => owner.kind === "framework");

function ShowcaseHub() {
  return (
    <NoHydration>
      <div class="sw-hub-frame">
        <SiteTopbar pathname="/showcases/" />
        <main class="sw-hub" id="main-content">
          <header class="sw-hub__hero">
            <p class="sw-hub__eyebrow">Showcases</p>
            <h1>See Sheetwrite at work.</h1>
            <p class="sw-hub__lede">
              Each example opens a live spreadsheet with real controls. Start with a capability, or
              pick the framework you build with.
            </p>
          </header>

          <section aria-labelledby="hub-scenes" class="sw-hub__scenes">
            <h2 class="sw-hub__visually-hidden" id="hub-scenes">
              Live examples
            </h2>
            <Island
              component={HubFilter}
              hydrate="interaction"
              name="showcase-hub-filter"
              props={{
                groups: [{ id: ALL_GROUPS, label: "All" }, ...HUB_GROUPS],
                total: CAPABILITY_CARDS.length + FRAMEWORK_CARDS.length,
              }}
            />
            <HubSection
              id="hub-capabilities"
              note="Each opens on the feature it proves, with live data and controls."
              owners={CAPABILITY_CARDS}
              title="Capabilities"
            />
            <HubSection
              id="hub-frameworks"
              note="The same engine, mounted through each first-party adapter."
              owners={FRAMEWORK_CARDS}
              title="Framework adapters"
            />
          </section>
        </main>
      </div>
    </NoHydration>
  );
}
