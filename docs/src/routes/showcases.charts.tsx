import { pageMeta } from "@docs/lib/seo.js";
import {
  CHART_TYPES,
  type ChartsSnapshot,
  type ChartTypeId,
  EDIT,
  FIXED_AXIS_TEXT,
  LEGEND_POSITIONS,
  type LegendId,
} from "@docs/showcases/scenarios/charts.js";
import ChartsSnippet from "@docs/showcases/snippets/charts.mdx";
import ChartsSnippetSource from "@docs/showcases/snippets/charts.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { ChartsStage } from "../showcases/charts/ChartsStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";
import { ExcelDownload } from "../showcases/ui/ExcelDownload.js";

import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/charts")({
  head: () => ({
    meta: pageMeta(
      "Charts — Sheetwrite showcases",
      "Combo, stacked, 100% stacked, area and radar charts over live cells, with data labels, a data table, legend and axis options. Edit a number and the chart follows; save as .xlsx and the chart comes back.",
      "/showcases/charts/",
    ),
    links: [
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
    ],
  }),
  component: ChartsShowcase,
});

const TYPES = (Object.keys(CHART_TYPES) as ChartTypeId[]).map((value) => ({
  value,
  ...CHART_TYPES[value],
}));
const LEGENDS = (Object.keys(LEGEND_POSITIONS) as LegendId[]).map((value) => ({
  value,
  label: LEGEND_POSITIONS[value],
}));

/** The chart as the page opens: the combo chart with its legend at the bottom. */
const PENDING: ChartsSnapshot = {
  type: "combo",
  labels: false,
  table: false,
  legend: "bottom",
  fixedAxis: false,
  edit: null,
  roundTrip: null,
};

function ChartsShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        code={{ title: "The code behind it", Snippet: ChartsSnippet, source: ChartsSnippetSource }}
        explain={
          <ShowcaseSection id="charts-how" title="How the chart reads the sheet">
            <ul>
              <li>
                Each series reads a range of cells. Change a value, add a formula or paste over the
                table, and the chart redraws with the new numbers.
              </li>
              <li>
                The combo chart plots the regions as columns and the margin as a line on a second
                axis at the right, as Excel's Clustered Column - Line on Secondary Axis does.
              </li>
              <li>
                The ribbon's Insert › Charts menu lists the same types. Select a chart for Chart
                Design, or double-click it to format its title, legend, axes, series and labels.
              </li>
              <li>
                Charts are saved in the .xlsx file as Excel charts, so Excel opens them as charts it
                can edit, not as pictures.
              </li>
            </ul>
          </ShowcaseSection>
        }
        eyebrow="Charts"
        facts={[
          { label: "Chart types", value: String(TYPES.length) },
          { label: "Series", value: "3 regions and the margin" },
          { label: "Add-on", value: "@sheetwrite/charts", code: true },
        ]}
        guide={{ href: "/docs/features/analysis/charts/", label: "Read the charts guide" }}
        id="charts"
        stage={
          <>
            <Island
              component={ChartsStage}
              hydrate="open"
              name="showcase-charts"
              props={{
                types: TYPES,
                legends: LEGENDS,
                edit: { cell: EDIT.cell, label: EDIT.label, step: EDIT.step },
                fixedAxis: FIXED_AXIS_TEXT,
                pending: PENDING,
              }}
            />
            <Island
              component={ExcelDownload}
              hydrate="visible"
              name="showcase-excel-download"
              props={{
                filename: "sheetwrite-charts.xlsx",
                opens:
                  "Excel opens the chart as a chart it can edit, with the type, data labels, data table, legend and axis bounds you set.",
                check: "showcase-download-charts",
              }}
            />
          </>
        }
        task={
          <>
            One chart over six months of sales. Switch it between combo, stacked, 100% stacked, area
            and radar, add data labels and a data table, and edit a number to watch it follow.
          </>
        }
        title="Excel's charts, drawn from live cells"
      />
    </NoHydration>
  );
}
