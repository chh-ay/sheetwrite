import { writeFileSync } from "node:fs";
import { cpus } from "node:os";
import { parseArgs } from "node:util";

import { CellStore, load } from "@sheetwrite/wasm";

import { machineLabel } from "./machine-label.js";
import { writeNumberColumn } from "./packed-fixture.js";
import { protocolCaptureMeta } from "./protocol-meta.js";
import { now, summarize } from "./stats.js";

// Build and edit cost of each Excel report layout feature against the plain
// compact layout, over the 100k-row source of `pivot-bench.ts`. Run through
// bench-run --slot 4. Node loads every engine family, the pivot family included.
const SOURCE_ROWS = 100_000;
/** Fields 0-3 and 6 are keys of ten items; 4 and 5 are numbers. */
const SOURCE_FIELDS = 7;
const AXIS_CARDINALITY = 10;
const KEY_FIELDS = [0, 1, 2, 3, 6];
const SUM_FIELD = 4;
const SECOND_FIELD = 5;
const PAGE_FIELD = 6;
const OUTPUT_ROWS = 4_000;
const OUTPUT_COLS = 40;
const WARMUPS = 2;
/**
 * Compact builds before the first case: the engine's code is still being
 * optimized for a few builds after load, which would charge the first case.
 */
const PROCESS_WARMUPS = 6;
const SAMPLES = 9;
const EDITS_PER_SAMPLE = 100;

/** Wire codes of `setPivots`; see `encodePivotPayload` in core's `pivot.ts`. */
const SUM = 0;
const PRODUCT = 8;
const STDEV = 9;
const NO_STRING = -1;
const FILTER_NUMBER = 1;
const TOTALS = 3;
const LEVEL_OUTLINE = 1;
const LEVEL_TABULAR = 2;
const LEVEL_SUBTOTAL = 1 << 2;
const LEVEL_SUBTOTAL_TOP = 1 << 3;
const LEVEL_REPEAT_LABELS = 1 << 4;
const LEVEL_BLANK_AFTER = 1 << 5;
const OUTPUT_VALUES_ON_ROWS = 1;
const OUTPUT_FIELD_HEADERS = 2;
const OUTPUT_REPORT_FILTER_ROWS = 4;
const COMPACT = LEVEL_SUBTOTAL | LEVEL_SUBTOTAL_TOP;
/** String slot of the empty-cell caption. */
const DASH = 1;
/** Value filter code of Top N items. */
const TOP_ITEMS = 8;

interface LayoutCase {
  readonly name: string;
  readonly level?: number;
  readonly aggregations?: readonly [field: number, code: number][];
  readonly valuesOnRows?: boolean;
  readonly page?: boolean;
  readonly emptyText?: boolean;
  readonly topThree?: boolean;
}

const CASES: readonly LayoutCase[] = [
  { name: "compact" },
  { name: "outline", level: LEVEL_OUTLINE | COMPACT },
  { name: "tabular, repeated labels", level: LEVEL_TABULAR | LEVEL_SUBTOTAL | LEVEL_REPEAT_LABELS },
  { name: "subtotals at the bottom", level: LEVEL_SUBTOTAL },
  { name: "blank rows", level: COMPACT | LEVEL_BLANK_AFTER },
  { name: "report filter", page: true },
  { name: "empty cell text", emptyText: true },
  {
    name: "two values on columns",
    aggregations: [
      [SUM_FIELD, SUM],
      [SECOND_FIELD, SUM],
    ],
  },
  {
    name: "two values on rows",
    aggregations: [
      [SUM_FIELD, SUM],
      [SECOND_FIELD, SUM],
    ],
    valuesOnRows: true,
  },
  { name: "product", aggregations: [[SUM_FIELD, PRODUCT]] },
  { name: "stdev", aggregations: [[SUM_FIELD, STDEV]] },
  { name: "Top 3 value filter", topThree: true },
];

/** Rows 0-2 down and field 3 across, as `pivot-bench.ts` lays them out. */
function payload(source: number, layout: LayoutCase): Float64Array {
  const rows = [0, 1, 2];
  const columns = [3];
  const aggregations = layout.aggregations ?? [[SUM_FIELD, SUM]];
  const level = layout.level ?? COMPACT;
  const numbers = [0, 0, source, 0, 0, SOURCE_ROWS, SOURCE_FIELDS - 1, 0, 0];
  numbers.push(rows.length, ...rows, columns.length, ...columns, aggregations.length);
  for (const [field, code] of aggregations) numbers.push(field, code, NO_STRING);
  if (layout.page) {
    numbers.push(1, PAGE_FIELD, AXIS_CARDINALITY);
    for (let item = 0; item < AXIS_CARDINALITY; item++) numbers.push(FILTER_NUMBER, item);
  } else {
    numbers.push(0);
  }
  // No sort, both grand totals, no label filters, and Top 3 of the outer
  // row field by the first value for the value-filter case.
  numbers.push(0, TOTALS, 0);
  if (layout.topThree) numbers.push(1, 0, 0, TOP_ITEMS, 3, 0);
  else numbers.push(0);
  // No groups, calculated fields, Show Values As or sorts by value.
  numbers.push(0, 0, 0, 0);
  numbers.push(
    OUTPUT_FIELD_HEADERS |
      OUTPUT_REPORT_FILTER_ROWS |
      (layout.valuesOnRows ? OUTPUT_VALUES_ON_ROWS : 0),
    layout.valuesOnRows ? rows.length : columns.length,
    level & LEVEL_TABULAR,
    layout.emptyText ? DASH : NO_STRING,
    NO_STRING,
    NO_STRING,
    NO_STRING,
  );
  for (let field = 0; field < rows.length + columns.length; field++) numbers.push(level);
  // No field names, item names or collapsed items.
  numbers.push(0, 0, 0);
  return Float64Array.from(numbers);
}

await load();
const store = new CellStore();
try {
  const source = store.addSheet(SOURCE_FIELDS, SOURCE_ROWS + 1);
  const output = store.addSheet(OUTPUT_COLS, OUTPUT_ROWS);
  for (let field = 0; field < SOURCE_FIELDS; field++) {
    store.setString(source, 0, field, `Field${field}`, 0);
    const key = KEY_FIELDS.indexOf(field);
    const values = Float64Array.from({ length: SOURCE_ROWS }, (_, row) =>
      key >= 0
        ? Math.floor(row / AXIS_CARDINALITY ** Math.min(key, 3)) % AXIS_CARDINALITY
        : row + field,
    );
    writeNumberColumn(store, source, field, 1, values, 0);
  }
  store.commitSources();

  let edit_value = SOURCE_ROWS;
  const first = CASES[0];
  if (!first) throw new Error("No cases");
  for (let warmup = 0; warmup < PROCESS_WARMUPS; warmup++) {
    store.setPivots(output, new Float64Array(), []);
    store.recompute(output);
    store.setPivots(output, payload(source, first), ["benchmark", "-"]);
    store.recompute(output);
  }
  const cases = CASES.map((layout) => {
    const definition = payload(source, layout);
    const builds: number[] = [];
    const edits: number[] = [];
    for (let sample = -WARMUPS; sample < SAMPLES; sample++) {
      store.setPivots(output, new Float64Array(), []);
      store.recompute(output);
      const build_start = now();
      if (!store.setPivots(output, definition, ["benchmark", "-"])) {
        throw new Error(`Rejected ${layout.name} pivot`);
      }
      store.recompute(output);
      const build_ms = now() - build_start;
      const status = store.pivotStatus(output);
      if (status[0] !== 0)
        throw new Error(`${layout.name} failed: ${Array.from(status).join(",")}`);

      const edit_start = now();
      for (let edit = 0; edit < EDITS_PER_SAMPLE; edit++) {
        store.setNumber(source, 1, SUM_FIELD, ++edit_value, 0);
        store.recompute(source);
      }
      const edit_ms = (now() - edit_start) / EDITS_PER_SAMPLE;
      if (sample >= 0) {
        builds.push(build_ms);
        edits.push(edit_ms);
      }
    }
    store.setPivots(output, new Float64Array(), []);
    store.recompute(output);
    return { name: layout.name, buildMs: summarize(builds), editMs: summarize(edits) };
  });

  const compact = cases[0];
  if (!compact) throw new Error("No compact case");
  const result = {
    schemaVersion: 1,
    protocol: "sheetwrite-pivot-layouts-v1",
    mode: "full",
    meta: {
      ...protocolCaptureMeta(),
      machine: machineLabel(),
      cpu: cpus()[0]?.model ?? "unknown",
      memoryMax: process.env.BENCH_MEMORY_MAX ?? "6G",
    },
    sourceRows: SOURCE_ROWS,
    cases: cases.map((entry) => ({
      ...entry,
      buildRatio: entry.buildMs.median / compact.buildMs.median,
      editRatio: entry.editMs.median / compact.editMs.median,
    })),
  };
  const { values } = parseArgs({ options: { output: { type: "string" } } });
  const json = `${JSON.stringify(result, null, 2)}\n`;
  if (values.output) writeFileSync(values.output, json);
  process.stdout.write(json);
} finally {
  store.free();
}
