import ReactSnippet from "@docs/components/landing/snippets/react.mdx";
import SvelteSnippet from "@docs/components/landing/snippets/svelte.mdx";
import VanillaSnippet from "@docs/components/landing/snippets/vanilla.mdx";
import VueSnippet from "@docs/components/landing/snippets/vue.mdx";
// Named imports, so only these numbers are read.
import {
  editSequenceTests,
  excelDifferences,
  excelRecordedChecks,
  formulaTests,
  workbookTests,
} from "@docs/generated/compatibility-summary.json";
import { functionCount } from "@docs/generated/formula-summary.json";
import landingBench from "@docs/generated/landing-bench.json";
// The speed story: markup the docs generator built from the committed captures.
import speedStory from "@docs/generated/landing-story.html?raw";
import releaseFacts from "@docs/generated/release-facts.json" with { type: "json" };
import { landingStructuredData, pageMeta, SITE_TITLE, siteDescription } from "@docs/lib/seo.js";
import { type CapabilityGroup, CAPABILITY_INDEX } from "@docs/showcases/capability-index.js";
import { createFileRoute } from "@tanstack/solid-router";
import { For, type JSX, Show } from "solid-js";
import { NoHydration, resolveSSRNode } from "solid-js/web";

import corePackage from "../../../packages/core/package.json" with { type: "json" };
import { Glyph } from "../components/Glyph.js";
import { Icon } from "../components/Icon.js";
import { ArchitectureScene } from "../components/landing/ArchitectureScene.js";
import { CodeTabs } from "../components/landing/CodeTabs.js";
import { HeroSheet } from "../components/landing/HeroSheet.js";
import { StoryReel } from "../components/landing/StoryReel.js";
import { REPOSITORY_URL } from "../components/SiteMenu.js";
import { SiteTopbar } from "../components/SiteTopbar.js";
import { PackageCommand } from "../islands/content.js";
import { Island } from "../islands/Island.js";

import landingStylesheet from "@docs/styles/landing.css?url";

/*
 * The product landing, laid out on a sheet: ten columns and rows of one
 * height, with each block of text a merged cell that covers the lines under
 * it. The page is static; the hero's workbook, the architecture scene, the
 * story reel and the framework snippets are islands. The grid glow and the
 * install command's copy button are plain DOM (lib/landing.ts).
 */

export const Route = createFileRoute("/")({
  head: () => ({
    meta: pageMeta(SITE_TITLE, siteDescription(excelRecordedChecks)),
    scripts: [
      {
        type: "application/ld+json",
        children: landingStructuredData({
          description: siteDescription(excelRecordedChecks),
          version: corePackage.version,
        }),
      },
    ],
    links: [
      { rel: "stylesheet", href: landingStylesheet },
      // On a slow link Chromium paints a partly parsed body, and the rest of the
      // header or the hero's copy then arrives a frame later and pushes the
      // layout (a layout shift). Hold the first paint until the hero's sheet
      // starts, which comes after both; other browsers ignore it.
      { rel: "expect", href: "#landing-hero-sheet", blocking: "render" },
    ],
  }),
  component: LandingRoute,
});

interface LandingBenchSize {
  size: number;
  comparedScenarios: number;
  medianRatio: number;
  bestRatio: number;
  bestScenario: string;
  handsontableIncomplete: number;
}

interface LandingEvidence {
  capture: {
    commit: string;
    timestamp: string;
    browser: string;
    rounds: number;
    engineVersions: { sheetwrite: string; handsontable: string };
  };
  heroStats: {
    millionRowScenarios: number;
    millionRowMedianMs: number;
    millionRowHeapMb: number;
  };
  sizes: LandingBenchSize[];
}

interface LandingBenchData extends Partial<LandingEvidence> {
  available: boolean;
  /** Brotli-compressed downloads; absent when the size report or engine artifacts are incomplete. */
  downloads?: {
    coreFirstLoadBrotliBytes: number;
    primaryEngineBrotliBytes: number;
    smallestFamilyBrotliBytes: number;
    largestFamilyBrotliBytes: number;
  };
}

const BYTES_PER_KIB = 1024;

/** Whole kibibytes, the unit the size reports in the docs use. */
function kib(bytes: number): string {
  return `${Math.round(bytes / BYTES_PER_KIB)} KiB`;
}

function count(amount: number): string {
  return amount.toLocaleString("en");
}

/** The sheet's column letters, as its header row: ten on a wide screen, four on a phone. */
const COLUMN_LETTERS = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"] as const;
const INSTALL_COMMAND = "npm i @sheetwrite/core";

/** The rows that the landing snippets show, beside the code. */
const SAMPLE_ROWS = [
  ["Notebook", 12],
  ["Pen", 4],
  ["Folder", 9],
] as const;

/** Each framework's snippet, in CodeTabs' tab order, rendered once as markup. */
const SNIPPETS = [VanillaSnippet, ReactSnippet, VueSnippet, SvelteSnippet];

/** A link to another page of the site, with its trailing arrow. */
function MoreLink(props: {
  readonly href: string;
  readonly class?: string;
  children: JSX.Element;
}) {
  return (
    <a class={props.class} href={props.href}>
      {props.children}
      <Icon name="arrow-right" />
    </a>
  );
}

interface Fact {
  readonly value: string;
  readonly label: string;
}

/** One row of measured facts; a fact without its measurement is left out. */
function FactsRow(props: { readonly bench: LandingBenchData }) {
  const facts: Fact[] = [
    {
      value: count(excelRecordedChecks),
      label: `results checked against Excel, ${count(excelDifferences)} differ`,
    },
    { value: count(functionCount), label: "Excel functions" },
  ];
  const { heroStats: hero_stats, downloads } = props.bench;
  if (props.bench.available && hero_stats !== undefined) {
    facts.push({
      value: `${hero_stats.millionRowMedianMs} ms`,
      label: "median response with 1,000,000 rows, Linux x86-64",
    });
  }
  if (downloads !== undefined) {
    facts.push({
      value: kib(downloads.coreFirstLoadBrotliBytes),
      label: "to download the grid and its engine, Brotli",
    });
  }
  return (
    <section aria-label="Measured results" class="sw-lp-facts">
      <dl>
        <For each={facts}>
          {(fact) => (
            <div class="sw-cell">
              <dt>{fact.value}</dt>
              <dd>{fact.label}</dd>
            </div>
          )}
        </For>
      </dl>
      <MoreLink class="sw-cell sw-lp-facts__more" href="#benchmarks">
        How we measured
      </MoreLink>
    </section>
  );
}

function CapabilityRows(props: { readonly group: CapabilityGroup }) {
  return (
    <div class="sw-lp-group">
      <h3 class="sw-cell">{props.group.question}</h3>
      <ul>
        <For each={props.group.items}>
          {(item) => (
            <li>
              <a class="sw-cell sw-lp-row" href={item.href}>
                <span class="sw-lp-row__name">
                  <Glyph name={item.glyph} />
                  {item.name}
                </span>
                <span class="sw-lp-row__summary">{item.summary}</span>
                <span class="sw-lp-row__proof">
                  {item.proof}
                  <Icon name="arrow-right" />
                </span>
              </a>
            </li>
          )}
        </For>
      </ul>
    </div>
  );
}

interface Claim {
  readonly claim: string;
  readonly detail: string;
  readonly href: string;
  readonly link: string;
  /** The measured figures beside the claim. */
  readonly figures: readonly Fact[];
  /** Where and how the figures were taken. */
  readonly source: string;
}

function claims(evidence: LandingEvidence | undefined): Claim[] {
  const rows: Claim[] = [
    {
      claim: "It calculates what Excel calculates.",
      detail:
        "Each result is recorded in Excel itself, then compared. What Sheetwrite does not do is listed, with the reason.",
      href: "/docs/reference/compatibility-results/",
      link: "Read the checked results",
      figures: [
        { value: count(formulaTests), label: "formulas checked" },
        { value: count(editSequenceTests), label: "edit sequences" },
        { value: count(workbookTests), label: "whole workbooks" },
      ],
      source: `${count(excelRecordedChecks)} of them recorded from Excel, with ${count(excelDifferences)} differences.`,
    },
    {
      claim: "It opens your Excel file.",
      detail:
        "Formulas, styles, tables, charts and pivot tables come in and go back out. If something cannot be kept, a warning names it.",
      href: "/showcases/interoperability/",
      link: "Open, edit and save a workbook",
      figures: [
        {
          value: "Open, save",
          label: "charts, pivot tables, images and macros it cannot edit are kept as they were",
        },
        {
          value: "Edit, save",
          label: "a part your edit makes out of date is dropped, with a warning",
        },
      ],
      source: "The guide lists what is kept and what is dropped.",
    },
  ];
  if (evidence !== undefined) {
    rows.push({
      claim: "It stays fast at a million rows.",
      detail:
        "The grid draws only what is on screen. The engine recalculates only what changed. The method and the failed runs are published with the numbers.",
      href: "/showcases/performance/",
      link: "Scroll a billion cells",
      figures: [
        { value: `${evidence.heroStats.millionRowMedianMs} ms`, label: "median response" },
        { value: count(evidence.heroStats.millionRowScenarios), label: "interactions timed" },
        {
          value: `${evidence.heroStats.millionRowHeapMb} MB`,
          label: "memory with the rows loaded",
        },
      ],
      source: `1,000,000 rows, ${evidence.capture.browser}, Linux x86-64, median of ${evidence.capture.rounds} rounds.`,
    });
  }
  return rows;
}

const TWO_DIGITS = 2;

function ClaimsLedger(props: { readonly evidence: LandingEvidence | undefined }) {
  const rows = claims(props.evidence);
  return (
    <section aria-labelledby="landing-claims" class="sw-lp-ledger">
      <header class="sw-lp-head">
        <p class="sw-lp-eyebrow">Check it yourself</p>
        <h2 id="landing-claims">Each claim beside its proof.</h2>
      </header>
      <ol>
        <For each={rows}>
          {(row, index) => (
            <li>
              <span aria-hidden="true" class="sw-lp-ledger__number">
                {String(index() + 1).padStart(TWO_DIGITS, "0")}
              </span>
              <div class="sw-lp-ledger__claim">
                <h3>{row.claim}</h3>
                <p>{row.detail}</p>
                <MoreLink href={row.href}>{row.link}</MoreLink>
              </div>
              <div class="sw-lp-ledger__proof">
                <dl>
                  <For each={row.figures}>
                    {(figure) => (
                      <div>
                        <dt>{figure.value}</dt>
                        <dd>{figure.label}</dd>
                      </div>
                    )}
                  </For>
                </dl>
                <p>{row.source}</p>
              </div>
            </li>
          )}
        </For>
      </ol>
    </section>
  );
}

function LandingRoute() {
  return (
    <NoHydration>
      <Landing />
    </NoHydration>
  );
}

function Landing() {
  const bench = landingBench as LandingBenchData;
  const evidence: LandingEvidence | undefined =
    bench.available && bench.sizes && bench.heroStats && bench.capture
      ? { sizes: bench.sizes, heroStats: bench.heroStats, capture: bench.capture }
      : undefined;
  const { downloads } = bench;
  const release = releaseFacts.highlighted;
  return (
    <div class="sw-landing sw-sheet-page">
      <canvas aria-hidden="true" class="sw-landing__glow" />
      <SiteTopbar pathname="/" />
      <div aria-hidden="true" class="sw-sheet-ruler">
        <div>
          <For each={COLUMN_LETTERS}>{(letter) => <span>{letter}</span>}</For>
        </div>
      </div>

      <main class="sw-sheet" id="main-content">
        <section aria-labelledby="landing-title" class="sw-lp-hero">
          <div class="sw-cell sw-lp-hero__copy">
            <p class="sw-lp-eyebrow">Open-source spreadsheet library</p>
            <h1 id="landing-title">
              A real spreadsheet, <br />
              inside your app.
            </h1>
            <p class="sw-lp-hero__lede">
              Excel’s formulas, pivot tables, charts and .xlsx files, in a grid you add to your app.
              Your data stays in your app and on your server.
            </p>
            <div class="sw-lp-actions">
              <a class="sw-lp-button" href="/docs/start/">
                Get started
              </a>
              <span class="sw-lp-install">
                <code>{INSTALL_COMMAND}</code>
                <button
                  aria-label="Copy the install command"
                  data-copy={INSTALL_COMMAND}
                  type="button"
                >
                  <Icon name="copy" />
                  <Icon name="check" />
                </button>
              </span>
            </div>
            <p class="sw-lp-hero__meta">
              MIT licence. React, Vue, Svelte or plain TypeScript.{" "}
              <a href="/showcases/">See it run</a>
            </p>
          </div>
          <Island component={HeroSheet} name="landing-hero" props={{}} />
        </section>

        <FactsRow bench={bench} />

        <section aria-labelledby="landing-index" class="sw-lp-index">
          <header class="sw-cell sw-lp-index__head">
            <p class="sw-lp-eyebrow">What it does</p>
            <h2 id="landing-index">Everything a workbook needs, running live.</h2>
          </header>
          <For each={CAPABILITY_INDEX}>{(group) => <CapabilityRows group={group} />}</For>
        </section>

        <div class="sw-lp-rest">
          <ClaimsLedger evidence={evidence} />

          <section aria-labelledby="landing-how" class="sw-lp-section">
            <header class="sw-lp-head">
              <p class="sw-lp-eyebrow">How it works</p>
              <h2 id="landing-how">Three parts, each with one job.</h2>
              <p>
                The grid takes input and draws the cells. The engine stores the cells and
                recalculates. Your app decides what to save, and where.
              </p>
            </header>
            <Island
              component={ArchitectureScene}
              hydrate="visible"
              name="landing-architecture"
              props={{}}
            />
            <MoreLink class="sw-lp-more" href="/docs/concepts/runtime-ownership/">
              Read who owns what
            </MoreLink>
          </section>

          <section aria-labelledby="landing-stories" class="sw-lp-section">
            <header class="sw-lp-head">
              <p class="sw-lp-eyebrow">See it happen</p>
              <h2 id="landing-stories">The hard parts of a spreadsheet, handled.</h2>
              <p>
                Work that a table component leaves to you, shown step by step. Each story links to a
                live example.
              </p>
            </header>
            <Island component={StoryReel} hydrate="visible" name="landing-stories" props={{}} />
          </section>

          <section aria-labelledby="landing-code" class="sw-lp-section sw-lp-split">
            <header class="sw-lp-head">
              <p class="sw-lp-eyebrow">Start in minutes</p>
              <h2 id="landing-code">Add a grid in the framework you already use.</h2>
              <p>
                The same grid in React, Vue, Svelte or plain TypeScript. Each one creates it on
                mount, updates its options live and removes it on unmount.
              </p>
              <div class="sw-lp-split__install">
                <PackageCommand packages="@sheetwrite/core" />
              </div>
              <MoreLink class="sw-lp-more" href="/docs/start/first-grid/">
                Build your first grid
              </MoreLink>
            </header>
            <Island
              component={CodeTabs}
              hydrate="interaction"
              name="landing-code"
              omitFromPage={["panels"]}
              props={{ panels: SNIPPETS.map((Snippet) => resolveSSRNode(<Snippet />)) }}
            />
            <figure class="sw-lp-result">
              <table aria-label="The Grid the snippet renders">
                <thead>
                  <tr>
                    <th aria-hidden="true" />
                    <th scope="col">Product</th>
                    <th scope="col">Amount</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={SAMPLE_ROWS}>
                    {([product, amount], index) => (
                      <tr>
                        <th scope="row">{index() + 1}</th>
                        <td>{product}</td>
                        <td>{amount}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
              <figcaption>
                What every tab renders, with these rows. You can edit cells, undo, redo, copy and
                paste.
              </figcaption>
            </figure>
          </section>

          <section aria-labelledby="landing-engine" class="sw-lp-section sw-lp-engines">
            <header class="sw-lp-head">
              <p class="sw-lp-eyebrow">Formula engine</p>
              <h2 id="landing-engine">Every function, loaded when a formula needs it.</h2>
            </header>
            <div class="sw-lp-engines__choices">
              <article>
                <span>First load</span>
                <strong>@sheetwrite/wasm</strong>
                <p>
                  Comes with the core package: cell storage, recalculation and the common functions.
                </p>
                <Show when={downloads}>
                  {(sizes) => (
                    <p class="sw-lp-engines__size">
                      <b>{kib(sizes().primaryEngineBrotliBytes)}</b> WASM, Brotli
                    </p>
                  )}
                </Show>
                <pre class="sw-lp-engines__code">
                  <code>
                    <span class="sw-code-keyword">await</span>{" "}
                    <span class="sw-code-function">initSheetwrite</span>();
                  </code>
                </pre>
              </article>
              <article data-variant="full">
                <span>On first use</span>
                <strong>Extra function groups</strong>
                <p>
                  Grouping, pivots, LAMBDA, statistics, regression, finance, regex and matrices,
                  each loaded the first time a formula needs it.
                </p>
                <Show when={downloads}>
                  {(sizes) => (
                    <p class="sw-lp-engines__size">
                      <b>
                        {kib(sizes().smallestFamilyBrotliBytes)} to{" "}
                        {kib(sizes().largestFamilyBrotliBytes)}
                      </b>{" "}
                      each, Brotli
                    </p>
                  )}
                </Show>
                <pre class="sw-lp-engines__code">
                  <code>
                    <span class="sw-code-keyword">await</span>{" "}
                    <span class="sw-code-function">initSheetwrite</span>
                    {'({ engine: { preload: "all" } });'}
                  </code>
                </pre>
              </article>
            </div>
            <aside aria-labelledby="landing-new" class="sw-lp-new">
              <h3 id="landing-new">New in {release.version}</h3>
              <ul>
                <For each={release.highlights}>{(highlight) => <li>{highlight}</li>}</For>
              </ul>
              <MoreLink href={release.href}>Read what is new and the upgrade checklist</MoreLink>
            </aside>
          </section>

          <section aria-labelledby="landing-bench" class="sw-lp-section" id="benchmarks">
            <header class="sw-lp-head">
              <p class="sw-lp-eyebrow">Results you can check</p>
              <h2 id="landing-bench">Measured, not promised.</h2>
              <p>
                Median times of Sheetwrite and Handsontable
                {evidence ? ` ${evidence.capture.engineVersions.handsontable}` : ""} for the same
                interactions, with the lowest and highest round, measured in real browsers on each
                machine. Every interaction must give the correct result, and a failed run is shown
                as failed. Handsontable 19.0 is not compared, because it needs a licence key to try.
                Its release notes report faster text sorting and faster undo of removed rows, and
                new XLSX import and export, a formula bar and multiple sheets.
              </p>
            </header>
            <Show
              fallback={
                <p class="sw-lp-note">
                  No saved benchmark results are available yet. Run{" "}
                  <code>bun run --filter @sheetwrite/bench bench:render:scale</code> and then{" "}
                  <code>bun run docs:generate</code> to publish measured numbers here.
                </p>
              }
              when={evidence}
            >
              {/* Built at docs generation from committed captures; every text value is escaped. */}
              <div class="speed-story-host" id="speed-story" innerHTML={speedStory} />
              <p class="sw-lp-note">
                Both grids run in the same viewport with the same data and versions, and every timed
                step repaints on both sides.
              </p>
            </Show>
            <MoreLink class="sw-lp-more" href="/docs/performance/">
              See the full method and every result
            </MoreLink>
          </section>

          <section aria-labelledby="landing-close" class="sw-lp-close">
            <div>
              <h2 id="landing-close">Put a real spreadsheet in your product.</h2>
              <p>
                Start with the core package. Add every formula, or Excel file support, when you need
                them.
              </p>
            </div>
            <div class="sw-lp-actions">
              <a class="sw-lp-button" href="/docs/start/installation/">
                Read the docs
              </a>
              <a class="sw-lp-button sw-lp-button--ghost" href={REPOSITORY_URL}>
                View on GitHub
              </a>
            </div>
          </section>
        </div>
      </main>

      <footer class="sw-landing-footer">
        <div class="sw-landing-footer__inner">
          <div class="sw-landing-footer__brand">
            <strong>Sheetwrite</strong>
            <p>
              A spreadsheet library for web apps, built in Rust and WebAssembly, for any framework.
            </p>
            <span class="sw-landing-footer__meta">v{corePackage.version} · MIT licensed</span>
          </div>
          <nav aria-label="Footer" class="sw-landing-footer__nav">
            <div>
              <p class="sw-landing-footer__title">Start</p>
              <a href="/docs/start/installation/">Installation</a>
              <a href="/docs/start/first-grid/">First grid</a>
              <a href={releaseFacts.latest.href}>What's new</a>
            </div>
            <div>
              <p class="sw-landing-footer__title">Frameworks</p>
              <a href="/vanilla/">Vanilla</a>
              <a href="/react/">React</a>
              <a href="/vue/">Vue</a>
              <a href="/svelte/">Svelte</a>
            </div>
            <div>
              <p class="sw-landing-footer__title">Explore</p>
              <a href="/showcases/">Showcases</a>
              <a href="/docs/reference/formula-functions/">Formula functions</a>
              <a href="/docs/api/">API reference</a>
              <a href="/docs/performance/">Benchmarks</a>
            </div>
            <div>
              <p class="sw-landing-footer__title">Project</p>
              <a href={REPOSITORY_URL}>GitHub</a>
              <a href={`${REPOSITORY_URL}/issues`}>Issues</a>
              <a href="https://www.npmjs.com/package/@sheetwrite/core">npm</a>
            </div>
          </nav>
        </div>
      </footer>
    </div>
  );
}
