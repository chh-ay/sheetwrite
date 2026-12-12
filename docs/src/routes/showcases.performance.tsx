import speedStory from "@docs/generated/landing-story.html?raw";
import { formatBytes } from "@docs/lib/format.js";
import { pageMeta } from "@docs/lib/seo.js";
import {
  FORMULA_COUNT,
  LOOKUPS,
  PRICE_CHANGE_CELL,
  ROWS,
  SERIES_LENGTH,
} from "@docs/showcases/scenarios/recalculation.js";
import {
  COMPARISON_EVIDENCE,
  INTERACTION_EVIDENCE,
  PAGE_LATENCY_MS,
  PAGED_EVIDENCE,
  SCALE_COLUMNS,
  SCALE_LOGICAL_CELLS,
  SCALE_ROWS,
} from "@docs/showcases/scenarios/scale.js";
import RecalculationSnippet from "@docs/showcases/snippets/recalculation.mdx";
import RecalculationSnippetSource from "@docs/showcases/snippets/recalculation.mdx?source";
import { createFileRoute } from "@tanstack/solid-router";
import { For, Show } from "solid-js";
import { NoHydration } from "solid-js/web";

import { PagingDiagram, RecalculationDiagram } from "../art/diagrams.js";
import { Island } from "../islands/Island.js";
import { ShowcaseSection } from "../showcases/layout/ShowcaseLayout.js";
import { ShowcaseTabsPage } from "../showcases/layout/ShowcasePage.js";
import { PerformanceDiagnostics } from "../showcases/performance/PerformanceDiagnostics.js";
import { PerformanceStage } from "../showcases/performance/PerformanceStage.js";
import { FirstCalculationFact } from "../showcases/recalculation/FirstCalculationFact.js";
import { RecalculationStage } from "../showcases/recalculation/RecalculationStage.js";
import PerformanceSnippet from "../showcases/snippets/performance.mdx";
import PerformanceSnippetSource from "../showcases/snippets/performance.mdx?source";

import artStylesheet from "../art/art.css?url";
import stylesheet from "../styles/showcases/performance.css?url";
import targetsStylesheet from "../styles/showcases/touch-targets.css?url";
import featureStylesheet from "@docs/styles/feature-showcases.css?url";
import layoutStylesheet from "@docs/styles/showcase-layout.css?url";

const description =
  "A live grid over 1,000,000 rows by 1,000 columns: windowed loading, a bounded cache, sparse edits and measured runtime evidence, in your browser.";

export const Route = createFileRoute("/showcases/performance")({
  head: () => ({
    meta: pageMeta(
      "One-billion-address Grid and live recalculation — Sheetwrite showcases",
      `${description} Or edit a cell under 100,000 formulas and time each recalculation and paint.`,
    ),
    links: [
      { rel: "stylesheet", href: artStylesheet },
      { rel: "stylesheet", href: targetsStylesheet },
      { rel: "stylesheet", href: layoutStylesheet },
      { rel: "stylesheet", href: featureStylesheet },
      { rel: "stylesheet", href: stylesheet },
    ],
  }),
  component: PerformanceShowcase,
});

const format_size = (bytes: number): string => formatBytes(bytes, { kib: 1, mib: 1, gib: 2 });

/** Below this change, the current value reads as unchanged rather than improved. */
const DELTA_FLAT_PERCENT = 0.5;
const DELTA_COARSE_PERCENT = 10;

interface InteractionWin {
  label: string;
  value: string;
  testId?: string;
  delta: { direction: "better" | "worse" | "flat"; text: string } | null;
  note: string;
}

/** Percentage change against the previous release. All four metrics are lower-is-better. */
function interaction_delta(current: number, previous: number | undefined) {
  if (previous === undefined || !Number.isFinite(current) || !Number.isFinite(previous)) {
    return null;
  }
  if (previous === 0) {
    return current === 0
      ? { direction: "flat" as const, text: "unchanged from the previous release" }
      : null;
  }
  const percent = ((current - previous) / previous) * 100;
  const magnitude = Math.abs(percent);
  if (magnitude < DELTA_FLAT_PERCENT) {
    return { direction: "flat" as const, text: "unchanged from the previous release" };
  }
  const shown = magnitude >= DELTA_COARSE_PERCENT ? magnitude.toFixed(0) : magnitude.toFixed(1);
  return {
    direction: percent < 0 ? ("better" as const) : ("worse" as const),
    text: `${shown}% ${percent < 0 ? "lower" : "higher"} than the previous release`,
  };
}

/**
 * The four decision-record cards. Each states the current capture; a change
 * line appears only when the evidence file records a previous capture of the
 * same schema.
 */
function interaction_win_list(): InteractionWin[] {
  const { current, previous, ceilings } = INTERACTION_EVIDENCE;
  return [
    {
      label: "Lookup latency",
      value: `${current.lookupMedianNs.toFixed(2)} ns`,
      delta: interaction_delta(current.lookupMedianNs, previous?.lookupMedianNs),
      note: `Median address lookup. p95 ${current.lookupP95Ns.toFixed(0)} ns, release ceiling ${ceilings.lookupP95Ns.toLocaleString("en-US")} ns.`,
    },
    {
      label: "Inverse index",
      value: format_size(current.viewIndexBytes),
      delta: interaction_delta(current.viewIndexBytes, previous?.viewIndexBytes),
      note: `Retained inverse row index for 1,000,000 rows. Ceiling ${format_size(ceilings.inverseIndexBytes)}.`,
    },
    {
      label: "100 distant edits",
      value: format_size(current.dirty100Bytes),
      delta: interaction_delta(current.dirty100Bytes, previous?.dirty100Bytes),
      note: `Retained dirty-cell memory: sparse edits stay sparse. Ceiling ${format_size(ceilings.dirty100Bytes)}.`,
    },
    {
      label: "Owned cold long task",
      value: `${current.coldOwnedLongTaskMs.toFixed(1)} ms`,
      testId: "scale-evidence-cold",
      delta: interaction_delta(current.coldOwnedLongTaskMs, previous?.coldOwnedLongTaskMs),
      note: `Longest Sheetwrite-owned task during a cold page load. Ceiling ${ceilings.ownedColdLongTaskMs} ms.`,
    },
  ];
}

/** The disclosure summary the performance sections share. */
function DisclosureSummary(props: Readonly<{ title: string; note: string }>) {
  return (
    <summary>
      <span class="sw-sp-disclosure-copy">
        <strong>{props.title}</strong>
        <small>{props.note}</small>
      </span>
      <span aria-hidden="true" class="sw-sp-disclosure-chevron">
        ›
      </span>
    </summary>
  );
}

/** Recorded evidence: the speed comparison, the decision-record cards and their sources. */
function EvidenceSection() {
  return (
    <section aria-labelledby="evidence-title" class="sw-sp-section sw-sp-proof" id="evidence">
      <div class="sw-sp-proof-heading">
        <div>
          <h2 class="sw-showcase__section-title" id="evidence-title">
            Measured against other grids as the sheet grows
          </h2>
        </div>
        <p>
          Repeated measured runs, recorded by the benchmark suite: the Grid never needs a resident
          billion-cell matrix.
        </p>
      </div>

      <div class="sw-sp-proof-layout">
        <Show when={COMPARISON_EVIDENCE.available && speedStory !== ""}>
          <article class="sw-sp-scale-curve" data-testid="scale-evidence-compare">
            {/* Built at docs generation from committed captures; every text value is escaped. */}
            <div class="speed-story-host" id="speed-story" innerHTML={speedStory} />
          </article>
        </Show>

        <div class="sw-sp-proof-wins" data-testid="scale-evidence-interaction">
          <For each={interaction_win_list()}>
            {(win) => (
              <article>
                <span>{win.label}</span>
                <div class="sw-sp-proof-wins__value">
                  <strong data-testid={win.testId}>{win.value}</strong>
                  <Show when={win.delta}>
                    {(delta) => (
                      <span class="sw-sp-evidence-delta" data-direction={delta().direction}>
                        {delta().text}
                      </span>
                    )}
                  </Show>
                </div>
                <p>{win.note}</p>
              </article>
            )}
          </For>
        </div>
      </div>

      <details class="sw-sp-proof-sources">
        <DisclosureSummary
          note="3 committed evidence files"
          title="Inspect sources and methodology"
        />
        <div class="sw-sp-proof-sources__body">
          <section>
            <p class="sw-sp-provenance" data-testid="scale-evidence-paged-provenance">
              <code>{PAGED_EVIDENCE.source}</code>
              <span>
                {PAGED_EVIDENCE.protocol} · {PAGED_EVIDENCE.rows.toLocaleString("en")} rows ×{" "}
                {PAGED_EVIDENCE.columns} columns · {PAGED_EVIDENCE.pageRows}-row pages
              </span>
            </p>
            <dl class="sw-sp-proof-distribution" data-testid="scale-evidence-paged">
              <div>
                <dt>Startup</dt>
                <dd>{PAGED_EVIDENCE.startup.medianMs.toFixed(2)} ms median</dd>
                <dd>{PAGED_EVIDENCE.startup.p95Ms.toFixed(2)} ms p95</dd>
              </div>
              <div>
                <dt>First page</dt>
                <dd>{PAGED_EVIDENCE.firstPage.medianMs.toFixed(2)} ms median</dd>
                <dd>{PAGED_EVIDENCE.firstPage.p95Ms.toFixed(2)} ms p95</dd>
              </div>
              <div>
                <dt>Distant page</dt>
                <dd>{PAGED_EVIDENCE.distantPage.medianMs.toFixed(2)} ms median</dd>
                <dd>{PAGED_EVIDENCE.distantPage.p95Ms.toFixed(2)} ms p95</dd>
              </div>
              <div>
                <dt>Peak allocated</dt>
                <dd>{format_size(PAGED_EVIDENCE.peakAllocatedBytes)}</dd>
              </div>
            </dl>
          </section>
          <section>
            <p class="sw-sp-provenance" data-testid="scale-evidence-interaction-provenance">
              <code>{INTERACTION_EVIDENCE.source}</code>
              <span>
                {INTERACTION_EVIDENCE.protocol} · {INTERACTION_EVIDENCE.capture.samples} samples ·{" "}
                {INTERACTION_EVIDENCE.capture.browser} · commit{" "}
                {INTERACTION_EVIDENCE.capture.commit.slice(0, 10)}
              </span>
            </p>
          </section>
          <Show when={COMPARISON_EVIDENCE.available}>
            <section>
              <p class="sw-sp-provenance" data-testid="scale-evidence-compare-provenance">
                <code>{COMPARISON_EVIDENCE.source}</code>
                <span>
                  {COMPARISON_EVIDENCE.capture.browser} · {COMPARISON_EVIDENCE.capture.rounds}{" "}
                  rounds · commit {COMPARISON_EVIDENCE.capture.commit.slice(0, 10)}
                </span>
              </p>
            </section>
          </Show>
        </div>
      </details>

      <p class="sw-sp-note sw-sp-note--rule">
        The live source adds a measured {PAGE_LATENCY_MS} ms delay after its first request so
        loading remains observable. Live diagnostics and checked captures stay separate.
      </p>
    </section>
  );
}

/**
 * Each tab's islands hydrate when their tab is open; only the tab the page
 * opens on preloads its code, so a reader of one tab does not download the
 * other's demo.
 */
function PerformanceShowcase() {
  return (
    <NoHydration>
      <ShowcaseTabsPage
        id="performance"
        label="Performance"
        tabs={[
          {
            id: "scale",
            label: "Scale",
            title: "A billion cells. Within reach.",
            task: (
              <>
                Fly through {SCALE_ROWS.toLocaleString("en")} rows ×{" "}
                {SCALE_COLUMNS.toLocaleString("en")} columns of financial operations, or go to any
                cell. Only the tiles you visit load.
              </>
            ),
            facts: [
              { label: "Rows", value: SCALE_ROWS.toLocaleString("en") },
              { label: "Columns", value: SCALE_COLUMNS.toLocaleString("en") },
              { label: "Addresses", value: SCALE_LOGICAL_CELLS.toLocaleString("en") },
            ],
            stage: (
              <Island
                component={PerformanceStage}
                hydrate="open"
                name="showcase-performance"
                props={{
                  demoTitle: `Financial operations · ${SCALE_ROWS.toLocaleString("en")} × ${SCALE_COLUMNS.toLocaleString("en")}`,
                }}
              />
            ),
            explain: (
              <ShowcaseSection
                figure={<PagingDiagram />}
                id="performance-paging"
                title="What stays loaded"
              >
                <p>
                  Rows load in pages. The pages in view and the ones near them stay in memory,
                  within a budget for unedited pages. Pages further away are evicted, and your page
                  provider fetches them again when you scroll back.
                </p>
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: PerformanceSnippet,
              source: PerformanceSnippetSource,
            },
            guide: { href: "/docs/features/data/datasources/", label: "Read the datasource guide" },
            children: (
              <div class="sw-sp-page">
                <Island
                  component={PerformanceDiagnostics}
                  hydrate="open"
                  name="showcase-performance-diagnostics"
                  props={{}}
                />
                <EvidenceSection />
              </div>
            ),
          },
          {
            id: "recalculation",
            label: "Recalculation",
            title: `Recalculate ${ROWS.toLocaleString("en")} formulas, live`,
            task: (
              <>
                Change one cell that {ROWS.toLocaleString("en")} formulas read, or move{" "}
                {LOOKUPS.toLocaleString("en")} lookups. The page times each recalculation and paint
                in your browser.
              </>
            ),
            facts: [
              { label: "Rows", value: ROWS.toLocaleString("en") },
              { label: "Formulas", value: FORMULA_COUNT.toLocaleString("en") },
              {
                label: "Load and first calculation",
                value: (
                  <Island
                    component={FirstCalculationFact}
                    hydrate="open"
                    name="showcase-recalculation-fact"
                    props={{}}
                  />
                ),
              },
            ],
            stage: (
              <Island
                component={RecalculationStage}
                hydrate="open"
                name="showcase-recalculation"
                props={{
                  rows: ROWS,
                  lookups: LOOKUPS,
                  formulaCount: FORMULA_COUNT,
                  seriesLength: SERIES_LENGTH,
                  priceChangeCell: PRICE_CHANGE_CELL,
                }}
              />
            ),
            explain: (
              <ShowcaseSection
                id="recalculation-notes"
                figure={<RecalculationDiagram />}
                title="What the timings include"
              >
                <ul>
                  <li>
                    Last recalculation runs from the edit call until a dependent total is readable:
                    the engine marks the formulas that read the cell and calculates each once.
                  </li>
                  <li>
                    Frame painted adds the next frame the browser draws. Your device, browser and
                    other tabs change every number on this page.
                  </li>
                  <li>
                    The release benchmarks measure the same work on fixed machines; see{" "}
                    <a href="/docs/performance/formula-engine/">formula engine performance</a> for
                    their results.
                  </li>
                </ul>
              </ShowcaseSection>
            ),
            code: {
              title: "The code behind it",
              Snippet: RecalculationSnippet,
              source: RecalculationSnippetSource,
            },
            guide: {
              href: "/docs/concepts/calculation-engine/",
              label: "How the engine recalculates",
            },
          },
        ]}
      />
    </NoHydration>
  );
}
