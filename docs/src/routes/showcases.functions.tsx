import { pageMeta } from "@docs/lib/seo.js";
import { FAMILIES, FUNCTION_NAMES } from "@docs/showcases/scenarios/functions.js";
import FunctionsSnippet from "@docs/showcases/snippets/functions.mdx";
import FunctionsSnippetSource from "@docs/showcases/snippets/functions.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { FunctionFamiliesDiagram } from "../art/explain-diagrams.js";
import { Island } from "../islands/Island.js";
import { FunctionsStage } from "../showcases/functions/FunctionsStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";

import artStylesheet from "../art/art.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/functions")({
  head: () => ({
    meta: pageMeta(
      "Excel functions by engine family — Sheetwrite showcases",
      "Engineering, financial, statistics, information, LOOKUP, TRIMRANGE, GETPIVOTDATA and REGEX functions, calculated live as you change their inputs.",
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
    ],
  }),
  component: FunctionsShowcase,
});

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

function FunctionsShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        explain={
          <ShowcaseSection
            id="functions-notes"
            figure={<FunctionFamiliesDiagram />}
            title="Where they run"
          >
            <ul>
              <li>
                Engineering, financial, the Excel 2007 statistics names, byte-width text functions (
                <code>LENB</code>, <code>LEFTB</code> and the rest) and <code>GETPIVOTDATA</code>{" "}
                load with their engine family the first time a formula calls them; until then the
                cell shows <code>#LOADING!</code>.
              </li>
              <li>
                <code>LOOKUP</code> and the information functions run in the engine&apos;s primary
                module.
              </li>
              <li>
                A reference to another workbook keeps its text and reads the values saved for its
                link. Update Values asks your app for the linked workbook&apos;s current values; a
                link with no saved values shows <code>#REF!</code>.
              </li>
            </ul>
          </ShowcaseSection>
        }
        code={{
          title: "The code behind it",
          Snippet: FunctionsSnippet,
          source: FunctionsSnippetSource,
        }}
        eyebrow="Formulas"
        facts={[
          { label: "Families", value: FAMILIES.length.toLocaleString("en") },
          { label: "Functions shown", value: FUNCTION_NAMES.length.toLocaleString("en") },
          { label: "Engine", value: "@sheetwrite/wasm", code: true },
        ]}
        guide={{ href: "/docs/reference/formula-functions/", label: "Browse every function" }}
        id="functions"
        stage={
          <Island
            component={FunctionsStage}
            name="showcase-functions"
            props={{
              families: FAMILIES.map(family_choice),
              firstFamily: family_choice(FAMILIES[0]),
            }}
          />
        }
        task={
          <>
            Pick a family of Excel functions added in 0.7.0, change an input, and watch each result
            recalculate. Column F reads every formula back with <code>FORMULATEXT</code>.
          </>
        }
        title="Excel functions, calculated live"
      ></ShowcasePage>
    </NoHydration>
  );
}
