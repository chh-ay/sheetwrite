import { functionCount } from "@docs/generated/formula-summary.json";
import landingBench from "@docs/generated/landing-bench.json";
import type { CapabilityOwnerId } from "@docs/showcases/hub-inventory.js";
import { For, type JSX, Show } from "solid-js";

import { Icon } from "../../components/Icon.js";

/**
 * The showcase index's card art: a small, static picture of each example's
 * product surface, drawn in HTML and CSS (styles/showcases/hub-scenes.css)
 * with the site's colour tokens, so it is sharp at any scale and follows the
 * theme. Each picture holds the kind of sheet its example works on, with
 * labels, figures and formulas, so the feature reads at a glance. The card's
 * own title and summary describe the example, so the art is hidden from
 * assistive technology.
 */

/** One run of a formula's text, with the code colour class its role takes. */
interface FormulaPart {
  readonly text: string;
  readonly role?: "function" | "type" | "string" | "number" | "punctuation";
}

/**
 * Strings, function names, cell and table references, numbers and
 * punctuation, in that order of precedence. Anything else (a name such as
 * `region`) is plain text.
 */
const FORMULA_TOKEN =
  /("[^"]*")|([A-Z][A-Z0-9.]*)(?=\()|(\$?[A-Z]{1,3}\$?\d+(?::\$?[A-Z]{1,3}\$?\d+)?|[A-Z][A-Za-z]*\[[^\]]+\])|(\d+(?:\.\d+)?)|([=(),:;{}&])/g;

const FORMULA_ROLES = ["string", "function", "type", "number", "punctuation"] as const;

/** Splits a formula into coloured runs at render time, so the page ships no tokenizer. */
function formula_parts(src: string): FormulaPart[] {
  const parts: FormulaPart[] = [];
  let last = 0;

  for (const match of src.matchAll(FORMULA_TOKEN)) {
    if (match.index > last) parts.push({ text: src.slice(last, match.index) });
    const group = match.slice(1).findIndex((value) => value !== undefined);
    parts.push({ text: match[0], role: FORMULA_ROLES[group] });
    last = match.index + match[0].length;
  }
  if (last < src.length) parts.push({ text: src.slice(last) });

  return parts;
}

/** A formula in the code colours. */
function Formula(props: Readonly<{ src: string }>) {
  return (
    <For each={formula_parts(props.src)}>
      {(part) =>
        part.role === undefined ? (
          part.text
        ) : (
          <span class={`sw-code-${part.role}`}>{part.text}</span>
        )
      }
    </For>
  );
}

/** A formula bar: the name box, `fx`, and the formula, or what is typed so far. */
function FormulaBar(props: Readonly<{ cell: string; children: JSX.Element }>) {
  return (
    <span class="sw-hub-fx">
      <span class="sw-hub-fx__cell">{props.cell}</span>
      <i class="sw-hub-fx__fx">fx</i>
      <code class="sw-hub-fx__src">{props.children}</code>
    </span>
  );
}

/**
 * A cell of a miniature sheet. `tone` picks the cell's look; `num` right-aligns
 * it as a number; `wide` cells are dropped when the card is narrow.
 */
interface SheetCell {
  readonly text: string;
  readonly num?: boolean;
  readonly tone?: string;
  readonly wide?: boolean;
}

type SheetRow = readonly (string | SheetCell)[];

/**
 * A miniature sheet: rows of cells on one column template, so every column
 * lines up. `head` styles the first row as column headings; `letters` styles
 * the first row and column as the grid's column letters and row numbers;
 * `row_tones` marks whole rows; `narrow_columns` is the template once a
 * narrow card drops the wide cells.
 */
function Sheet(
  props: Readonly<{
    rows: readonly SheetRow[];
    columns: string;
    narrow_columns?: string;
    head?: boolean;
    letters?: boolean;
    row_tones?: Readonly<Record<number, string>>;
    class?: string;
  }>,
) {
  return (
    <span
      class={`sw-hub-sheet${props.class === undefined ? "" : ` ${props.class}`}`}
      data-head={props.head || undefined}
      data-letters={props.letters || undefined}
      style={{
        "--hub-columns": props.columns,
        "--hub-narrow-columns": props.narrow_columns ?? props.columns,
      }}
    >
      <For each={props.rows}>
        {(row, index) => (
          <span class="sw-hub-sheet__row" data-tone={props.row_tones?.[index()]}>
            <For each={row}>
              {(cell) => {
                const value = typeof cell === "string" ? { text: cell } : cell;
                return (
                  <span
                    class="sw-hub-sheet__cell"
                    data-num={value.num || undefined}
                    data-tone={value.tone}
                    data-wide={value.wide || undefined}
                  >
                    {value.text}
                  </span>
                );
              }}
            </For>
          </span>
        )}
      </For>
    </span>
  );
}

/**
 * A scene's frame: the picture, then a one-line caption under it. `id` names
 * the card's showcase; `look` the scene's styles, when several cards share them.
 */
function Scene(
  props: Readonly<{ id: string; look?: string; caption?: string; children: JSX.Element }>,
) {
  return (
    <span aria-hidden="true" class="sw-hub-art">
      <span class={`sw-hub-scene sw-hub-scene--${props.look ?? props.id}`} data-scene={props.id}>
        <span class="sw-hub-scene__stage">{props.children}</span>
        <Show when={props.caption}>
          <span class="sw-hub-scene__caption">{props.caption}</span>
        </Show>
      </span>
    </span>
  );
}

/* ── Spreadsheet: the whole app in miniature ─────────────────────────────── */

// The page's ribbon has no Review tab: Review holds Version History, which this workbook does not load.
const APP_MENU = ["File", "Home", "Insert", "Formulas", "Data", "View"] as const;

/** A Sales order as the showcase's workbook stores it: Date to Revenue, columns A to G. */
const APP_ORDERS = [
  ["1/2/2026", "North", "Avery", "Desk lamp", "2", "$39.50", "$79.00"],
  ["1/4/2026", "South", "Finley", "Webcam", "9", "$79.99", "$719.91"],
  ["1/6/2026", "East", "Emery", "Monitor arm", "16", "$89.00", "$1,424.00"],
  ["1/8/2026", "West", "Devon", "Headset", "23", "$112.00", "$2,576.00"],
  ["1/10/2026", "North", "Casey", "Keyboard", "7", "$64.25", "$449.75"],
] as const;

/**
 * The Sales sheet's first orders, with G2 selected. Only Date, Product and
 * Revenue are not `wide`, so a narrow card keeps just those three.
 */
const APP_ROWS: readonly SheetRow[] = [
  [
    "",
    "A",
    { text: "B", wide: true },
    { text: "C", wide: true },
    "D",
    { text: "E", wide: true },
    { text: "F", wide: true },
    "G",
  ],
  [
    "1",
    "Date",
    { text: "Region", wide: true },
    { text: "Rep", wide: true },
    "Product",
    { text: "Units", num: true, wide: true },
    { text: "Unit price", num: true, wide: true },
    { text: "Revenue", num: true },
  ],
  ...APP_ORDERS.map(([date, region, rep, product, units, price, revenue], index): SheetRow => [
    String(index + 2),
    { text: date, num: true },
    { text: region, wide: true },
    { text: rep, wide: true },
    product,
    { text: units, num: true, wide: true },
    { text: price, num: true, wide: true },
    index === 0 ? { text: revenue, num: true, tone: "selected" } : { text: revenue, num: true },
  ]),
];

/**
 * Empty rows under the orders, shown only when the card's pane is tall
 * enough (the desktop layout, where the app card spans two rows).
 */
const APP_SPARE_ROWS = 10;
const APP_ROWS_WITH_SPARES: readonly SheetRow[] = [
  ...APP_ROWS,
  ...Array.from({ length: APP_SPARE_ROWS }, (_, index): SheetRow => [
    String(APP_ROWS.length + index),
    "",
    { text: "", wide: true },
    { text: "", wide: true },
    "",
    { text: "", wide: true },
    { text: "", wide: true },
    "",
  ]),
];
const APP_SPARE_TONES: Readonly<Record<number, string>> = Object.fromEntries(
  Array.from({ length: APP_SPARE_ROWS }, (_, index) => [APP_ROWS.length + index, "spare"]),
);

function SpreadsheetScene() {
  return (
    <Scene caption="ribbon · name box · formula bar · sheet tabs" id="spreadsheet">
      <span class="sw-hub-app">
        <span class="sw-hub-app__menu">
          <For each={APP_MENU}>{(tab) => <i data-on={tab === "Home" || undefined}>{tab}</i>}</For>
        </span>
        <span class="sw-hub-app__ribbon">
          <span class="sw-hub-app__group">
            <span class="sw-hub-app__tools">
              <b data-glyph="paste" />
            </span>
            <small>Clipboard</small>
          </span>
          <span class="sw-hub-app__group">
            <span class="sw-hub-app__tools">
              {/* The font box cuts the page's font name short, as the real ribbon does. */}
              <u>Instrument…</u>
              <b>
                <strong>B</strong>
              </b>
              <b>
                <em>I</em>
              </b>
              <b>
                <ins>U</ins>
              </b>
            </span>
            <small>Font</small>
          </span>
          <span class="sw-hub-app__group" data-fold="24">
            <span class="sw-hub-app__tools">
              <b data-glyph="left" />
              <b data-glyph="center" />
              <b data-glyph="right" />
            </span>
            <small>Alignment</small>
          </span>
          <span class="sw-hub-app__group" data-fold="36">
            <span class="sw-hub-app__tools">
              <b>$</b>
              <b>%</b>
              <b>.00</b>
            </span>
            <small>Number</small>
          </span>
          <span class="sw-hub-app__group" data-fold="40">
            <span class="sw-hub-app__tools">
              <b>Σ</b>
              <b data-glyph="sort" />
            </span>
            <small>Editing</small>
          </span>
          <span class="sw-hub-app__more">⋯</span>
        </span>
        <FormulaBar cell="G2">
          <Formula src="=E2*F2" />
        </FormulaBar>
        <Sheet
          class="sw-hub-app__sheet"
          letters
          columns="auto 0.9fr 0.8fr 0.8fr 1.1fr 0.6fr 0.8fr 0.9fr"
          narrow_columns="auto 1fr 1.2fr 1fr"
          row_tones={APP_SPARE_TONES}
          rows={APP_ROWS_WITH_SPARES}
        />
        <span class="sw-hub-app__tabs">
          <i data-on="true">Sales</i>
          <i>Summary</i>
          <i>Targets</i>
          <i>+</i>
        </span>
      </span>
    </Scene>
  );
}

/* ── Analysis: a pivot beside the chart drawn from it ────────────────────── */

/** Two regions over four months, with the same EMEA dip in the table and in the line. */
const ANALYSIS_MONTHS = [
  { month: "Jan", americas: 84, emea: 61 },
  { month: "Feb", americas: 80, emea: 58 },
  { month: "Mar", americas: 90, emea: 41 },
  { month: "Apr", americas: 92, emea: 47 },
] as const;
const ANALYSIS_DIP = 2;
const ANALYSIS_CHART = { width: 120, height: 80, top: 100, inset: 6 } as const;

/** SVG points for one region's line, scaled to the chart. */
function analysis_points(region: "americas" | "emea"): { x: number; y: number }[] {
  const { width, height, top, inset } = ANALYSIS_CHART;
  const step = (width - 2 * inset) / (ANALYSIS_MONTHS.length - 1);

  return ANALYSIS_MONTHS.map((row, index) => ({
    x: inset + index * step,
    y: height - inset - (row[region] / top) * (height - 2 * inset),
  }));
}

function AnalysisLine(props: Readonly<{ region: "americas" | "emea"; series: string }>) {
  const points = analysis_points(props.region);
  return (
    <g data-series={props.series}>
      <polyline points={points.map((point) => `${point.x},${point.y}`).join(" ")} />
      <For each={points}>
        {(point, index) => (
          <circle
            cx={point.x}
            cy={point.y}
            data-dip={(props.region === "emea" && index() === ANALYSIS_DIP) || undefined}
            r="2.5"
          />
        )}
      </For>
    </g>
  );
}

function AnalysisScene() {
  const { width, height } = ANALYSIS_CHART;
  return (
    <Scene caption="one edit moves the pivot and the chart" id="analysis">
      <span class="sw-hub-analysis">
        <Sheet
          columns="auto auto auto"
          head
          row_tones={{ [ANALYSIS_DIP + 1]: "dip" }}
          rows={[
            [
              "Month",
              { text: "Americas", num: true, tone: "series-1" },
              { text: "EMEA", num: true, tone: "series-2" },
            ],
            ...ANALYSIS_MONTHS.map((row) => [
              row.month,
              { text: `${row.americas}k`, num: true },
              { text: `${row.emea}k`, num: true },
            ]),
          ]}
        />
        <svg class="sw-hub-analysis__chart" viewBox={`0 0 ${width} ${height}`}>
          <For each={[0.25, 0.5, 0.75]}>
            {(share) => <line x1="0" x2={width} y1={height * share} y2={height * share} />}
          </For>
          <AnalysisLine region="americas" series="1" />
          <AnalysisLine region="emea" series="2" />
        </svg>
      </span>
    </Scene>
  );
}

/* ── Data model: two related tables and a measure ───────────────────────── */

function ModelTable(props: Readonly<{ name: string; key_end: string; fields: readonly string[] }>) {
  return (
    <span class="sw-hub-model__table">
      <span class="sw-hub-model__name">{props.name}</span>
      <span class="sw-hub-model__field" data-key="true">
        {props.fields[0]}
        <b>{props.key_end}</b>
      </span>
      <For each={props.fields.slice(1)}>
        {(field) => <span class="sw-hub-model__field">{field}</span>}
      </For>
    </span>
  );
}

function DataModelScene() {
  return (
    <Scene caption="relationships · measures · pivots by related columns" id="data-model">
      <span class="sw-hub-model">
        <span class="sw-hub-model__tables">
          <ModelTable fields={["Product", "Order", "Amount"]} key_end="∗" name="Orders" />
          <i class="sw-hub-model__link" />
          <ModelTable fields={["Product", "Name", "Category"]} key_end="1" name="Products" />
        </span>
        <span class="sw-hub-model__measure">
          <code>
            Revenue := <Formula src="SUM(Orders[Amount])" />
          </code>
          <strong>$184,250</strong>
        </span>
      </span>
    </Scene>
  );
}

/* ── Dashboards: KPI cards, a chart and the slicer that filters both ────── */

/** Revenue by channel for the region the slicer picked; `share` is each bar's height of the tallest. */
const DASHBOARD_CHANNELS = [
  { channel: "Online", revenue: 214, share: 1 },
  { channel: "Retail", revenue: 121, share: 0.57 },
  { channel: "Partner", revenue: 78, share: 0.36 },
] as const;
const DASHBOARD_REGIONS = ["Americas", "APAC", "EMEA", "LATAM"] as const;

function DashboardsScene() {
  return (
    <Scene caption="KPI cards · PivotChart · one slicer filters both" id="dashboards">
      <span class="sw-hub-dash">
        <span class="sw-hub-dash__kpi">
          <small>Revenue</small>
          <strong>$413K</strong>
          <em>▲ 8.2%</em>
        </span>
        <span class="sw-hub-dash__kpi">
          <small>Orders</small>
          <strong>1,138</strong>
          <em>▲ 3.1%</em>
        </span>
        <span class="sw-hub-dash__chart">
          <small>Revenue by channel</small>
          <span class="sw-hub-dash__bars">
            <For each={DASHBOARD_CHANNELS}>
              {(bar) => (
                <span style={{ "--hub-bar": bar.share }}>
                  <b>${bar.revenue}K</b>
                  <i />
                  <small>{bar.channel}</small>
                </span>
              )}
            </For>
          </span>
        </span>
        <span class="sw-hub-dash__slicer">
          <small>Region</small>
          <For each={DASHBOARD_REGIONS}>
            {(region) => <i data-on={region === "Americas" || undefined}>{region}</i>}
          </For>
        </span>
      </span>
    </Scene>
  );
}

/* ── Saved queries: applied steps refreshing into a table ──────────────── */

const QUERY_STEPS = ["Source", "Filtered rows", "Grouped rows", "Sorted rows"] as const;

function QueriesScene() {
  return (
    <Scene caption="CSV feed · applied steps · refresh into a table" id="queries">
      <span class="sw-hub-queries">
        <span class="sw-hub-queries__steps">
          <small>Applied steps</small>
          <For each={QUERY_STEPS}>
            {(step, index) => (
              <i data-on={index() === QUERY_STEPS.length - 1 || undefined}>{step}</i>
            )}
          </For>
        </span>
        <span class="sw-hub-queries__result">
          <span class="sw-hub-queries__title">
            <span>RegionTotals</span>
            <b>
              <svg class="sw-hub-queries__refresh" viewBox="0 0 16 16">
                <path d="M13 8a5 5 0 1 1-1.6-3.7" />
                <path d="M12 1.5v3.2H8.8" />
              </svg>
              <span class="sw-hub-queries__status">Refreshed</span>
            </b>
          </span>
          <Sheet
            columns="1fr auto auto"
            narrow_columns="1fr auto"
            head
            rows={[
              ["Region", { text: "Revenue", num: true }, { text: "Orders", num: true, wide: true }],
              ["Americas", { text: "$48,210", num: true }, { text: "412", num: true, wide: true }],
              ["EMEA", { text: "$39,870", num: true }, { text: "351", num: true, wide: true }],
              ["APAC", { text: "$31,450", num: true }, { text: "276", num: true, wide: true }],
              ["LATAM", { text: "$12,980", num: true }, { text: "118", num: true, wide: true }],
            ]}
          />
        </span>
      </span>
    </Scene>
  );
}

/* ── Sort: a column sorted, with its header's indicator and menu ──────── */

/** Orders sorted by region A to Z, then by revenue, largest first. */
const SORTED_ORDERS = [
  ["ORD-1186", "Americas", "$4,920"],
  ["ORD-1042", "Americas", "$3,310"],
  ["ORD-1219", "Americas", "$1,775"],
  ["ORD-1107", "APAC", "$5,240"],
  ["ORD-1133", "APAC", "$2,080"],
] as const;

function SortScene() {
  return (
    <Scene caption="sort the cells in place, or only the view" id="sort">
      <span class="sw-hub-sort">
        <Sheet
          columns="auto 1fr auto"
          narrow_columns="1fr auto"
          head
          rows={[
            [
              { text: "Order", wide: true },
              { text: "Region", tone: "sort-up" },
              { text: "Revenue", num: true, tone: "sort-down" },
            ],
            ...SORTED_ORDERS.map(([order, region, revenue]) => [
              { text: order, wide: true },
              region,
              { text: revenue, num: true, tone: "sorted" },
            ]),
          ]}
        />
        <span class="sw-hub-sort__menu">
          <i>Sort A to Z</i>
          <i data-on="true">Sort Z to A</i>
          <i>Custom sort…</i>
        </span>
      </span>
    </Scene>
  );
}

/* ── Functions: a function's signature and its spilled result ─────────── */

const FUNCTION_CATEGORIES = ["Engineering", "Financial", "Statistics", "Regex"] as const;

function FunctionsScene() {
  return (
    <Scene caption="engineering to regex, calculated live" id="functions">
      <span class="sw-hub-functions">
        <span class="sw-hub-functions__categories">
          <For each={FUNCTION_CATEGORIES}>
            {(category) => <i data-on={category === "Engineering" || undefined}>{category}</i>}
          </For>
        </span>
        <FormulaBar cell="E5">
          <Formula src={'=CONVERT(B3,"km","mi")'} />
        </FormulaBar>
        <span class="sw-hub-functions__body">
          <Sheet
            class="sw-hub-functions__spill"
            columns="auto auto"
            head
            rows={[
              [
                { text: "Distance (km)", num: true },
                { text: "mi", num: true },
              ],
              [
                { text: "42.195", num: true },
                { text: "26.219", num: true, tone: "selected" },
              ],
            ]}
          />
          <span class="sw-hub-functions__chip">
            <b>CONVERT</b>(number, from_unit, to_unit)
          </span>
        </span>
      </span>
    </Scene>
  );
}

/* ── Recalculation: one changed price flowing into what reads it ─────── */

function RecalculationScene() {
  return (
    <Scene caption="one price change, every dependent recalculated" id="recalculation">
      <span class="sw-hub-recalc">
        <Sheet
          columns="auto 1fr auto auto auto"
          narrow_columns="auto 1fr auto auto"
          head
          row_tones={{ 2: "changed" }}
          rows={[
            [
              "SKU",
              { text: "Price", num: true },
              { text: "Units", num: true },
              { text: "Revenue", num: true },
              { text: "Looked up", num: true, wide: true },
            ],
            [
              "SKU-000411",
              { text: "$18.75", num: true },
              { text: "64", num: true },
              { text: "$1,200.00", num: true },
              { text: "$9.90", num: true, wide: true },
            ],
            [
              "SKU-000412",
              { text: "$26.50", num: true, tone: "edited" },
              { text: "120", num: true },
              { text: "$3,180.00", num: true, tone: "dependent" },
              { text: "$26.50", num: true, wide: true, tone: "dependent" },
            ],
            [
              "SKU-000413",
              { text: "$9.90", num: true },
              { text: "310", num: true },
              { text: "$3,069.00", num: true },
              { text: "$18.75", num: true, wide: true },
            ],
          ]}
        />
        <span class="sw-hub-recalc__total">
          <span>Total revenue</span>
          <code>
            <Formula src="=SUM(D1:D100000)" />
          </code>
          <strong>$2,418,350.00</strong>
        </span>
      </span>
    </Scene>
  );
}

/* ── Version history: versions by author, and the cells two of them differ in ── */

const VERSIONS = [
  { when: "Now", label: "Travel cut", author: "Sam Lee", who: "sam", on: true },
  { when: "14:32", label: "Revision", author: "You", who: "you", on: true },
  { when: "Mon", label: "Budget approved", author: "Sam Lee", who: "sam", named: true },
] as const;

function VersionHistoryScene() {
  return (
    <Scene caption="compare versions by author, restore a range" id="version-history">
      <span class="sw-hub-versions">
        <span class="sw-hub-versions__list">
          <For each={VERSIONS}>
            {(version) => (
              <span
                class="sw-hub-versions__item"
                data-named={("named" in version && version.named) || undefined}
                data-on={("on" in version && version.on) || undefined}
                data-who={version.who}
              >
                <b>{version.label}</b>
                <small>
                  {version.when} · {version.author}
                </small>
              </span>
            )}
          </For>
        </span>
        <Sheet
          columns="1fr auto auto"
          narrow_columns="1fr auto"
          head
          rows={[
            ["Line", { text: "Q2", num: true }, { text: "Year", num: true, wide: true }],
            [
              "Travel",
              { text: "9,800", num: true, tone: "changed-sam" },
              { text: "47,300", num: true, tone: "changed-sam", wide: true },
            ],
            ["Software", { text: "9,800", num: true }, { text: "39,200", num: true, wide: true }],
            [
              "Training",
              { text: "7,200", num: true, tone: "changed-you" },
              { text: "26,400", num: true, tone: "changed-you", wide: true },
            ],
            ["Office", { text: "21,000", num: true }, { text: "84,000", num: true, wide: true }],
          ]}
        />
      </span>
    </Scene>
  );
}

/* ── Million-row telemetry ──────────────────────────────────────────────── */

interface HubBenchData {
  readonly available: boolean;
  readonly heroStats?: { readonly millionRowMedianMs?: number };
}

/** The measured median interaction at a million rows, when the docs build has the evidence. */
const MEDIAN_MS = (landingBench as HubBenchData).available
  ? (landingBench as HubBenchData).heroStats?.millionRowMedianMs
  : undefined;

/** Frame bars: most frames short, a few longer ones while new rows page in. */
const FRAME_HEIGHTS = [
  28, 22, 44, 30, 58, 24, 90, 34, 26, 44, 30, 62, 24, 36, 70, 28, 40, 26,
] as const;

function PerformanceScene() {
  return (
    <Scene caption="scroll · edit · page rows in and out" id="performance">
      <span class="sw-hub-tele">
        <span class="sw-hub-tele__stats">
          <span>
            <strong>1,000,000</strong>
            <small>rows, paged</small>
          </span>
          <span>
            <Show
              fallback={
                <>
                  <strong>Worker</strong>
                  <small>renderer host</small>
                </>
              }
              when={MEDIAN_MS}
            >
              {(median) => (
                <>
                  <strong>{median()} ms</strong>
                  <small>median interaction</small>
                </>
              )}
            </Show>
          </span>
          <span class="sw-hub-tele__row">
            <strong>742,118</strong>
            <small>row in view</small>
          </span>
        </span>
        <span class="sw-hub-tele__bars">
          <For each={FRAME_HEIGHTS}>
            {(height) => (
              <i data-long={height >= 58 || undefined} style={{ "--hub-share": `${height}%` }} />
            )}
          </For>
        </span>
      </span>
    </Scene>
  );
}

/* ── Formulas: one formula spilling a live block ────────────────────────── */

/** Revenue by region and year, in millions; each total is its row's sum. */
const PIVOT_ROWS = [
  ["Americas", "5.1M", "5.8M", "10.9M"],
  ["EMEA", "4.6M", "4.9M", "9.5M"],
  ["APAC", "3.5M", "4.1M", "7.6M"],
  ["LATAM", "1.7M", "2.1M", "3.8M"],
] as const;

function FormulasScene() {
  return (
    <Scene caption={`${functionCount} function names · LAMBDA · spilled ranges`} id="formulas">
      <span class="sw-hub-spill">
        <FormulaBar cell="H2">
          <Formula src="=PIVOTBY(region, year, revenue, SUM)" />
        </FormulaBar>
        <Sheet
          class="sw-hub-spill__block"
          columns="auto auto auto auto"
          narrow_columns="auto auto auto"
          head
          rows={[
            [
              "",
              { text: "2025", num: true, wide: true },
              { text: "2026", num: true },
              { text: "Total", num: true },
            ],
            ...PIVOT_ROWS.map(([region, last_year, this_year, total]) => [
              region,
              { text: last_year, num: true, wide: true },
              { text: this_year, num: true },
              { text: total, num: true, tone: "total" },
            ]),
          ]}
        />
      </span>
    </Scene>
  );
}

/* ── Formula assist: ghost text completing a formula ───────────────────── */

function FormulaAssistScene() {
  return (
    <Scene caption="type = and Tab takes the suggestion" id="formula-assist">
      <span class="sw-hub-assist">
        <FormulaBar cell="C14">
          <span class="sw-code-punctuation">=</span>
          <i class="sw-hub-assist__caret" />
          <span class="sw-hub-assist__ghost">SUM(C2:C13)</span>
          <kbd>Tab</kbd>
        </FormulaBar>
        <Sheet
          class="sw-hub-assist__sheet"
          letters
          columns="auto auto 1fr 1fr"
          rows={[
            ["", "A", "B", "C"],
            ["11", "Oct", { text: "$58,400", num: true }, { text: "$31,200", num: true }],
            ["12", "Nov", { text: "$55,100", num: true }, { text: "$29,850", num: true }],
            ["13", "Dec", { text: "$63,900", num: true }, { text: "$34,400", num: true }],
            ["14", "Total", { text: "$684,250", num: true }, { text: "=", tone: "typing" }],
          ]}
        />
      </span>
    </Scene>
  );
}

/* ── Collaboration: two clients in one sheet, their edits in one sequence ── */

const COLLABORATION_LOG = [
  { seq: 41, client: "a", name: "Ana", cell: "B2" },
  { seq: 42, client: "b", name: "Bram", cell: "A3" },
  { seq: 43, client: "a", name: "Ana", cell: "B3" },
] as const;

function CollaborationScene() {
  return (
    <Scene caption="two clients, one sequenced log" id="collaboration">
      <span class="sw-hub-collab">
        <Sheet
          class="sw-hub-collab__sheet"
          letters
          columns="auto auto auto auto"
          narrow_columns="auto auto auto"
          rows={[
            ["", "A", "B", { text: "C", wide: true }],
            ["1", "Units", "Price", { text: "Total", wide: true }],
            [
              "2",
              { text: "120", num: true },
              { text: "$26.50", num: true, tone: "peer-a-done" },
              { text: "$3,180", num: true, wide: true },
            ],
            [
              "3",
              { text: "64", num: true, tone: "peer-b" },
              { text: "$18.75", num: true, tone: "peer-a" },
              { text: "$1,200", num: true, wide: true },
            ],
          ]}
        />
        <span class="sw-hub-collab__log">
          <small>seq</small>
          <For each={COLLABORATION_LOG}>
            {(entry) => (
              <span data-client={entry.client}>
                <b>{entry.seq}</b>
                {entry.name}
                <code>{entry.cell}</code>
              </span>
            )}
          </For>
        </span>
      </span>
    </Scene>
  );
}

/* ── Database: the durable commit log ──────────────────────────────────── */

const COMMITS = [
  { kind: "snapshot", label: "snapshot" },
  { kind: "commit", label: "c41" },
  { kind: "commit", label: "c42" },
  { kind: "commit", label: "c43" },
  { kind: "compact", label: "compact" },
  { kind: "reload", label: "reload" },
] as const;

function DatabaseScene() {
  return (
    <Scene caption="IndexedDB · append-only log · recovery" id="database">
      <span class="sw-hub-db">
        <span class="sw-hub-commits">
          <For each={COMMITS}>
            {(commit) => (
              <span class="sw-hub-commits__node" data-kind={commit.kind}>
                <i />
                <code>{commit.label}</code>
              </span>
            )}
          </For>
        </span>
        <Sheet
          class="sw-hub-db__log"
          columns="auto 1fr auto"
          head
          rows={[
            ["Commit", "Operation", { text: "Size", num: true }],
            ["c41", "set B2 = 1,250", { text: "212 B", num: true }],
            ["c42", "insert row 8", { text: "168 B", num: true }],
            ["c43", "format D2:D9", { text: "96 B", num: true }],
          ]}
        />
      </span>
    </Scene>
  );
}

/* ── Host rows: records sorted by ARR, each keeping its ID ─────────────── */

const HOST_ROWS = [
  { id: "#003", arr: "$92K", share: 92, edited: true },
  { id: "#005", arr: "$78K", share: 78 },
  { id: "#001", arr: "$60K", share: 60 },
  { id: "#004", arr: "$41K", share: 41 },
] as const;

function HostRowsScene() {
  return (
    <Scene caption="sorted by ARR, every record keeps its ID" id="host-rows">
      <span class="sw-hub-records">
        <span class="sw-hub-records__head">
          <span>ID</span>
          <span>
            ARR <Icon name="chevron-down" />
          </span>
        </span>
        <For each={HOST_ROWS}>
          {(row) => (
            <span data-edited={("edited" in row && row.edited) || undefined}>
              <code>{row.id}</code>
              <b style={{ "--hub-share": `${row.share}%` }} />
              <small>{row.arr}</small>
            </span>
          )}
        </For>
      </span>
    </Scene>
  );
}

/* ── Interoperability: files in, a workbook, files out ─────────────────── */

function InteroperabilityScene() {
  return (
    <Scene caption="import · fidelity warnings · export" id="interoperability">
      <span class="sw-hub-exchange">
        <span class="sw-hub-exchange__files">
          <span class="sw-hub-file" data-ext="xlsx">
            .xlsx
          </span>
          <span class="sw-hub-file" data-ext="csv">
            .csv
          </span>
        </span>
        <i class="sw-hub-exchange__arrow" />
        <span class="sw-hub-exchange__book">
          <Sheet
            columns="1fr auto"
            head
            rows={[
              ["Item", { text: "Units", num: true }],
              ["Lathe", { text: "14", num: true }],
              ["Press", { text: "9", num: true }],
            ]}
          />
          <span class="sw-hub-exchange__warn">⚠ 1 fidelity note</span>
        </span>
        <i class="sw-hub-exchange__arrow" />
        <span class="sw-hub-exchange__files">
          <span class="sw-hub-file" data-ext="xlsx">
            .xlsx
          </span>
          <span class="sw-hub-file" data-ext="tsv">
            .tsv
          </span>
        </span>
      </span>
    </Scene>
  );
}

/* ── Formatting: a budget with fills, currency, negatives and a ruled total ── */

function FormattingScene() {
  return (
    <Scene caption="number formats and styles that survive XLSX" id="formatting">
      <span class="sw-hub-format">
        <span class="sw-hub-format__title">Q3 budget</span>
        <Sheet
          columns="1.3fr 1fr 0.8fr"
          head
          rows={[
            ["Budget line", { text: "Plan", num: true }, { text: "Δ", num: true }],
            ["Revenue", { text: "$84,250", num: true }, { text: "6.2%", num: true }],
            [
              "Cloud",
              { text: "($12,600)", num: true, tone: "negative" },
              { text: "−12.3%", num: true, tone: "negative" },
            ],
            ["Profit", { text: "$28,850", num: true }, { text: "14.9%", num: true }],
          ]}
          row_tones={{ 3: "total" }}
        />
      </span>
    </Scene>
  );
}

/* ── Data tools: a filtered column and the rules its cells hold to ─────── */

function DataToolsScene() {
  return (
    <Scene caption="rules that hold under any sort or filter" id="data-tools">
      <span class="sw-hub-rules">
        <Sheet
          columns="auto 1fr auto"
          head
          rows={[
            ["Order", { text: "Status", tone: "filtered" }, { text: "Units", num: true }],
            ["ORD-2041", "Shipped", { text: "12", num: true }],
            ["ORD-2043", "Shipped", { text: "−4", num: true, tone: "reject" }],
            ["ORD-2047", "Shipped", { text: "240", num: true, tone: "warn" }],
            ["ORD-2052", "Shipped", { text: "8", num: true, tone: "lock" }],
          ]}
        />
        <span class="sw-hub-rules__legend">
          <span data-state="reject">rejected</span>
          <span data-state="warn">warned</span>
          <span data-state="lock">locked</span>
        </span>
      </span>
    </Scene>
  );
}

/* ── Framework adapters: the import and the mount line ─────────────────── */

const FRAMEWORK_MOUNTS: Readonly<
  Record<string, { file: string; name: string; mount: string; pkg: string }>
> = {
  vanilla: {
    file: "main.ts",
    name: "createGrid",
    mount: "createGrid(host, { workbook })",
    pkg: "@sheetwrite/core",
  },
  react: {
    file: "App.tsx",
    name: "SheetwriteGrid",
    mount: "<SheetwriteGrid workbook={book} />",
    pkg: "@sheetwrite/react",
  },
  vue: {
    file: "App.vue",
    name: "SheetwriteGrid",
    mount: '<SheetwriteGrid :workbook="book" />',
    pkg: "@sheetwrite/vue",
  },
  svelte: {
    file: "App.svelte",
    name: "SheetwriteGrid",
    mount: "<SheetwriteGrid {workbook} bind:grid />",
    pkg: "@sheetwrite/svelte",
  },
};

function FrameworkScene(props: Readonly<{ id: string }>) {
  const cue = FRAMEWORK_MOUNTS[props.id];
  return (
    <Scene id={props.id} look="framework">
      <span class="sw-hub-code">
        <span class="sw-hub-code__file">{cue?.file}</span>
        <code class="sw-hub-code__import">
          <span>
            <i>import</i> {"{ "}
            {cue?.name}
            {" }"}
          </span>{" "}
          <span>
            <i>from</i> <em>"{cue?.pkg}"</em>
          </span>
        </code>
        <code class="sw-hub-code__mount">{cue?.mount}</code>
      </span>
    </Scene>
  );
}

const CAPABILITY_SCENES: Readonly<Partial<Record<CapabilityOwnerId, () => JSX.Element>>> = {
  spreadsheet: SpreadsheetScene,
  analysis: AnalysisScene,
  "data-model": DataModelScene,
  dashboards: DashboardsScene,
  queries: QueriesScene,
  sort: SortScene,
  functions: FunctionsScene,
  recalculation: RecalculationScene,
  "version-history": VersionHistoryScene,
  performance: PerformanceScene,
  formulas: FormulasScene,
  "formula-assist": FormulaAssistScene,
  collaboration: CollaborationScene,
  database: DatabaseScene,
  "host-rows": HostRowsScene,
  interoperability: InteroperabilityScene,
  formatting: FormattingScene,
  "data-tools": DataToolsScene,
};

/** A showcase card's art: its capability's scene, or its framework's mount code. */
export function HubScene(props: Readonly<{ id: CapabilityOwnerId; framework: boolean }>) {
  if (props.framework) return <FrameworkScene id={props.id} />;
  const scene = CAPABILITY_SCENES[props.id];
  if (scene === undefined) throw new Error(`The showcase card ${props.id} has no scene`);
  return scene();
}
