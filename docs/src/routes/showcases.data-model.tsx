import { pageMeta } from "@docs/lib/seo.js";
import {
  ORDER_ROWS,
  PENDING_SNAPSHOT,
  RELATIONSHIPS,
  ROW_FIELDS,
  type RowFieldId,
  SHARE_MEASURE,
  UNKNOWN_PRODUCT,
} from "@docs/showcases/scenarios/data-model.js";
import DataModelSnippet from "@docs/showcases/snippets/data-model.mdx";
import DataModelSnippetSource from "@docs/showcases/snippets/data-model.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { DataModelDiagram } from "../art/diagrams.js";
import { Island } from "../islands/Island.js";
import { DataModelStage } from "../showcases/data-model/DataModelStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";
import { ExcelDownload } from "../showcases/ui/ExcelDownload.js";

import artStylesheet from "../art/art.css?url";
import dataModelStylesheet from "../styles/showcases/data-model.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/data-model")({
  head: () => ({
    meta: pageMeta(
      "The Data Model — Sheetwrite showcases",
      "Related tables, DAX measures and one pivot across them. Add a measure, open the relationships, then break a key and see what the pivot shows.",
      "/showcases/data-model/",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
      { rel: "stylesheet", href: dataModelStylesheet },
    ],
  }),
  component: DataModelShowcase,
});

function DataModelShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        code={{
          title: "The code behind it",
          Snippet: DataModelSnippet,
          source: DataModelSnippetSource,
        }}
        explain={
          <ShowcaseSection
            id="data-model-rules"
            figure={<DataModelDiagram />}
            title="How the model reads the tables"
          >
            <ul>
              <li>
                A pivot over the model equals a pivot over Orders with each related column looked up
                for every order. An order without a matching product shows a blank row label.
              </li>
              <li>
                A repeated lookup key makes the lookup ambiguous, so the pivot shows{" "}
                <code>#VALUE!</code> until the key is unique again.
              </li>
              <li>
                A DAX measure is calculated again for each cell and total. The average order is{" "}
                <code>DIVIDE(SUM(Orders[Amount]), COUNTROWS(Orders))</code>, so a total is the mean
                of all its orders.
              </li>
              <li>
                The share of revenue divides by{" "}
                <code>CALCULATE(SUM(Orders[Amount]), ALL(Orders))</code>: <code>ALL</code> drops the
                cell's filter, so each group is divided by all revenue.
              </li>
              <li>
                Relationships, measures and model pivots are saved in the workbook, undone and
                synced, and written to .xlsx as Excel's data model.
              </li>
            </ul>
          </ShowcaseSection>
        }
        eyebrow="Data Model"
        facts={[
          { label: "Orders", value: ORDER_ROWS.toLocaleString("en") },
          { label: "Tables", value: "3" },
          { label: "Relationships", value: RELATIONSHIPS.length.toLocaleString("en") },
        ]}
        guide={{ href: "/docs/features/analysis/data-model/", label: "Read the data model guide" }}
        id="data-model"
        stage={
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
                shareMeasure: { name: SHARE_MEASURE.name, formula: SHARE_MEASURE.formula },
              }}
            />
            <Island
              component={ExcelDownload}
              hydrate="visible"
              name="showcase-excel-download"
              props={{
                filename: "sheetwrite-data-model.xlsx",
                opens:
                  "Excel for Windows lists the relationships and the measures in its data model, and shows the pivot as a PivotTable over the model, which it refreshes.",
                check: "showcase-download-data-model",
              }}
            />
          </>
        }
        task={
          <>
            Orders, Products and Regions, joined by their keys, and one pivot across them. Group
            orders by a column of another table, add a DAX measure, then repeat a product ID and see
            what the pivot shows.
          </>
        }
        title="One pivot across related tables"
      />
    </NoHydration>
  );
}
