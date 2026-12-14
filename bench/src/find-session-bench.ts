import { heapStats } from "bun:jsc";
import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { loadEngineFamilies } from "../../packages/core/src/engine.js";
import { initSheetwrite, SheetwriteStore } from "../../packages/core/src/index.js";
import { SearchController, searchMatchCount } from "../../packages/core/src/search-controller.js";
import type { Workbook } from "../../packages/core/src/types.js";
import { forceGc, median, now } from "./stats.js";

// Find as you type through core's SearchController on a 1M x 10 sheet: the
// find session's prefill (open to interactive), and each keystroke before,
// during and after it, with and without two formatted number columns.
// Run through bench-run with one slot.
const ROWS_DEFAULT = 1_000_000;
const TEXT_COLUMNS = 5;
const COLUMNS = 10;
const VOCABULARY = 2_000;
const APPLE_EVERY = 7;
const APP_EVERY = 5;
const NUMBER_HUNDREDTHS = 1_000_000;
const HUNDRED = 100;
const SEED = 12_345;
const REPEATS = 5;
/** A browser's idle step: the controller's own budget per step. */
const STEP_MS = 8;
/** Formats of the last two columns in the formatted case. */
const FORMATS: Record<number, string> = { 8: "0.00%", 9: "#,##0.00" };
const QUERIES = ["7123", "apple", "12.5"] as const;
const SHEET = "find";

type Stage = "cold" | "half" | "warm";
const STAGES: readonly Stage[] = ["cold", "half", "warm"];

const { values } = parseArgs({
  options: {
    output: { type: "string" },
    rows: { type: "string" },
    "look-in": { type: "string" },
  },
});
const rows = Number(values.rows ?? ROWS_DEFAULT);
/** Look in: Formulas reads the percent column's texts, Values both formatted columns'. */
const look_in = values["look-in"] === "values" ? "values" : "formulas";

function random_below(): (bound: number) => number {
  let state = SEED;
  return (bound) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return state % bound;
  };
}

function make_store(formatted: boolean): SheetwriteStore {
  const words = Array.from({ length: VOCABULARY }, (_, index) => {
    const stem = index % APPLE_EVERY === 0 ? "apple" : index % APP_EVERY === 0 ? "app" : "item";
    return stem + index.toString(36);
  });
  const random = random_below();
  const data: Record<string, (string | number)[]> = {};
  for (let col = 0; col < COLUMNS; col++) {
    data[`c${col}`] = Array.from({ length: rows }, () =>
      col < TEXT_COLUMNS
        ? (words[random(words.length)] ?? "")
        : random(NUMBER_HUNDREDTHS) / HUNDRED,
    );
  }
  const workbook: Workbook = {
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "Find",
        rowCount: rows,
        columns: Array.from({ length: COLUMNS }, (_, col) => ({
          key: `c${col}`,
          header: `C${col}`,
          type: col < TEXT_COLUMNS ? "text" : "general",
          ...(formatted && FORMATS[col] ? { numberFormat: FORMATS[col] } : {}),
        })),
      },
    ],
  } as Workbook;
  return new SheetwriteStore(workbook, { rowCount: rows, columns: data });
}

/** A controller whose prefill steps wait until the bench runs them. */
function controller_of(store: SheetwriteStore) {
  const steps: ((budget_ms: number) => void)[] = [];
  const noop = () => {};
  const controller = new SearchController({
    store,
    loadable: store,
    activeSheet: () => SHEET,
    activateSheet: noop,
    sheet: () => {
      const sheet = store.getWorkbook().sheets[0];
      if (!sheet) throw new Error("the bench sheet is missing");
      return sheet;
    },
    toViewRow: (row) => row,
    viewportAnchor: () => ({ row: 0, col: 0 }),
    scrollToCell: noop,
    selectCell: noop,
    setActiveCell: noop,
    selectionScope: () => null,
    scheduleRender: noop,
    emit: noop,
    readOnly: () => true,
    commit: noop,
    schedulePrefill: (step) => {
      steps.push(step);
      return () => steps.splice(steps.indexOf(step), 1);
    },
  });
  /** Runs steps until `stop` holds or none is left; each step's time. */
  const prefill = (stop: (steps_run: number) => boolean) => {
    const times: number[] = [];
    for (let step = steps.shift(); step; step = steps.shift()) {
      const start = now();
      step(STEP_MS);
      times.push(now() - start);
      if (stop(times.length)) break;
    }
    return times;
  };
  return { controller, prefill };
}

interface Prefill {
  readonly totalMs: number;
  readonly steps: number;
  readonly stepMaxMs: number;
  /**
   * JavaScript heap the session frees as it closes. `bench:find` reports
   * the engine's number texts.
   */
  readonly jsRetainedBytes: number;
}

function heap_bytes(): number {
  forceGc();
  return heapStats().heapSize;
}

/** The whole prefill, once: its steps and the memory it keeps. */
function measure_prefill(formatted: boolean): Prefill {
  const store = make_store(formatted);
  try {
    const { controller, prefill } = controller_of(store);
    controller.search("", { lookIn: look_in });
    controller.openSession();
    const times = prefill(() => false);
    const heap_open = heap_bytes();
    controller.closeSession();
    return {
      totalMs: times.reduce((sum, ms) => sum + ms, 0),
      steps: times.length,
      stepMaxMs: Math.max(...times),
      jsRetainedBytes: heap_open - heap_bytes(),
    };
  } finally {
    store.dispose();
  }
}

/** Each keystroke of `query`, typed `REPEATS` times at `stage` of a new session. */
function measure_typing(formatted: boolean, stage: Stage, steps_total: number) {
  const store = make_store(formatted);
  try {
    const { controller, prefill } = controller_of(store);
    return QUERIES.map((query) => {
      const samples = Array.from({ length: query.length }, () => [] as number[]);
      let matches = 0;
      for (let repeat = 0; repeat < REPEATS; repeat++) {
        controller.closeSession();
        controller.clearSearch();
        controller.search("", { lookIn: look_in });
        controller.openSession();
        if (stage === "half") prefill((run) => run >= steps_total / 2);
        if (stage === "warm") prefill(() => false);
        for (let length = 1; length <= query.length; length++) {
          const start = now();
          const result = controller.search(query.slice(0, length), { lookIn: look_in });
          samples[length - 1]?.push(now() - start);
          matches = searchMatchCount(result);
        }
      }
      return {
        query,
        keystrokeMs: samples.map((sample) => Number(median(sample).toFixed(1))),
        matches,
      };
    });
  } finally {
    store.dispose();
  }
}

await initSheetwrite();
// Find formats numbers with the engine's text family, which a session loads
// on its first search: keystrokes are measured with it resident.
await loadEngineFamilies(["text"]);
const report = [];
for (const formatted of [false, true]) {
  const prefilled = measure_prefill(formatted);
  const typing = STAGES.map((stage) => ({
    stage,
    queries: measure_typing(formatted, stage, prefilled.steps),
  }));
  report.push({ formatted, prefill: prefilled, typing });
}
const json = `${JSON.stringify({ rows, columns: COLUMNS, lookIn: look_in, report }, null, 2)}\n`;
if (values.output) writeFileSync(values.output, json);
process.stdout.write(json);
