import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import {
  PLAN_CHART_TITLE,
  PLAN_HEADERS,
  PLAN_REGIONS,
  PLAN_SELECTED,
  PLAN_TOTAL_LABEL,
  PLAN_WINDOW_ROWS,
  planCurrency,
  planTotals,
} from "./plan-sheet.js";

/*
 * The hero's workbook. The page's first paint is a table of the plan's
 * starting numbers, drawn as the app draws them and in the same place, so the
 * product shows before any of its code has loaded. After the page has loaded
 * and the browser is idle, the real engine mounts over it; from then on the
 * status line reports what the engine measured on the reader's device. A
 * reader who asked to save data, or whose link is slow, starts the engine with
 * a button instead.
 */

/** "still": the first paint. "waiting": the engine starts when the reader asks. */
type HeroSheetState = "still" | "waiting" | "loading" | "live" | "failed";

/** The plan's four columns and the empty ones the grid adds past them, to fill the sheet. */
const COLUMN_LETTERS = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"] as const;
const DATA_COLUMNS = PLAN_HEADERS.length;
const EMPTY_COLUMNS = COLUMN_LETTERS.length - DATA_COLUMNS;
const TOTAL_ROW = PLAN_REGIONS.length + 1;
/** The chart's value axis: its step; the app's chart ends it two steps past the tallest column's. */
const AXIS_STEP = 1000;
const AXIS_STEPS_PAST_TALLEST = 2;
const PERCENT = 100;
/** The browser may put the engine's start off this long while it is busy. */
const IDLE_TIMEOUT_MS = 2000;
/** Without `requestIdleCallback`, the engine starts this long after the page has loaded. */
const AFTER_LOAD_DELAY_MS = 200;
const SLOW_CONNECTION = /(^|-)2g$/;

const STATUS: Readonly<Record<Exclude<HeroSheetState, "live">, string>> = {
  still: "The engine loads after the page. Then change a number.",
  waiting: "This device asked to save data, so the engine waits for you.",
  loading: "Starting the engine…",
  failed: "The engine could not start. The sheet shows its starting numbers.",
};

/** The connection facts a page may read; not every browser has them. */
interface ConnectionFacts {
  readonly saveData?: boolean;
  readonly effectiveType?: string;
}

/** True when the reader asked to save data or the link is too slow to spend it unasked. */
function spares_data(): boolean {
  const connection = (navigator as Navigator & { readonly connection?: ConnectionFacts })
    .connection;
  if (connection === undefined) return false;
  return connection.saveData === true || SLOW_CONNECTION.test(connection.effectiveType ?? "");
}

/** Runs `run` once the page has loaded and the browser is idle; returns its cancel. */
function after_load_when_idle(run: () => void): () => void {
  let cancel = () => window.removeEventListener("load", schedule);
  function schedule(): void {
    if ("requestIdleCallback" in window) {
      const handle = window.requestIdleCallback(run, { timeout: IDLE_TIMEOUT_MS });
      cancel = () => window.cancelIdleCallback(handle);
    } else {
      const handle = setTimeout(run, AFTER_LOAD_DELAY_MS);
      cancel = () => clearTimeout(handle);
    }
  }
  if (document.readyState === "complete") schedule();
  else window.addEventListener("load", schedule, { once: true });
  return () => cancel();
}

function count(amount: number, noun: string): string {
  return `${amount} ${noun}${amount === 1 ? "" : "s"}`;
}

function milliseconds(ms: number): string {
  return ms < 10 ? ms.toFixed(1) : Math.round(ms).toLocaleString("en");
}

/**
 * The sheet's first state as a table, in the app's geometry. It is one
 * picture to assistive technology, named for what it shows: the app that
 * replaces it has the cells' own semantics.
 */
function StillSheet() {
  const totals = planTotals();
  const axis_top =
    (Math.floor(Math.max(...totals.revenues) / AXIS_STEP) + AXIS_STEPS_PAST_TALLEST) * AXIS_STEP;
  const axis_labels = Array.from({ length: axis_top / AXIS_STEP + 1 }, (_, index) =>
    planCurrency(axis_top - index * AXIS_STEP),
  );
  const empty_cells = (length: number) => (
    <For each={Array.from({ length })}>{() => <td aria-hidden="true" />}</For>
  );
  return (
    <div
      aria-label={`A sales plan: units, price and revenue for ${PLAN_REGIONS.length} regions, a total revenue of ${planCurrency(totals.revenue)}, and a column chart of revenue by region.`}
      class="sw-hero-still"
      role="img"
    >
      <div class="sw-hero-still__bar">
        <span class="sw-hero-still__name">{PLAN_SELECTED.name}</span>
        <span class="sw-hero-still__fx">fx</span>
        <span class="sw-hero-still__formula">{PLAN_REGIONS[PLAN_SELECTED.row - 1]?.[1]}</span>
      </div>
      <div class="sw-hero-still__sheet">
        <table>
          <thead>
            <tr>
              <td aria-hidden="true" />
              <For each={COLUMN_LETTERS}>{(letter) => <th scope="col">{letter}</th>}</For>
            </tr>
          </thead>
          <tbody>
            <tr>
              <th scope="row">1</th>
              <For each={PLAN_HEADERS}>
                {(header, index) => <td data-kind={index() === 0 ? "label" : "head"}>{header}</td>}
              </For>
              {empty_cells(EMPTY_COLUMNS)}
            </tr>
            <For each={PLAN_REGIONS}>
              {([region, units, price], index) => (
                <tr>
                  <th scope="row">{index() + 2}</th>
                  <td data-kind="text">{region}</td>
                  <td data-selected={index() + 1 === PLAN_SELECTED.row ? "" : undefined}>
                    {units}
                  </td>
                  <td>{planCurrency(price)}</td>
                  <td>{planCurrency(totals.revenues[index()] ?? 0)}</td>
                  {empty_cells(EMPTY_COLUMNS)}
                </tr>
              )}
            </For>
            <tr data-kind="total">
              <th scope="row">{TOTAL_ROW + 1}</th>
              <td data-kind="text">{PLAN_TOTAL_LABEL}</td>
              <td>{totals.units}</td>
              {empty_cells(1)}
              <td>{planCurrency(totals.revenue)}</td>
              {empty_cells(EMPTY_COLUMNS)}
            </tr>
            <For each={Array.from({ length: PLAN_WINDOW_ROWS - TOTAL_ROW - 1 })}>
              {(_, index) => (
                <tr>
                  <th scope="row">{TOTAL_ROW + 2 + index()}</th>
                  {empty_cells(COLUMN_LETTERS.length)}
                </tr>
              )}
            </For>
          </tbody>
        </table>
        <div class="sw-hero-still__chart">
          <p>{PLAN_CHART_TITLE}</p>
          <div class="sw-hero-still__plot">
            <ol>
              <For each={axis_labels}>{(label) => <li>{label}</li>}</For>
            </ol>
            <ul>
              <For each={PLAN_REGIONS}>
                {([region], index) => (
                  <li>
                    <i
                      style={{
                        height: `${((totals.revenues[index()] ?? 0) / axis_top) * PERCENT}%`,
                      }}
                    />
                    <span>{region}</span>
                  </li>
                )}
              </For>
            </ul>
          </div>
        </div>
      </div>
      <div class="sw-hero-still__tabs">
        <span data-current="">Plan</span>
        <span>+</span>
        <span>Ready</span>
      </div>
    </div>
  );
}

export function HeroSheet() {
  const [state, set_state] = createSignal<HeroSheetState>("still");
  const [status, set_status] = createSignal(STATUS.still);
  let live_host!: HTMLDivElement;
  let removed = false;
  let destroy: (() => void) | undefined;
  let cancel_start: (() => void) | undefined;
  let has_chart = false;

  const show = (next: Exclude<HeroSheetState, "live">) => {
    set_state(next);
    set_status(STATUS[next]);
  };
  const start = () => {
    if (state() !== "still" && state() !== "waiting") return;
    show("loading");
    const started = performance.now();
    import("./hero-sheet-live.js")
      .then(({ mountHeroSheet: mount_hero_sheet }) =>
        mount_hero_sheet(live_host, (edit) => {
          const recalculated = `${count(edit.formulas, "formula")}${has_chart ? " and the chart" : ""} recalculated`;
          const time = edit.ms === undefined ? "" : ` in ${milliseconds(edit.ms)} ms`;
          set_status(`${count(edit.edits, "edit")}: ${recalculated}${time}`);
        }),
      )
      .then(
        (live) => {
          if (removed) {
            live.destroy();
            return;
          }
          destroy = live.destroy;
          has_chart = live.chart;
          set_state("live");
          set_status(
            `Engine ready in ${milliseconds(performance.now() - started)} ms on this device. Change a number.`,
          );
        },
        () => show("failed"),
      );
  };

  onMount(() => {
    if (spares_data()) show("waiting");
    else cancel_start = after_load_when_idle(start);
  });
  onCleanup(() => {
    removed = true;
    cancel_start?.();
    destroy?.();
  });

  return (
    <figure class="sw-hero-sheet" data-state={state()} id="landing-hero-sheet">
      <div
        aria-busy={state() === "loading"}
        aria-label="A live workbook: change a number and the totals and the chart follow"
        class="sw-hero-sheet__host"
        role="region"
      >
        <Show when={state() !== "live"}>
          <StillSheet />
        </Show>
        <div
          class="sw-hero-sheet__live"
          ref={(element) => {
            live_host = element;
          }}
        />
        <Show when={state() === "waiting"}>
          <button class="sw-lp-button sw-hero-sheet__start" onClick={start} type="button">
            Start the engine
          </button>
        </Show>
      </div>
      <figcaption aria-live="polite" class="sw-hero-sheet__status">
        <span aria-hidden="true" class="sw-hero-sheet__dot" />
        <span>{status()}</span>
      </figcaption>
    </figure>
  );
}
