import { pageMeta } from "@docs/lib/seo.js";
import {
  FORMULA_COUNT,
  OPEN_CELLS,
  openCellName,
} from "@docs/showcases/scenarios/formula-assist.js";
import FormulaAssistSnippet from "@docs/showcases/snippets/formula-assist.mdx";
import FormulaAssistSnippetSource from "@docs/showcases/snippets/formula-assist.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { NoHydration } from "solid-js/web";

import { Island } from "../islands/Island.js";
import { DemoVideo, type DemoTake, type DemoTakes } from "../showcases/formula-assist/DemoVideo.js";
import { FormulaAssistStage } from "../showcases/formula-assist/FormulaAssistStage.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcasePage } from "../showcases/layout/ShowcasePage.js";

import demoStylesheet from "../styles/showcases/demo-video.css?url";
import ghostStylesheet from "../styles/showcases/formula-assist.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

export const Route = createFileRoute("/showcases/formula-assist")({
  head: () => ({
    meta: pageMeta(
      "Formula assist — Sheetwrite showcases",
      "The formula bar predicts the rest of a formula from the sheet's own formulas and shows it as ghost text; Tab takes it. Try it on a sales sheet.",
      "/showcases/formula-assist/",
    ),
    links: [
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
      { rel: "stylesheet", href: demoStylesheet },
      { rel: "stylesheet", href: ghostStylesheet },
    ],
  }),
  component: FormulaAssistShowcase,
});

const MEDIA = "/media/formula-assist";

function take(name: string, width: number, height: number): DemoTake {
  return {
    width,
    height,
    poster: `${MEDIA}/${name}-poster.webp`,
    loop: { mp4: `${MEDIA}/${name}-loop.mp4`, webm: `${MEDIA}/${name}-loop.webm` },
    full: { mp4: `${MEDIA}/${name}-demo.mp4`, webm: `${MEDIA}/${name}-demo.webm` },
  };
}

/** The light and dark takes of one shape, as record-formula-assist.ts names them. */
function takes(name: "wide" | "narrow", width: number, height: number): DemoTakes {
  return { light: take(name, width, height), dark: take(`${name}-dark`, width, height) };
}

/** Recorded by docs/src/figures/record-formula-assist.ts at 60 fps. */
const WIDE = takes("wide", 960, 540);
const NARROW = takes("narrow", 390, 700);
const DEMO_LENGTH = "1:01";

function FormulaAssistShowcase() {
  return (
    <NoHydration>
      <ShowcasePage
        code={{
          title: "The code behind it",
          Snippet: FormulaAssistSnippet,
          source: FormulaAssistSnippetSource,
        }}
        explain={
          <>
            <ShowcaseSection id="formula-assist-demo" title="A recorded session">
              <Island
                component={DemoVideo}
                hydrate="visible"
                name="showcase-formula-assist-video"
                props={{
                  wide: WIDE,
                  narrow: NARROW,
                  label:
                    "A recorded session: totals, a share and a lookup typed in the formula bar",
                  duration: DEMO_LENGTH,
                }}
              />
            </ShowcaseSection>
            <ShowcaseSection id="formula-assist-how" title="How it predicts">
              <ul>
                <li>
                  The formulas above and below the cell, or left and right of it, moved to it as a
                  fill would move them. When both sides agree on one, the cell almost surely
                  continues it; a formula only one side gives is not suggested.
                </li>
                <li>
                  When the typed letters match only one function or sheet name, that name, and the
                  brackets that close calls with all their arguments.
                </li>
                <li>
                  A suggestion shows only when the benchmark measured it right at least 90% of the
                  time, from the workbook alone: no network, no AI.
                </li>
              </ul>
            </ShowcaseSection>
          </>
        }
        eyebrow="Formula assist"
        facts={[
          {
            label: "Formulas to learn from",
            value: String(FORMULA_COUNT - Object.keys(OPEN_CELLS).length),
          },
          { label: "Empty cells to fill", value: String(Object.keys(OPEN_CELLS).length) },
          { label: "Add-on", value: "@sheetwrite/formula-assist", code: true },
        ]}
        guide={{
          href: "/docs/features/formulas/formula-assist/",
          label: "Read the formula assist guide",
        }}
        id="formula-assist"
        stage={
          <Island
            component={FormulaAssistStage}
            name="showcase-formula-assist"
            props={{
              cells: {
                total: openCellName("total"),
                margin: openCellName("margin"),
                running: openCellName("running"),
              },
            }}
          />
        }
        task={
          <>
            Click the empty total and type <code>=</code> in the formula bar. It suggests the rest,
            from the formulas already on the sheet. Press Tab to accept it.
          </>
        }
        title="Start a formula, press Tab to finish it"
      />
    </NoHydration>
  );
}
