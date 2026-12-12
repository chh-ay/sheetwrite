import { pageMeta } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { For } from "solid-js";
import { NoHydration } from "solid-js/web";

import { DataGuardsDiagram, SortModesDiagram } from "../art/explain-diagrams.js";
import { Island } from "../islands/Island.js";
import { DataEvents } from "../showcases/data-tools/DataEvents.js";
import { DataToolsStage } from "../showcases/data-tools/DataToolsStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcaseTabsPage } from "../showcases/layout/ShowcasePage.js";
import {
  DATA_COLUMNS,
  DATA_ROWS,
  DATA_RULES,
  probeValue,
} from "../showcases/scenarios/data-tools.js";
import { FORMULA_COUNT, ORDER_COUNT, SORTS } from "../showcases/scenarios/sort.js";
import DataToolsSnippet from "../showcases/snippets/data-tools.mdx";
import DataToolsSnippetSource from "../showcases/snippets/data-tools.mdx?source";
import SortSnippet from "../showcases/snippets/sort.mdx";
import SortSnippetSource from "../showcases/snippets/sort.mdx?source";
import { SortStage } from "../showcases/sort/SortStage.js";
import { ExcelDownload } from "../showcases/ui/ExcelDownload.js";

import artStylesheet from "../art/art.css?url";
import stylesheet from "../styles/showcases/data-tools.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/data-tools")({
  head: () => ({
    meta: pageMeta(
      "Data tools: filter, guard and sort — Sheetwrite showcases",
      "Filter and organize 4,800 dispatch orders with validation, protected ranges, row groups and live Grid event receipts. Sort orders in place as Excel does, or sort only the view, with the Sort dialog and undo.",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
      { rel: "stylesheet", href: stylesheet },
    ],
  }),
  component: DataToolsShowcase,
});

/** Each guarded column and its probe, as the scenario defines them. */
const RULE_PROBES = Object.values(DATA_RULES).map((rule) => ({
  key: rule.key,
  header: rule.column.header,
  rule: rule.rule,
  tryLabel: rule.key === "order" ? "Try a new order ID" : `Try ${rule.key} ${probeValue(rule.key)}`,
}));

function DataToolsShowcase() {
  return (
    <NoHydration>
      <ShowcaseTabsPage
        id="data-tools"
        label="Data tools"
        tabs={[
          {
            id: "filter",
            label: "Filter and guard",
            title: "Filter the work, guard the data",
            task: (
              <>
                Narrow {DATA_ROWS.toLocaleString("en")} dispatch orders with filters, groups and
                hidden rows, then try edits that the rules reject, warn about or lock.
              </>
            ),
            facts: [
              { label: "Orders", value: DATA_ROWS.toLocaleString("en") },
              { label: "Columns", value: DATA_COLUMNS.length.toLocaleString("en") },
              { label: "Rules", value: RULE_PROBES.length.toLocaleString("en") },
            ],
            stage: (
              <Island
                component={DataToolsStage}
                name="showcase-data-tools"
                props={{ rules: RULE_PROBES }}
              />
            ),
            explain: (
              <ShowcaseSection
                id="data-rules"
                figure={<DataGuardsDiagram />}
                title="What the guarded columns do"
              >
                <ul>
                  <For each={RULE_PROBES}>
                    {(probe) => (
                      <li>
                        <strong>{probe.header}:</strong> {probe.rule}
                      </li>
                    )}
                  </For>
                </ul>
              </ShowcaseSection>
            ),
            code: {
              title: "How it is built",
              Snippet: DataToolsSnippet,
              source: DataToolsSnippetSource,
              // What the grid reported, live, beside the calls that produce it.
              figure: (
                <section aria-labelledby="data-events" class="sw-data-events-aside">
                  <h3 class="sw-showcase__aside-title" id="data-events">
                    What the grid reported
                  </h3>
                  <p>Newest first: grid calls and events, plus labeled host role changes.</p>
                  <Island component={DataEvents} name="showcase-data-events" props={{}} />
                  <p class="sw-prose">
                    Sorting has its own tab: <a href="#sort">sort in place</a>, as Excel does, or
                    for the view only.
                  </p>
                </section>
              ),
            },
            guide: {
              href: "/docs/features/data/data-operations/",
              label: "Read the data operations guide",
            },
          },
          {
            id: "sort",
            label: "Sort",
            title: "Sort the cells, or just the view",
            task: (
              <>
                Sort {ORDER_COUNT} orders in place, as Excel does, or for the view only. Then check
                what the formulas on the Watch sheet read.
              </>
            ),
            facts: [
              { label: "Orders", value: ORDER_COUNT.toLocaleString("en") },
              { label: "Formulas", value: FORMULA_COUNT.toLocaleString("en") },
              { label: "Engine", value: "@sheetwrite/wasm", code: true },
            ],
            stage: (
              <>
                <Island
                  component={SortStage}
                  hydrate="open"
                  name="showcase-sort"
                  props={{
                    viewSort: { id: "revenue", label: SORTS.revenue.label },
                    cellSort: { id: "region", label: SORTS.region.label },
                    orderCount: ORDER_COUNT,
                  }}
                />
                <Island
                  component={ExcelDownload}
                  hydrate="visible"
                  name="showcase-excel-download"
                  props={{
                    filename: "sheetwrite-sort.xlsx",
                    opens:
                      "Excel shows an in-place sort as rows in their new order, and a view sort as rows in their original order with the view sort saved as the sheet's sort state.",
                    check: "showcase-download-sort",
                  }}
                />
              </>
            ),
            explain: (
              <ShowcaseSection
                id="sort-rules"
                figure={<SortModesDiagram />}
                title="How the sort treats the workbook"
              >
                <ul>
                  <li>
                    Values, formulas, styles and notes move with their row. A formula that reads its
                    own row, like <code>=D1*E1</code>, keeps reading it.
                  </li>
                  <li>
                    Formulas outside the range keep their references, so they read the new order.
                  </li>
                  <li>
                    Text sorts case-insensitively in Excel's order, and blank cells are last in both
                    directions.
                  </li>
                  <li>
                    Collaborators receive an in-place sort as one transaction. A view sort is saved
                    with the sheet and exports to Excel as its sort state.
                  </li>
                </ul>
              </ShowcaseSection>
            ),
            code: { title: "The code behind it", Snippet: SortSnippet, source: SortSnippetSource },
            guide: {
              href: "/docs/features/data/data-operations/#sort-cells-in-place",
              label: "Read the sort guide",
            },
          },
        ]}
      />
    </NoHydration>
  );
}
