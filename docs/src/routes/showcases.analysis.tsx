import { pageMeta } from "@docs/lib/seo.js";
import {
  ORDER_ROWS as DASHBOARD_ORDER_ROWS,
  REGIONS,
} from "@docs/showcases/scenarios/dashboards.js";
import {
  ORDER_ROWS as MODEL_ORDER_ROWS,
  PENDING_SNAPSHOT,
  RELATIONSHIPS,
  ROW_FIELDS,
  type RowFieldId,
  UNKNOWN_PRODUCT,
} from "@docs/showcases/scenarios/data-model.js";
import {
  DIP_REGION,
  LAUNCH_MONTH,
  LAUNCH_PRODUCT,
  PRICE_CHANGE_MONTH,
  PRICE_CHANGE_RATE,
  STORY_MONTHS,
  STORY_ORDER_ROWS,
} from "@docs/showcases/scenarios/orders-story.js";
import AnalysisSetupSnippet from "@docs/showcases/snippets/analysis-setup.mdx";
import AnalysisSetupSnippetSource from "@docs/showcases/snippets/analysis-setup.mdx?source";
import DashboardsSnippet from "@docs/showcases/snippets/dashboards.mdx";
import DashboardsSnippetSource from "@docs/showcases/snippets/dashboards.mdx?source";
import DataModelSnippet from "@docs/showcases/snippets/data-model.mdx";
import DataModelSnippetSource from "@docs/showcases/snippets/data-model.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { DataModelDiagram } from "../art/diagrams.js";
import { DashboardDiagram, PivotChartDiagram } from "../art/explain-diagrams.js";
import { Island } from "../islands/Island.js";
import { AnalysisStage } from "../showcases/analysis/AnalysisStage.js";
import { DashboardsStage } from "../showcases/dashboards/DashboardsStage.js";
import { ItemCountFact } from "../showcases/dashboards/ItemCountFact.js";
import { DataModelStage } from "../showcases/data-model/DataModelStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcaseTabsPage } from "../showcases/layout/ShowcasePage.js";
import { ANALYSIS_WORKBOOK_TITLE } from "../showcases/scenarios/analysis.js";
import { ExcelDownload } from "../showcases/ui/ExcelDownload.js";

import artStylesheet from "../art/art.css?url";
import dataModelStylesheet from "../styles/showcases/data-model.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/analysis")({
  head: () => ({
    meta: pageMeta(
      "Pivot tables, charts, the data model and dashboards — Sheetwrite showcases",
      "A pivot table and a live chart over two years of orders; a pivot across related tables with a DAX measure; and a dashboard of KPI cards, a PivotChart and a pivot that slicers filter together.",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
      { rel: "stylesheet", href: dataModelStylesheet },
    ],
  }),
  component: AnalysisShowcase,
});

/** `2026-03` as "March 2026", for the story text. */
function month_name(month: string): string {
  const [year, index] = month.split("-").map(Number);
  return new Date(Date.UTC(year ?? 0, (index ?? 1) - 1)).toLocaleString("en", {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });
}

function AnalysisShowcase() {
  return (
    <NoHydration>
      <ShowcaseTabsPage
        id="analysis"
        label="Analysis"
        tabs={[
          {
            id: "pivots",
            label: "Pivots and charts",
            title: "Pivot it, chart it, then change the data",
            task: "A pivot table and a live chart over two years of orders. Edit any order and both update in place; rearrange the pivot from its field list.",
            facts: [
              { label: "Orders", value: STORY_ORDER_ROWS.toLocaleString("en") },
              { label: "Months", value: String(STORY_MONTHS) },
              { label: "Pivots", value: "Revenue by month and region; Quarterly channel mix" },
            ],
            stage: (
              <Island
                component={AnalysisStage}
                name="showcase-analysis"
                props={{
                  workbookTitle: ANALYSIS_WORKBOOK_TITLE,
                  dipRegion: DIP_REGION,
                  priceChangeMonth: month_name(PRICE_CHANGE_MONTH),
                  priceChangePercent: Math.round(PRICE_CHANGE_RATE * 100),
                  launchProduct: LAUNCH_PRODUCT,
                  launchMonth: month_name(LAUNCH_MONTH),
                }}
              />
            ),
            explain: (
              <ShowcaseSection
                id="analysis-chart"
                figure={<PivotChartDiagram />}
                title="The chart is the pivot's PivotChart"
              >
                <p>
                  The chart reads the pivot, not its cells, as an Excel PivotChart does. It plots
                  each month that the pivot's filters keep, one line per region, and never a
                  subtotal or a grand total. Pivots over related tables and measures are on the{" "}
                  <a href="#data-model">Data model tab</a>.
                </p>
              </ShowcaseSection>
            ),
            code: {
              title: "How it is built",
              Snippet: AnalysisSetupSnippet,
              source: AnalysisSetupSnippetSource,
            },
            guide: {
              href: "/docs/features/analysis/pivot-tables/",
              label: "Read the pivot table guide",
            },
          },
          {
            id: "data-model",
            label: "Data model",
            title: "One pivot across related tables",
            task: (
              <>
                Pivot orders by a column of a related table, with a measure that recalculates in
                every cell. Then break a key and see what the relationship and the pivot report.
              </>
            ),
            facts: [
              { label: "Orders", value: MODEL_ORDER_ROWS.toLocaleString("en") },
              { label: "Tables", value: "Orders, Products, Regions" },
              { label: "Relationships", value: RELATIONSHIPS.length.toLocaleString("en") },
            ],
            stage: (
              <>
                <Island
                  component={DataModelStage}
                  hydrate="open"
                  name="showcase-data-model"
                  props={{
                    pending: PENDING_SNAPSHOT,
                    rowFields: (Object.keys(ROW_FIELDS) as RowFieldId[]).map((id) => ({
                      value: id,
                      label: ROW_FIELDS[id].label,
                    })),
                    unknownProduct: UNKNOWN_PRODUCT,
                  }}
                />
                <Island
                  component={ExcelDownload}
                  hydrate="visible"
                  name="showcase-excel-download"
                  props={{
                    filename: "sheetwrite-data-model.xlsx",
                    opens:
                      "Excel for Windows lists the relationships and the measure in its data model, and shows the pivot as a PivotTable over the model, which it refreshes.",
                    check: "showcase-download-data-model",
                  }}
                />
              </>
            ),
            explain: (
              <ShowcaseSection
                id="data-model-rules"
                figure={<DataModelDiagram />}
                title="How the model reads the tables"
              >
                <ul>
                  <li>
                    A pivot over the model equals a pivot over Orders with each related column
                    looked up for every order. An order without a matching product shows a blank row
                    label.
                  </li>
                  <li>
                    A repeated lookup key makes the lookup ambiguous, so the pivot shows{" "}
                    <code>#VALUE!</code> until the key is unique again.
                  </li>
                  <li>
                    The DAX measure <code>=DIVIDE(SUM(Orders[Amount]), COUNTROWS(Orders))</code> is
                    calculated again for each cell and total, so a total is the mean of all its
                    orders.
                  </li>
                  <li>
                    Relationships, measures and model pivots are saved in the workbook, undone and
                    synced. Excel opens an exported file without them.
                  </li>
                </ul>
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: DataModelSnippet,
              source: DataModelSnippetSource,
            },
            guide: {
              href: "/docs/features/analysis/data-model/",
              label: "Read the data model guide",
            },
          },
          {
            id: "dashboards",
            label: "Dashboards",
            title: "A dashboard that filters together",
            task: (
              <>
                Filter a dashboard of KPI cards, a PivotChart and a pivot with its slicers, then
                move, resize and add items. Undo takes back each change.
              </>
            ),
            facts: [
              { label: "Orders", value: DASHBOARD_ORDER_ROWS.toLocaleString("en") },
              {
                label: "Items",
                value: (
                  <Island
                    component={ItemCountFact}
                    hydrate="open"
                    name="showcase-dashboards-items"
                    props={{}}
                  />
                ),
              },
              { label: "Layout", value: "Twelve-column grid" },
            ],
            stage: (
              <>
                <Island
                  component={DashboardsStage}
                  hydrate="open"
                  name="showcase-dashboards"
                  props={{
                    firstRegion: REGIONS[0],
                  }}
                />
                <Island
                  component={ExcelDownload}
                  hydrate="visible"
                  name="showcase-excel-download"
                  props={{
                    filename: "sheetwrite-dashboard.xlsx",
                    opens:
                      "Excel shows the dashboard as static values: the pivot, the slicer selections and the KPI values as cells and the PivotChart as a chart, with no slicers.",
                    check: "showcase-download-dashboards",
                  }}
                />
              </>
            ),
            explain: (
              <ShowcaseSection
                id="dashboards-rules"
                figure={<DashboardDiagram />}
                title="How a dashboard works"
              >
                <ul>
                  <li>
                    A dashboard is a sheet with <code>kind: "dashboard"</code>. Its pivots compute
                    from the Orders table without writing output cells.
                  </li>
                  <li>
                    A slicer filters every pivot, PivotChart and KPI card whose table reaches its
                    column, as an Excel slicer filters its connected PivotTables. Its selection is
                    saved and undone.
                  </li>
                  <li>
                    A KPI card shows a data model measure in the slicers' filter context. Items
                    never overlap: a move or resize into another item's place is refused, and the
                    view says so.
                  </li>
                </ul>
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: DashboardsSnippet,
              source: DashboardsSnippetSource,
            },
            guide: {
              href: "/docs/features/analysis/dashboards/",
              label: "Read the dashboards guide",
            },
          },
        ]}
      />
    </NoHydration>
  );
}
