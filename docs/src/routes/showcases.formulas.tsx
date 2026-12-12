import { functionCount } from "@docs/generated/formula-summary.json";
import { pageMeta } from "@docs/lib/seo.js";
import { FORMULA_PANELS, ORDER_ROWS, PLAYGROUND } from "@docs/showcases/scenarios/formulas.js";
import { FAMILIES, FUNCTION_NAMES } from "@docs/showcases/scenarios/functions.js";
import FormulasSetupSnippet from "@docs/showcases/snippets/formulas-setup.mdx";
import FormulasSetupSnippetSource from "@docs/showcases/snippets/formulas-setup.mdx?source";
import FunctionsSnippet from "@docs/showcases/snippets/functions.mdx";
import FunctionsSnippetSource from "@docs/showcases/snippets/functions.mdx?source";
import { cellA1 } from "@sheetwrite/core";
import { createFileRoute } from "@tanstack/solid-router";
import { For } from "solid-js";
import { NoHydration } from "solid-js/web";

import { EngineApiDiagram, FunctionFamiliesDiagram } from "../art/explain-diagrams.js";
import { Island } from "../islands/Island.js";
import { FormulasStage } from "../showcases/formulas/FormulasStage.js";
import { FunctionsStage } from "../showcases/functions/FunctionsStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcaseTabsPage } from "../showcases/layout/ShowcasePage.js";

import artStylesheet from "../art/art.css?url";
import stylesheet from "../styles/showcases/formulas.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

const description =
  "Thirteen live formulas over 20,000 orders: GROUPBY, PIVOTBY, statistics, LINEST, NPV, LAMBDA and spills. Then Excel's function families, calculated live: engineering, financial, statistics, information, LOOKUP, TRIMRANGE, GETPIVOTDATA and REGEX.";

export const Route = createFileRoute("/showcases/formulas")({
  head: () => ({
    meta: pageMeta(
      "Formulas and Excel functions, calculated live — Sheetwrite showcases",
      description,
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
      { rel: "stylesheet", href: stylesheet },
    ],
  }),
  component: FormulasShowcase,
});

/** Each panel's anchor in A1 notation, for the recipe list. */
const ADDRESSES = Object.fromEntries(
  FORMULA_PANELS.map((panel) => [panel.id, cellA1(panel.row, panel.col)]),
);
const PANEL_FAMILIES = [...new Set(FORMULA_PANELS.flatMap((panel) => panel.families))];

/** What the panel shows of a family. */
function family_choice(family: (typeof FAMILIES)[number]) {
  return {
    id: family.id,
    label: family.label,
    summary: family.summary,
    firstInput: family.inputs[0],
    formulaNames: family.formulas.map((formula) => formula.name),
  };
}

function FormulasShowcase() {
  return (
    <NoHydration>
      <ShowcaseTabsPage
        id="formulas"
        label="Formulas"
        tabs={[
          {
            id: "analysis",
            label: "Analysis formulas",
            title: "Ask the data. Watch the answer spill.",
            task: (
              <>
                {FORMULA_PANELS.length} live formulas summarize {ORDER_ROWS.toLocaleString("en")}{" "}
                orders: grouping, statistics, a regression, finance, a database query, LAMBDA
                helpers and regex. Change the data and every answer recalculates.
              </>
            ),
            facts: [
              { label: "Functions", value: functionCount.toLocaleString("en") },
              { label: "Orders", value: ORDER_ROWS.toLocaleString("en") },
              { label: "Live formulas", value: FORMULA_PANELS.length.toLocaleString("en") },
            ],
            stage: (
              <Island
                component={FormulasStage}
                name="showcase-formulas"
                props={{
                  addresses: ADDRESSES,
                  playgroundAddress: cellA1(PLAYGROUND.row, PLAYGROUND.col),
                }}
              />
            ),
            explain: (
              <ShowcaseSection
                id="formulas-engines"
                figure={<EngineApiDiagram />}
                title="One engine, loaded by family"
              >
                <p>
                  <code>@sheetwrite/wasm</code> computes every function on this page. Each family of
                  functions loads the first time a formula needs it, and its cells show{" "}
                  <code>#GETTING_DATA</code> until then. The function families added in 0.7.0 are on
                  the <a href="#functions">Function families tab</a>.
                </p>
                <ul aria-label="Families on this page" class="sw-fx-families">
                  <For each={PANEL_FAMILIES}>{(family) => <li>{family}</li>}</For>
                </ul>
              </ShowcaseSection>
            ),
            code: {
              title: "Initialize the engine",
              Snippet: FormulasSetupSnippet,
              source: FormulasSetupSnippetSource,
            },
            guide: {
              href: "/docs/reference/formula-functions/",
              label: "See every supported function",
            },
          },
          {
            id: "functions",
            label: "Function families",
            title: "Excel functions, calculated live",
            task: (
              <>
                Pick a family of Excel functions, change an input, and watch each result
                recalculate. Column F reads every formula back with <code>FORMULATEXT</code>.
              </>
            ),
            facts: [
              { label: "Families", value: FAMILIES.length.toLocaleString("en") },
              { label: "Functions shown", value: FUNCTION_NAMES.length.toLocaleString("en") },
              { label: "Engine", value: "@sheetwrite/wasm", code: true },
            ],
            stage: (
              <Island
                component={FunctionsStage}
                hydrate="open"
                name="showcase-functions"
                props={{
                  families: FAMILIES.map(family_choice),
                  firstFamily: family_choice(FAMILIES[0]),
                }}
              />
            ),
            explain: (
              <ShowcaseSection
                id="functions-notes"
                figure={<FunctionFamiliesDiagram />}
                title="Where they run"
              >
                <ul>
                  <li>
                    Engineering, financial, the Excel 2007 statistics names, byte-width text
                    functions (<code>LENB</code>, <code>LEFTB</code> and the rest) and{" "}
                    <code>GETPIVOTDATA</code> load with their engine family the first time a formula
                    calls them; until then the cell shows <code>#GETTING_DATA</code>.
                  </li>
                  <li>
                    <code>LOOKUP</code> and the information functions run in the engine&apos;s
                    primary module.
                  </li>
                  <li>
                    A reference to another workbook keeps its text and reads the values saved for
                    its link. Update Values asks your app for the linked workbook&apos;s current
                    values; a link with no saved values shows <code>#REF!</code>.
                  </li>
                </ul>
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: FunctionsSnippet,
              source: FunctionsSnippetSource,
            },
            guide: { href: "/docs/reference/formula-functions/", label: "Browse every function" },
          },
        ]}
      />
    </NoHydration>
  );
}
