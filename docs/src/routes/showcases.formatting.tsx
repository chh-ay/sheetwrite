import { pageMeta } from "@docs/lib/seo.js";
import { FORMAT_OPTIONS } from "@docs/showcases/scenarios/formatting.js";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { FormattingImported } from "../showcases/formatting/FormattingImported.js";
import { FONT_FAMILIES, FormattingStage } from "../showcases/formatting/FormattingStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";
import FormattingSnippet from "../showcases/snippets/formatting.mdx";
import FormattingSnippetSource from "../showcases/snippets/formatting.mdx?source";
import { ExcelDownload } from "../showcases/ui/ExcelDownload.js";

import stylesheet from "../styles/showcases/formatting.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/formatting")({
  head: () => ({
    meta: pageMeta(
      "Formatting & number formats — Sheetwrite showcases",
      "Style a live operating budget: typography, alignment, borders, conditional formatting, mixed per-cell number formats, and an executable XLSX round-trip proof.",
      "/showcases/formatting/",
    ),
    links: [
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: stylesheet },
    ],
  }),
  component: FormattingShowcase,
});

function FormattingShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        explain={
          <ShowcaseSection id="formatting-notes" title="How formatting behaves">
            <ul>
              <li>
                Georgia, Arial and Courier New coexist with the theme font, and an unavailable
                family falls back to it. The ledger also shows bold, italic, underline, strike,
                wrap, three alignments and independently styled border sides.
              </li>
              <li>
                Number formats change the display, not the stored numbers. G3 opts out of a currency
                column with General; G15 inherits the column default. Negative variances keep a
                minus sign as well as their conditional fill.
              </li>
              <li>
                The controls are host UI calling <code>grid.styleRange</code>. For independent file
                fixtures and fidelity boundaries, open{" "}
                <a href="/showcases/interoperability/">spreadsheet interoperability</a>.
              </li>
            </ul>
            <p>The same ledger, cell by cell:</p>
            <div class="sw-table-frame">
              <table>
                <thead>
                  <tr>
                    <th>Cell and format</th>
                    <th>Stored value</th>
                    <th>Shown</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td class="sw-cell-short">G3, General</td>
                    <td class="sw-cell-short">84250.125</td>
                    <td class="sw-cell-short">84250.125</td>
                  </tr>
                  <tr>
                    <td class="sw-cell-short">G5, Currency</td>
                    <td class="sw-cell-short">84250.125</td>
                    <td class="sw-cell-short">$84,250.13</td>
                  </tr>
                  <tr>
                    <td class="sw-cell-short">D4, Currency</td>
                    <td class="sw-cell-short">-1500</td>
                    <td>-$1,500.00, with the conditional fill for a negative variance</td>
                  </tr>
                </tbody>
              </table>
            </div>
          </ShowcaseSection>
        }
        code={{
          title: "How it is built",
          Snippet: FormattingSnippet,
          source: FormattingSnippetSource,
        }}
        eyebrow="Formatting"
        facts={[
          { label: "Number formats", value: FORMAT_OPTIONS.length.toLocaleString("en") },
          { label: "Fonts", value: FONT_FAMILIES.length.toLocaleString("en") },
          { label: "Excel files", value: "@sheetwrite/xlsx", code: true },
        ]}
        guide={{ href: "/docs/features/formatting/styles/", label: "Read the styling guide" }}
        id="formatting"
        stage={
          <>
            <Island
              component={FormattingStage}
              name="showcase-formatting"
              props={{
                formats: FORMAT_OPTIONS.map((option) => ({
                  label: option.label,
                  code: option.code,
                })),
              }}
            />
            <Island
              component={ExcelDownload}
              hydrate="visible"
              name="showcase-excel-download"
              props={{
                filename: "sheetwrite-formatting.xlsx",
                opens:
                  "Excel shows the budget with its fonts, fills, borders, alignment and number formats, and the negative-variance fill as a conditional format.",
                check: "showcase-download-formatting",
              }}
            />
          </>
        }
        task="Style an operating budget with fonts, fills, borders and number formats. Then save it as .xlsx and open it again: every style comes back."
        title="Fonts, fills and number formats"
      >
        <Island component={FormattingImported} name="showcase-formatting-imported" props={{}} />
      </ShowcasePage>
    </NoHydration>
  );
}
