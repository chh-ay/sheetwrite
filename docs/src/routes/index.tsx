// Named imports, so only these numbers are read.
import { excelAgreement, excelRecordedChecks } from "@docs/generated/compatibility-summary.json";
import { functionCount } from "@docs/generated/formula-summary.json";
import landingBench from "@docs/generated/landing-bench.json";
import releaseFacts from "@docs/generated/release-facts.json" with { type: "json" };
import {
  FIRST_GRID_HREF,
  HOME_HINT,
  HOME_LEAD,
  HOME_SENTENCE,
  INSTALL_COMMAND,
  PACKAGE_MANAGERS,
  PLAN_TEXT,
} from "@docs/home-page/plan.js";
import ReactSnippet from "@docs/home-page/snippets/react.mdx";
import SvelteSnippet from "@docs/home-page/snippets/svelte.mdx";
import TypeScriptSnippet from "@docs/home-page/snippets/typescript.mdx";
import VueSnippet from "@docs/home-page/snippets/vue.mdx";
import { landingStructuredData, pageMeta, SITE_TITLE, siteDescription } from "@docs/lib/seo.js";
import { createFileRoute } from "@tanstack/solid-router";
import { type Component, For, type JSX, Show } from "solid-js";
import { NoHydration } from "solid-js/web";

import corePackage from "../../../packages/core/package.json" with { type: "json" };
import { SiteFrame } from "../components/SiteFrame.js";
import { REPOSITORY_URL } from "../components/SiteMenu.js";

import homeStylesheet from "@docs/styles/home.css?url";

/*
 * The home page is one sheet: its text stands in the cells of one grid of
 * columns and rows from the headline to the last line. This is its markup, as
 * a reader without script and a search engine see it; home/home.ts starts the
 * first sheet and the scenes in it.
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
    links: [{ rel: "stylesheet", href: homeStylesheet }],
  }),
  component: () => (
    <NoHydration>
      <Home />
    </NoHydration>
  ),
});

/** As many columns as the widest window shows. */
const COLUMN_LETTERS = Array.from({ length: 40 }, (_, index) =>
  index < 26 ? String.fromCharCode(65 + index) : `A${String.fromCharCode(39 + index)}`,
);
/** Row numbers for the longest layout, the phone's; the page's end cuts the rest. */
const PAGE_ROWS = Array.from({ length: 330 });
/** Empty rows in front of the plan: on a narrow window the texts stand below each other. */
const LEAD_ROWS = Array.from({ length: 13 }, (_, row) => ({ onlyNarrow: row >= 6 }));
const REST_ROWS = Array.from({ length: 14 });
const count = (amount: number): string => amount.toLocaleString("en");

function PlanRow(props: { readonly cells: readonly string[]; readonly class?: string }) {
  return (
    <div class={`sheet-row ${props.class ?? ""}`}>
      <b />
      <For each={COLUMN_LETTERS}>{(_, col) => <span>{props.cells[col()] ?? ""}</span>}</For>
    </div>
  );
}

/** The first screen as text. The grid takes its place, cell for cell. */
function FirstScreen() {
  return (
    <section class="start" style={{ "--rows": "25", "--narrow-rows": "33" }}>
      <div aria-hidden="true" class="before">
        <For each={LEAD_ROWS}>
          {(row) => <PlanRow cells={[]} class={row.onlyNarrow ? "only-narrow" : undefined} />}
        </For>
        <For each={PLAN_TEXT}>
          {(cells, row) => (
            <PlanRow
              cells={cells}
              class={row() === 0 || row() === PLAN_TEXT.length - 1 ? "strong" : undefined}
            />
          )}
        </For>
        <For each={REST_ROWS}>{() => <PlanRow cells={[]} />}</For>
      </div>
      <div aria-label="A sales plan you can edit" class="host" id="plan" role="region" />
      <i aria-hidden="true" class="list-arrow" />
      <h1 class="cells">
        A spreadsheet, <br />
        inside your app
      </h1>
      <p class="cells lead">{HOME_LEAD}</p>
      <a class="cells go" href={FIRST_GRID_HREF}>
        Build your first grid
      </a>
      <div class="cells get">
        <span aria-hidden="true">{PACKAGE_MANAGERS[0]}</span>
        <b aria-hidden="true">Copy</b>
        <code>{INSTALL_COMMAND}</code>
      </div>
      <p class="cells speaks">{HOME_SENTENCE}</p>
      <p class="cells hint">{HOME_HINT}</p>
    </section>
  );
}

const CANVASES = ["Evening", "Planet", "Rain", "Life", "Shops", "Words"] as const;

function Canvases() {
  return (
    <section aria-labelledby="canvas-title" class="canvas" data-live="" id="canvas">
      <div class="stage">
        <div class="picture">
          <img
            alt="A lake between mountains at sunset"
            class="on-light"
            loading="lazy"
            src="/home/canvas-light.png"
          />
          <img
            alt="A lake between mountains at night"
            class="on-dark"
            loading="lazy"
            src="/home/canvas-dark.png"
          />
          <canvas role="img" />
          <div aria-hidden="true" class="engine" inert />
        </div>
        <div aria-label="Canvases" class="sheets" role="tablist">
          <For each={CANVASES}>
            {(name, index) => (
              <button
                aria-selected={index() === 0}
                role="tab"
                tabindex={index() === 0 ? undefined : -1}
                type="button"
              >
                {name}
              </button>
            )}
          </For>
        </div>
        <div class="words">
          <div class="say">
            <p aria-hidden="true" class="early">
              Just numbers. Scroll on.
            </p>
            <h2 id="canvas-title">
              <span data-count>15,120</span> formulas make this canvas
            </h2>
          </div>
          <div class="controls">
            {/* oxlint-disable-next-line jsx-a11y/label-has-associated-control -- Solid's attribute is `for`. */}
            <label data-label for="canvas-number">
              Hour
            </label>
            <input data-number id="canvas-number" type="number" />
            <input aria-label="The same number, by dragging" data-slide type="range" />
            <input
              aria-label="Your words"
              autocomplete="off"
              data-words
              spellcheck={false}
              type="text"
            />
          </div>
          <p class="speed">
            <b data-took>–</b>for each step<span class="where">, in your browser</span>
          </p>
        </div>
      </div>
    </section>
  );
}

/** Each region's part of the largest revenue: the bars until the grid runs. */
const BARS = [
  ["North", 0.8],
  ["West", 1],
  ["South", 0.733],
  ["East", 0.712],
] as const;

function FollowYourEdit() {
  return (
    <section
      aria-labelledby="follow-title"
      class="follow"
      id="follow"
      style={{ "--rows": "24", "--narrow-rows": "47" }}
    >
      <h2 class="cells left" id="follow-title">
        Follow your edit
      </h2>
      <p class="cells lead">
        <span>Click the number and type another one, or drag it to the side.</span>
      </p>
      <div class="cells hero">
        {/* oxlint-disable-next-line jsx-a11y/label-has-associated-control -- Solid's attribute is `for`. */}
        <label for="hero">Units sold in the West</label>
        <input
          autocomplete="off"
          data-hero
          id="hero"
          inputmode="numeric"
          maxlength="4"
          value="140"
        />
        <i aria-hidden="true" class="handle" />
      </div>
      <div aria-hidden="true" class="trial" inert />
      <div class="cells quick">
        <b data-quick>–</b>
        <small data-quick-what>to recalculate, in your browser</small>
      </div>
      <div class="cells reach one" data-step="1">
        <small>
          Revenue <code data-formula="D3">=B9*C9</code>
        </small>
        <b data-follow="D3">$6,720</b>
      </div>
      <div class="cells reach total" data-step="2">
        <small>
          Total <code data-formula="D6">=SUM(D8:D11)</code>
        </small>
        <b data-follow="D6">$21,808</b>
      </div>
      <div aria-hidden="true" class="cells reach chart" data-step="3">
        <div class="bars">
          <For each={BARS}>
            {([region, part]) => (
              <span data-bar={region} style={{ "--part": String(part) }}>
                <small>{region}</small>
                <i />
              </span>
            )}
          </For>
        </div>
      </div>
      <div class="yours">
        <p class="border">Below this line, everything is yours</p>
        <div class="app" data-step="4">
          <small>Your app hears</small>
          <b data-heard>Nothing yet</b>
          <code class="call">grid.on("change", save)</code>
        </div>
        <div class="server" data-step="5">
          <small>Your server keeps</small>
          <b data-version>Version 1</b>
          <b class="past" data-past />
        </div>
        <p class="played">The server is played by this page. Nothing leaves your browser.</p>
      </div>
    </section>
  );
}

interface SceneProps {
  readonly name: string;
  readonly title: string;
  readonly lead: string;
  /** How many of the page's rows the scene takes, from wide to phone. */
  readonly rows: readonly [wide: number, narrow: number, phone: number];
  readonly children: JSX.Element;
}

function Scene(props: SceneProps) {
  return (
    <section
      aria-labelledby={`${props.name}-title`}
      class={`scene ${props.name}`}
      id={props.name}
      style={{
        "--rows": String(props.rows[0]),
        "--narrow-rows": String(props.rows[1]),
        "--phone-rows": String(props.rows[2]),
      }}
    >
      <h2 class="cells left" id={`${props.name}-title`}>
        {props.title}
      </h2>
      <p class="cells lead">
        <span>{props.lead}</span>
      </p>
      {props.children}
    </section>
  );
}

interface FrameworkCode {
  readonly id: string;
  readonly label: string;
  readonly snippet: Component;
  /** The name whose type shows until the reader clicks another one. */
  readonly firstType: string;
  /** On a phone its type stands right below its few lines. */
  readonly isShort?: boolean;
}

const FRAMEWORKS: readonly FrameworkCode[] = [
  {
    id: "typescript",
    label: "TypeScript",
    snippet: TypeScriptSnippet,
    firstType: "createGrid",
    isShort: true,
  },
  { id: "react", label: "React", snippet: ReactSnippet, firstType: "columns" },
  { id: "vue", label: "Vue", snippet: VueSnippet, firstType: "columns" },
  { id: "svelte", label: "Svelte", snippet: SvelteSnippet, firstType: "columns" },
];

function Code() {
  return (
    <Scene
      lead="The grid runs in the page. Your app keeps the data, and hears of every change."
      name="code"
      rows={[16, 24, 27]}
      title="That is all the code"
    >
      <div aria-label="Framework" class="cells frameworks" role="tablist">
        <For each={FRAMEWORKS}>
          {(framework, index) => (
            <button
              aria-controls={`code-${framework.id}`}
              aria-selected={index() === 0}
              id={`tab-${framework.id}`}
              role="tab"
              tabindex={index() === 0 ? 0 : -1}
              type="button"
            >
              {framework.label}
            </button>
          )}
        </For>
      </div>
      <For each={FRAMEWORKS}>
        {(framework, index) => (
          <div
            aria-labelledby={`tab-${framework.id}`}
            class="listing"
            data-short={framework.isShort ? "" : undefined}
            data-types-beside={framework.firstType}
            hidden={index() !== 0}
            id={`code-${framework.id}`}
            role="tabpanel"
          >
            <framework.snippet />
            <div aria-live="polite" class="type-place expressive-code" data-type-place />
          </div>
        )}
      </For>
    </Scene>
  );
}

const FIELDS = ["Region", "Product", "Channel", "Quarter"] as const;

function Choice(props: {
  readonly name: "rows" | "columns" | "show";
  readonly label: string;
  readonly options: readonly string[];
  readonly chosen: string;
}) {
  return (
    <div aria-label={props.label} class="choice" role="group">
      <span>{props.label}</span>
      <For each={props.options}>
        {(option) => (
          <button
            aria-pressed={option === props.chosen}
            type="button"
            {...{ [`data-${props.name}`]: option }}
          >
            {option}
          </button>
        )}
      </For>
    </div>
  );
}

function Reports() {
  return (
    <Scene
      lead="Each square is an order. Group them in another way: the pivot table counts again, and every order moves to its new row."
      name="reports"
      rows={[35, 43, 50]}
      title="Your customers build the report"
    >
      {/* Once the sheet runs, these stand in its cells; the buttons stay for screen readers and the keyboard. */}
      <div class="cells choose">
        <Choice chosen="Region" label="Group by" name="rows" options={FIELDS} />
        <Choice chosen="Channel" label="then by" name="columns" options={FIELDS} />
        <Choice chosen="Orders" label="Show" name="show" options={["Orders", "Revenue"]} />
      </div>
      <div aria-label="Pivot table of made-up orders" class="host" id="pivot" role="region" />
      <canvas
        aria-label="Each order as a square, in the cells beside the row of the pivot table that counts it"
        class="orders"
        role="img"
      />
    </Scene>
  );
}

function ExcelFile() {
  return (
    <Scene
      lead="It opens as it is: formulas, looks, charts and pivot tables. It stays in the browser, and goes back out as .xlsx."
      name="file"
      rows={[31, 35, 39]}
      title="They bring their Excel file"
    >
      <div class="cells strip">
        <label class="pick">
          Open your own file
          <input accept=".xlsx,.xlsm" data-file type="file" />
        </label>
        <button data-save type="button">
          Save as .xlsx
        </button>
        <div aria-live="polite" class="about">
          <strong data-name>bakery-2027.xlsx</strong>
          <span>
            <b data-sheets>–</b>, <b data-formulas>–</b>, <b data-charts>–</b>
          </span>
        </div>
        <div>
          <strong data-time>–</strong>to open it
        </div>
        <div data-lost-cell>
          <strong data-lost>–</strong>
          <span data-lost-what>was lost</span>
        </div>
      </div>
      <div aria-label="The opened Excel file" class="live opened" role="region">
        <div class="host" id="opened" />
        <p aria-hidden="true" class="drop">
          Drop it here
        </p>
      </div>
    </Scene>
  );
}

function TwoPeople() {
  return (
    <Scene
      lead="Change a number in your sheet. Then pull Ana’s plug: both go on, and their changes join when she is back."
      name="people"
      rows={[18, 34, 36]}
      title="Two people plan together"
    >
      <p class="cells who you">You</p>
      <p class="cells who server">
        <small>Your server, version</small> <b data-head>1</b>
      </p>
      <p class="cells who ana">
        Ana <small>played by this page</small>
      </p>
      <div aria-label="Your sheet" class="live mine" role="region">
        <div class="host" id="mine" />
      </div>
      <div aria-hidden="true" class="way" />
      <div aria-hidden="true" class="covers" />
      <canvas aria-hidden="true" class="flights" />
      <p class="cells waits" data-waits>
        Both have it.
      </p>
      <div aria-label="Ana’s sheet" class="live hers" role="region">
        <div class="host" id="hers" />
      </div>
      <button aria-pressed="false" class="cells plug" data-plug type="button">
        Pull Ana’s plug
      </button>
    </Scene>
  );
}

function MillionRows() {
  return (
    <Scene
      lead="They stay on your server. A square stands for 256 orders, and lights up when the grid asks for some of them."
      name="million"
      rows={[23, 38, 36]}
      title="A million rows to scroll"
    >
      <div aria-label="A sheet with a million orders" class="live orders-of-server" role="region">
        <div class="host" id="orders" />
      </div>
      <canvas
        aria-label="A wall of 3,907 squares, one for each page of the million orders. The loaded ones are lit."
        class="wall"
        role="img"
      />
      <div class="cells loaded">
        <p>
          <b data-loaded>0</b> of 1,000,000 orders came here
        </p>
        <p>
          <b data-bytes>0 KB</b> of about <span data-all>–</span>
        </p>
        <Show when={landingBench.available && landingBench}>
          {(bench) => (
            <p class="measured">
              <b>{bench().heroStats.millionRowMedianMs} ms</b> to react with a million, on an{" "}
              {bench().capture.processor.split(" ").at(-1)}
            </p>
          )}
        </Show>
        <p class="how">Click into the sheet to scroll it, or press on the wall.</p>
      </div>
    </Scene>
  );
}

const WAYS: readonly (readonly [title: string, about: string, href: string])[] = [
  ["Build your first grid", "Five steps, about 40 lines.", FIRST_GRID_HREF],
  [
    "Open an Excel file",
    "Formulas, styles, charts and pivot tables come along. If something can’t be kept, a warning names it.",
    "/docs/import-export/xlsx-import/",
  ],
  [
    "Let two people edit",
    "Each sees where the other works. Edits made offline join when the connection is back.",
    "/docs/features/collaboration/",
  ],
  [
    "Load a million rows",
    "The grid asks your app for them page by page, as the reader scrolls.",
    "/docs/features/data/datasources/",
  ],
  [
    "Check our formulas",
    `${count(excelRecordedChecks)} results compared with those recorded in Excel. ${count(excelAgreement.identical)} are identical to the last bit.`,
    "/docs/reference/compatibility-results/",
  ],
  ["Look something up", `${count(functionCount)} functions, and every option.`, "/docs/reference/"],
];

const END: readonly (readonly [name: string, value: string, href: string])[] = [
  ["Works with", "React, Vue, Svelte or plain TypeScript", "/docs/frameworks/"],
  ["Licence", "MIT", `${REPOSITORY_URL}/blob/develop/LICENSE`],
  ["Source", "GitHub", REPOSITORY_URL],
  ["Release", releaseFacts.latest.version, releaseFacts.latest.href],
];

function Home() {
  return (
    <div class="sw-home">
      <SiteFrame activeHref="/" section="home" />
      <main id="main-content">
        <div aria-hidden="true" class="letters">
          <span class="corner" />
          <For each={COLUMN_LETTERS}>{(letter) => <span>{letter}</span>}</For>
          <canvas />
        </div>
        <FirstScreen />
        <Canvases />
        <div class="sw-home-rows">
          <div aria-hidden="true" class="lines">
            <div class="rows">
              <For each={PAGE_ROWS}>{() => <b />}</For>
            </div>
            <For each={COLUMN_LETTERS}>
              {(_, index) => <i style={{ "--n": String(index() + 1) }} />}
            </For>
            <canvas />
          </div>
          <div aria-hidden="true" class="numbers">
            <For each={PAGE_ROWS}>{() => <b />}</For>
          </div>
          <FollowYourEdit />
          <Code />
          <Reports />
          <ExcelFile />
          <TwoPeople />
          <MillionRows />
          <nav aria-label="Start here" class="ways" id="ways">
            <h2 class="cells left">What do you want to do?</h2>
            <ul>
              <For each={WAYS}>
                {([title, about, href]) => (
                  <li>
                    <a href={href}>
                      <strong>{title}</strong>
                      <span>{about}</span>
                    </a>
                  </li>
                )}
              </For>
            </ul>
          </nav>
          <footer class="end">
            <ul>
              <For each={END}>
                {([name, value, href]) => (
                  <li>
                    <a href={href}>
                      <small>{name}</small>
                      <b>{value}</b>
                    </a>
                  </li>
                )}
              </For>
            </ul>
          </footer>
        </div>
      </main>
    </div>
  );
}
