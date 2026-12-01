import { pageMeta } from "@docs/lib/seo.js";
import {
  FEED_BATCH_ROWS,
  FEED_START_ROWS,
  LARGE_ORDER_AMOUNT,
  REGION_TOTALS_NAME,
  SAVED_QUERY_COUNT,
} from "@docs/showcases/scenarios/queries.js";
import QueriesSnippet from "@docs/showcases/snippets/queries.mdx";
import QueriesSnippetSource from "@docs/showcases/snippets/queries.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { QueriesRefreshDiagram } from "../art/explain-diagrams.js";
import { Island } from "../islands/Island.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";
import { QueriesStage } from "../showcases/queries/QueriesStage.js";
import { ExcelDownload } from "../showcases/ui/ExcelDownload.js";

import artStylesheet from "../art/art.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/queries")({
  head: () => ({
    meta: pageMeta(
      "Saved queries — Sheetwrite showcases",
      "Saved queries shape a CSV order feed and a JSON region list into workbook tables. Refresh them, change a step, and open Queries & Connections.",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
    ],
  }),
  component: QueriesShowcase,
});

function QueriesShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        explain={
          <ShowcaseSection
            id="queries-rules"
            figure={<QueriesRefreshDiagram />}
            title="What a refresh does"
          >
            <ul>
              <li>
                The session loads sources only through your <code>fetchSource</code> callback, so
                your app applies its own credentials and network rules.
              </li>
              <li>
                Undo and redo restore the written values without another source load: watch Source
                loads stay the same.
              </li>
              <li>
                Large orders keeps orders of ${LARGE_ORDER_AMOUNT.toLocaleString("en")} or more. A
                refresh that would grow a table over other cells writes nothing.
              </li>
              <li>
                XLSX export writes the saved queries as Power Query parts for Excel, and import
                reads them back, once the Power Query codec is loaded: the queries add-on loads it,
                or call <code>loadPowerQueryCodec()</code>. See{" "}
                <a href="/docs/features/data/data-operations/#power-query-in-xlsx">
                  Power Query in XLSX
                </a>
                .
              </li>
            </ul>
          </ShowcaseSection>
        }
        code={{
          title: "The code behind it",
          Snippet: QueriesSnippet,
          source: QueriesSnippetSource,
        }}
        eyebrow="Data"
        facts={[
          { label: "Orders in the feed", value: FEED_START_ROWS.toLocaleString("en") },
          { label: "Saved queries", value: String(SAVED_QUERY_COUNT) },
          { label: "Package", value: "@sheetwrite/queries", code: true },
        ]}
        guide={{
          href: "/docs/features/data/data-operations/#saved-queries-and-refresh",
          label: "Read the queries guide",
        }}
        id="queries"
        stage={
          <>
            <Island
              component={QueriesStage}
              name="showcase-queries"
              props={{ batchRows: FEED_BATCH_ROWS, queryName: REGION_TOTALS_NAME }}
            />
            <Island
              component={ExcelDownload}
              hydrate="visible"
              name="showcase-excel-download"
              props={{
                filename: "sheetwrite-queries.xlsx",
                opens:
                  "Excel lists the saved queries in Data › Queries & Connections as Power Query queries, with the tables they last loaded; this page's sources come from the host, so a refresh in Excel stops with an error.",
                check: { number: 29, anchor: "29-the-queries-showcase-download" },
                powerQuery: true,
              }}
            />
          </>
        }
        task={
          <>
            Open a saved query in Queries &amp; Connections, change one of its steps, and refresh:
            the output tables on the sheet follow. New orders reach them only through a refresh.
          </>
        }
        title="Saved queries that refresh into tables"
      ></ShowcasePage>
    </NoHydration>
  );
}
