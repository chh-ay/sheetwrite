import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { createEngine, type EngineInstance, setColumnBlockCells } from "@sheetwrite/wasm";

import { median, now } from "./stats.js";

// Find as you type: the engine's search for each keystroke of a query, on a
// 1M x 10 sheet, with no number texts built, half of them, or all of them.
// Run through bench-run with one slot.
const ROWS_DEFAULT = 1_000_000;
const TEXT_COLUMNS = 5;
const NUMBER_COLUMNS = 5;
const COLUMNS = TEXT_COLUMNS + NUMBER_COLUMNS;
const VOCABULARY = 2_000;
/** Every seventh word holds "apple", every fifth other one "app". */
const APPLE_EVERY = 7;
const APP_EVERY = 5;
/** Numbers are hundredths from 0 to 9,999.99. */
const NUMBER_HUNDREDTHS = 1_000_000;
const HUNDRED = 100;
const SEED = 12_345;
const REPEATS = 7;
/** Cells each build call writes, as the find bar's chunks do. */
const BUILD_CHUNK_CELLS = 65_536;
const QUERIES = ["apple", "qxzv", "7123", "12.5"] as const;
/** A whole-cell query no cell holds: it leaves no last result to narrow from. */
const RESET_QUERY = "\u0001";
const KIND_NUMBER = 1;
const KIND_TEXT = 2;

type TextsBuilt = "none" | "half" | "full";
const TEXTS_BUILT: readonly TextsBuilt[] = ["none", "half", "full"];

interface BuildReport {
  readonly totalMs: number;
  readonly chunks: number;
  readonly chunkMedianMs: number;
  readonly chunkMaxMs: number;
  /** Growth of the engine's linear memory over the build: the texts and their row index. */
  readonly memoryGrowthBytes: number;
}

interface Keystroke {
  readonly query: string;
  readonly medianMs: number;
  readonly matches: number;
}

const { values } = parseArgs({
  options: { output: { type: "string" }, rows: { type: "string" }, texts: { type: "string" } },
});
const rows = Number(values.rows ?? ROWS_DEFAULT);
// `--texts none` alone measures an engine without number texts, such as develop's.
const cases = TEXTS_BUILT.filter((texts) => values.texts?.split(",").includes(texts) ?? true);

type CellStore = InstanceType<EngineInstance["CellStore"]>;

/** A linear congruential generator, so every run writes the same sheet. */
function random_below(): (bound: number) => number {
  let state = SEED;
  return (bound) => {
    state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0;
    return state % bound;
  };
}

function vocabulary(): string[] {
  return Array.from({ length: VOCABULARY }, (_, index) => {
    const stem = index % APPLE_EVERY === 0 ? "apple" : index % APP_EVERY === 0 ? "app" : "item";
    return stem + index.toString(36);
  });
}

function write_sheet(store: CellStore): number {
  const sheet = store.addSheet(COLUMNS, rows);
  const words = vocabulary();
  const random = random_below();
  for (let col = 0; col < COLUMNS; col++) {
    if (col < TEXT_COLUMNS) {
      const texts = Array.from({ length: rows }, () => words[random(words.length)]);
      const kinds = new Uint8Array(rows).fill(KIND_TEXT);
      setColumnBlockCells(store, sheet, { row: 0, col, rows, cols: 1, kinds, texts });
    } else {
      const numbers = Float64Array.from(
        { length: rows },
        () => random(NUMBER_HUNDREDTHS) / HUNDRED,
      );
      const kinds = new Uint8Array(rows).fill(KIND_NUMBER);
      setColumnBlockCells(store, sheet, { row: 0, col, rows, cols: 1, kinds, numbers });
    }
  }
  return sheet;
}

/** Builds `texts` of the number texts: half is the text columns and half the number columns. */
function build_texts(
  store: CellStore,
  memory: WebAssembly.Memory,
  sheet: number,
  texts: TextsBuilt,
): BuildReport | null {
  if (texts === "none") return null;
  store.findTextsStart(sheet);
  const memory_before = memory.buffer.byteLength;
  const cell_goal = texts === "half" ? rows * (TEXT_COLUMNS + NUMBER_COLUMNS / 2) : Infinity;
  const chunks: number[] = [];
  for (let cells = 0; cells < cell_goal; cells += BUILD_CHUNK_CELLS) {
    const start = now();
    const done = store.findTextsBuild(BUILD_CHUNK_CELLS);
    chunks.push(now() - start);
    if (done) break;
  }
  return {
    totalMs: chunks.reduce((sum, ms) => sum + ms, 0),
    chunks: chunks.length,
    chunkMedianMs: median(chunks),
    chunkMaxMs: Math.max(...chunks),
    memoryGrowthBytes: memory.buffer.byteLength - memory_before,
  };
}

/** Types `query` a letter at a time, `REPEATS` times; the median of each keystroke. */
function type_query(store: CellStore, sheet: number, query: string): Keystroke[] {
  const columns = Uint32Array.from({ length: COLUMNS }, (_, col) => col);
  const samples = Array.from({ length: query.length }, () => [] as number[]);
  const matches = new Array<number>(query.length).fill(0);
  for (let repeat = 0; repeat < REPEATS; repeat++) {
    store.search(sheet, columns, RESET_QUERY, true, true, false);
    for (let length = 1; length <= query.length; length++) {
      const start = now();
      const found = store.search(sheet, columns, query.slice(0, length), true, false, false);
      samples[length - 1]?.push(now() - start);
      matches[length - 1] = found.length / 2;
    }
  }
  return samples.map((keystroke, index) => ({
    query: query.slice(0, index + 1),
    medianMs: median(keystroke),
    matches: matches[index] ?? 0,
  }));
}

/** One engine per case, so its memory growth is the build's alone. */
async function measure(texts: TextsBuilt) {
  const engine = await createEngine();
  const store = new engine.CellStore();
  try {
    const sheet = write_sheet(store);
    const build = build_texts(store, engine.getMemory(), sheet, texts);
    const keystrokes = QUERIES.map((query) => type_query(store, sheet, query));
    return { texts, build, keystrokes };
  } finally {
    store.findTextsEnd();
    store.free();
    engine.retire();
  }
}

const report = [];
for (const texts of cases) report.push(await measure(texts));
const json = `${JSON.stringify({ rows, columns: COLUMNS, report }, null, 2)}\n`;
if (values.output) writeFileSync(values.output, json);
process.stdout.write(json);
