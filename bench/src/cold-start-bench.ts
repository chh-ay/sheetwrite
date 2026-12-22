import { cp, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { loadavg, platform, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants as zlib_constants, gzipSync } from "node:zlib";

import { type BrowserContext, type CDPSession, chromium, type Page } from "@playwright/test";

import { optionValue } from "./cli-options.js";
import {
  type AssetKind,
  type AssetLoad,
  type BulkWriteReport,
  COLD_START_DEFAULT_ROWS,
  COLD_START_PROTOCOL_VERSION,
  COLD_START_VARIANTS,
  COLD_START_WINDOW,
  type ColdStartVariant,
  type LongTask,
  LONG_TASK_MS,
  type PageLoadReport,
  type PhaseSpan,
  type ScrollReport,
  variantPage,
} from "./cold-start-protocol.js";
import { machineLabel } from "./machine-label.js";
import { packageVersion, protocolCaptureMeta } from "./protocol-meta.js";
import { counterbalancedOrder, medianAbsoluteDeviation, summarize } from "./stats.js";

// Cold-start suite: Sheetwrite against Handsontable from navigation start to
// the first frame that shows real cell values, with what that frame costs
// elsewhere (bytes, blocking time, memory, 3,000-cell writes and scrolling).
//
// Both pages are production builds (minified, code-split, Brotli or gzip as
// the browser asks) served from 127.0.0.1 with immutable caching, so a load
// with a primed cache transfers only the HTML. Each round and variant gets a
// fresh browser profile: its first load is cold (empty HTTP and code caches),
// its third load is warm (cached responses and compiled code). The scroll and
// the writes run on the cold page after it settled.
//
//   bun run bench:cold-start [--rounds 15] [--rows 2000] [--cpu-throttle 4]
//     [--variants handsontable,sheetwrite,sheetwrite-after-mount]
//     [--output file.json] [--markdown-output file.md] [--profile file.json]
//     [--conditions "how the machine was set up"]
//
// `--cpu-throttle` slows the page's CPU by that factor, as a slower laptop or
// phone would run it. `--profile` adds one cold load of each Sheetwrite
// variant under the sampling profiler, from a build that keeps function
// names, and writes the main thread's time by function to the given file.

const BENCH_ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));
const REPOSITORY_ROOT = resolve(BENCH_ROOT, "..");
const WASM_PACKAGE = resolve(REPOSITORY_ROOT, "packages/wasm/pkg");
const DEFAULT_OUTPUT = resolve(BENCH_ROOT, "results/cold-start-results.json");
const DEFAULT_ROUNDS = 15;
const ORDER_SEED = 0x0c01_d57a;
/** The warm sample is this load in one profile: the second compiles from the code cache the first wrote. */
const WARM_LOAD = 3;
const PAGE_TIMEOUT_MS = 120_000;
const GC_PASSES = 3;
const PROFILE_SAMPLING_US = 50;
const PROFILE_TOP_FUNCTIONS = 30;
const BROTLI_QUALITY = 11;
const BLANK_PAGE = "/blank.html";
const BLANK_HTML =
  '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>blank</title></head><body></body></html>';
const KIB = 1_024;
const MIB = KIB * KIB;
/** The asset table lists files from this size up, and sums the smaller ones. */
const LISTED_ASSET_BYTES = 4 * KIB;

interface StaticFile {
  readonly body: Uint8Array<ArrayBuffer>;
  readonly brotli: Uint8Array<ArrayBuffer>;
  readonly gzip: Uint8Array<ArrayBuffer>;
  readonly contentType: string;
  readonly isPage: boolean;
}

interface HeapSample {
  readonly jsHeapBytes: number;
  readonly blinkHeapBytes: number;
  readonly arrayBufferBytes: number;
  readonly wasmMemoryBytes: number;
}

interface KindBytes {
  readonly transferBytes: number;
  readonly decodedBytes: number;
  /** Transferred by the frame that first showed values. */
  readonly transferBeforeValuesBytes: number;
}

/** One load, without its per-asset list: the receipt keeps that for round 1 only. */
interface LoadSample {
  readonly firstValuesFrameMs: number;
  readonly coverRemovedMs: number | null;
  readonly phases: readonly PhaseSpan[];
  readonly longTasks: readonly LongTask[];
  readonly layoutShift: number;
  readonly bytes: Readonly<Record<AssetKind, KindBytes>>;
  /** When the HTML, the first script, the last script before values and the engine arrived. */
  readonly responses: Readonly<Record<string, number>>;
  readonly domNodes: number;
}

interface RoundSample {
  readonly round: number;
  readonly variant: ColdStartVariant;
  readonly cold: LoadSample;
  readonly warm: LoadSample;
  readonly blankHeap: HeapSample;
  readonly loadedHeap: HeapSample;
  readonly scroll: ScrollReport;
  readonly batchWrite: BulkWriteReport;
  readonly cellWrite: BulkWriteReport;
}

interface Options {
  readonly rounds: number;
  readonly rows: number;
  readonly cpuThrottle: number;
  readonly variants: readonly ColdStartVariant[];
  readonly output: string;
  readonly markdownOutput: string;
  readonly profileOutput: string | undefined;
  readonly conditions: string;
}

/** The machine's state around a timed run, which the receipt keeps with its numbers. */
interface RunConditions {
  /** 1-, 5- and 15-minute load averages when the run started and when it ended. */
  readonly loadAverageStart: readonly number[];
  readonly loadAverageEnd: readonly number[];
  /** The power source on a Mac (`pmset -g ps`); null elsewhere. */
  readonly powerSource: string | null;
  /** What `--conditions` says, such as the CPU governor and frequency cap. */
  readonly note: string;
}

function power_source(): string | null {
  if (platform() !== "darwin") return null;
  const result = Bun.spawnSync(["pmset", "-g", "ps"], { stdout: "pipe", stderr: "pipe" });
  const source = /'([^']+)'/u.exec(result.stdout.toString());
  return source?.[1] ?? null;
}

const CONTENT_TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
};

const ASSET_KINDS: readonly AssetKind[] = ["html", "js", "css", "wasm", "other"];

function positive_number(args: readonly string[], name: string, fallback: number): number {
  const value = Number(optionValue(args, name) ?? fallback);
  if (!Number.isFinite(value) || value < 1) throw new RangeError(`invalid ${name} ${value}`);
  return value;
}

function parse_options(args: readonly string[]): Options {
  const rounds = positive_number(args, "--rounds", DEFAULT_ROUNDS);
  const rows = positive_number(args, "--rows", COLD_START_DEFAULT_ROWS);
  if (!Number.isSafeInteger(rounds) || !Number.isSafeInteger(rows)) {
    throw new RangeError("--rounds and --rows take whole numbers");
  }
  const variants = (optionValue(args, "--variants") ?? COLD_START_VARIANTS.join(",")).split(",");
  for (const variant of variants) {
    if (!COLD_START_VARIANTS.some((known) => known === variant)) {
      throw new RangeError(`unknown variant ${variant}; known: ${COLD_START_VARIANTS.join(", ")}`);
    }
  }
  const output = resolve(process.cwd(), optionValue(args, "--output") ?? DEFAULT_OUTPUT);
  const profile = optionValue(args, "--profile");
  return {
    rounds,
    rows,
    cpuThrottle: positive_number(args, "--cpu-throttle", 1),
    variants: COLD_START_VARIANTS.filter((variant) => variants.includes(variant)),
    output,
    markdownOutput: resolve(
      process.cwd(),
      optionValue(args, "--markdown-output") ?? output.replace(/\.json$/, ".md"),
    ),
    profileOutput: profile === undefined ? undefined : resolve(process.cwd(), profile),
    conditions: optionValue(args, "--conditions") ?? "",
  };
}

/**
 * Builds both pages as an app would ship them. `keep_names` keeps function
 * names for the profiler; the timed runs use the fully minified build.
 */
async function build_pages(
  keep_names: boolean,
): Promise<{ dir: string; files: Map<string, StaticFile> }> {
  const dir = await mkdtemp(join(tmpdir(), "sheetwrite-cold-start-"));
  const result = await Bun.build({
    entrypoints: [
      resolve(BENCH_ROOT, "src/cold-start-sheetwrite.html"),
      resolve(BENCH_ROOT, "src/cold-start-handsontable.html"),
    ],
    outdir: dir,
    target: "browser",
    splitting: true,
    minify: keep_names ? { whitespace: true, syntax: true, identifiers: false } : true,
    define: { "process.env.NODE_ENV": '"production"' },
  });
  if (!result.success) {
    throw new AggregateError(result.logs, "the cold-start pages failed to build");
  }
  // The engine's loader asks for its WASM next to the chunk that holds it,
  // and for the function families in `families/` beside that.
  await cp(join(WASM_PACKAGE, "sheetwrite_wasm_bg.wasm"), join(dir, "sheetwrite_wasm_bg.wasm"));
  await cp(join(WASM_PACKAGE, "families"), join(dir, "families"), { recursive: true });
  await writeFile(join(dir, BLANK_PAGE.slice(1)), BLANK_HTML);

  const files = new Map<string, StaticFile>();
  for (const entry of await readdir(dir, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const path = join(entry.parentPath, entry.name);
    const body = new Uint8Array(await readFile(path));
    const extension = entry.name.slice(entry.name.lastIndexOf("."));
    const url_path = `/${path.slice(dir.length + 1).replace("cold-start-", "")}`;
    files.set(url_path, {
      body,
      brotli: brotliCompressSync(body, {
        params: { [zlib_constants.BROTLI_PARAM_QUALITY]: BROTLI_QUALITY },
      }),
      gzip: gzipSync(body),
      contentType: CONTENT_TYPES[extension] ?? "application/octet-stream",
      isPage: extension === ".html",
    });
  }
  return { dir, files };
}

function serve(files: Map<string, StaticFile>): Bun.Server<undefined> {
  return Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    development: false,
    fetch(request) {
      const file = files.get(new URL(request.url).pathname);
      if (!file) return new Response(null, { status: 404 });
      const accepted = request.headers.get("accept-encoding") ?? "";
      const [encoding, body] = accepted.includes("br")
        ? ["br", file.brotli]
        : accepted.includes("gzip")
          ? ["gzip", file.gzip]
          : ["identity", file.body];
      return new Response(body, {
        headers: {
          "content-type": file.contentType,
          "content-encoding": encoding,
          // Hashed chunks never change; the page itself is fetched each time.
          "cache-control": file.isPage ? "no-cache" : "public, max-age=31536000, immutable",
        },
      });
    },
  });
}

async function wait_for_output<T>(page: Page, selector: string): Promise<T> {
  await page.waitForFunction(
    (target) => {
      const state = document.querySelector<HTMLElement>(target)?.dataset.state;
      return state === "done" || state === "failed";
    },
    selector,
    { timeout: PAGE_TIMEOUT_MS },
  );
  const output = await page.locator(selector).evaluate((element) => ({
    state: element instanceof HTMLElement ? element.dataset.state : undefined,
    text: element.textContent ?? "",
  }));
  if (output.state !== "done") throw new Error(`${selector}: ${output.text}`);
  const value: unknown = JSON.parse(output.text);
  if (value !== null && typeof value === "object" && "error" in value) {
    throw new Error(`${selector}: ${String(value.error)}`);
  }
  return value as T;
}

async function load(page: Page, url: string): Promise<PageLoadReport> {
  await page.goto(url, { waitUntil: "commit" });
  return wait_for_output<PageLoadReport>(page, "#cold-start-load");
}

async function run_interaction<T>(page: Page, button: string, output: string): Promise<T> {
  await page.locator(button).evaluate((element) => {
    if (element instanceof HTMLButtonElement) element.click();
  });
  return wait_for_output<T>(page, output);
}

async function bulk_write(
  page: Page,
  variant: ColdStartVariant,
  button: string,
  output: string,
): Promise<BulkWriteReport> {
  const report = await run_interaction<BulkWriteReport>(page, button, output);
  if (report.verifiedCells !== report.cells) {
    throw new Error(
      `${variant} ${report.mode} write: ${report.cells - report.verifiedCells} cells read back wrong`,
    );
  }
  return report;
}

/** Retained heap after full collections: V8's, Blink's, ArrayBuffer stores and WASM memories. */
async function heap_sample(cdp: CDPSession): Promise<HeapSample> {
  for (let pass = 0; pass < GC_PASSES; pass++) await cdp.send("HeapProfiler.collectGarbage");
  const usage = await cdp.send("Runtime.getHeapUsage");
  const prototype = await cdp.send("Runtime.evaluate", {
    expression: "WebAssembly.Memory.prototype",
  });
  const prototype_id = prototype.result.objectId;
  if (prototype_id === undefined) throw new Error("WebAssembly.Memory.prototype has no object id");
  const memories = await cdp.send("Runtime.queryObjects", { prototypeObjectId: prototype_id });
  const memories_id = memories.objects.objectId;
  if (memories_id === undefined) throw new Error("the WASM memory query returned no array");
  const total = await cdp.send("Runtime.callFunctionOn", {
    objectId: memories_id,
    functionDeclaration:
      "function () { return this.reduce((total, memory) => total + memory.buffer.byteLength, 0); }",
    returnByValue: true,
  });
  await cdp.send("Runtime.releaseObject", { objectId: memories_id });
  await cdp.send("Runtime.releaseObject", { objectId: prototype_id });
  return {
    jsHeapBytes: usage.usedSize,
    blinkHeapBytes: usage.embedderHeapUsedSize,
    arrayBufferBytes: usage.backingStorageSize,
    wasmMemoryBytes: Number(total.result.value),
  };
}

async function with_fresh_profile<T>(
  cpu_throttle: number,
  work: (page: Page, cdp: CDPSession) => Promise<T>,
): Promise<T> {
  const profile_dir = await mkdtemp(join(tmpdir(), "sheetwrite-cold-start-profile-"));
  const context: BrowserContext = await chromium.launchPersistentContext(profile_dir, {
    headless: true,
    viewport: COLD_START_WINDOW,
  });
  try {
    const page = context.pages()[0] ?? (await context.newPage());
    page.on("pageerror", (error) => process.stderr.write(`page error: ${error.message}\n`));
    const cdp = await context.newCDPSession(page);
    if (cpu_throttle > 1) await cdp.send("Emulation.setCPUThrottlingRate", { rate: cpu_throttle });
    return await work(page, cdp);
  } finally {
    await context.close();
    await rm(profile_dir, { recursive: true, force: true });
  }
}

function page_url(base: string, variant: ColdStartVariant, rows: number): string {
  const url = new URL(variantPage(variant), base);
  url.searchParams.set("rows", String(rows));
  return url.href;
}

function load_sample(report: PageLoadReport): LoadSample {
  const bytes = Object.fromEntries(
    ASSET_KINDS.map((kind) => {
      const assets = report.assets.filter((asset) => asset.kind === kind);
      const sum = (pick: (asset: AssetLoad) => number): number =>
        assets.reduce((total, asset) => total + pick(asset), 0);
      return [
        kind,
        {
          transferBytes: sum((asset) => asset.transferBytes),
          decodedBytes: sum((asset) => asset.decodedBytes),
          transferBeforeValuesBytes: sum((asset) =>
            asset.responseEndMs <= report.firstValuesFrameMs ? asset.transferBytes : 0,
          ),
        },
      ];
    }),
  ) as Record<AssetKind, KindBytes>;

  const scripts_before_values = report.assets
    .filter((asset) => asset.kind === "js" && asset.responseEndMs <= report.firstValuesFrameMs)
    .map((asset) => asset.responseEndMs);
  const responses: Record<string, number> = {};
  const html = report.assets.find((asset) => asset.kind === "html");
  if (html) responses["HTML arrived"] = html.responseEndMs;
  if (scripts_before_values.length > 0) {
    responses["first script arrived"] = Math.min(...scripts_before_values);
    responses["last script before values arrived"] = Math.max(...scripts_before_values);
  }
  const wasm = report.assets.find((asset) => asset.path.endsWith("sheetwrite_wasm_bg.wasm"));
  if (wasm) responses["engine WASM arrived"] = wasm.responseEndMs;

  return {
    firstValuesFrameMs: report.firstValuesFrameMs,
    coverRemovedMs: report.coverRemovedMs,
    phases: report.phases,
    longTasks: report.longTasks,
    layoutShift: report.layoutShift,
    bytes,
    responses,
    domNodes: report.domNodes,
  };
}

async function run_round(
  base: string,
  round: number,
  variant: ColdStartVariant,
  options: Options,
): Promise<{ sample: RoundSample; assets: readonly AssetLoad[] }> {
  return with_fresh_profile(options.cpuThrottle, async (page, cdp) => {
    const url = page_url(base, variant, options.rows);
    await page.goto(new URL(BLANK_PAGE, base).href);
    const blank_heap = await heap_sample(cdp);

    const cold = await load(page, url);
    const loaded_heap = await heap_sample(cdp);
    const scroll = await run_interaction<ScrollReport>(page, "#run-scroll", "#cold-start-scroll");
    const batch_write = await bulk_write(page, variant, "#run-write", "#cold-start-write");
    const cell_write = await bulk_write(
      page,
      variant,
      "#run-write-cells",
      "#cold-start-write-cells",
    );

    let warm = cold;
    for (let visit = 2; visit <= WARM_LOAD; visit++) warm = await load(page, url);
    return {
      sample: {
        round,
        variant,
        cold: load_sample(cold),
        warm: load_sample(warm),
        blankHeap: blank_heap,
        loadedHeap: loaded_heap,
        scroll,
        batchWrite: batch_write,
        cellWrite: cell_write,
      },
      assets: cold.assets,
    };
  });
}

// Summaries ------------------------------------------------------------------

interface Spread {
  readonly median: number;
  readonly p95: number;
  readonly mad: number;
  readonly min: number;
  readonly max: number;
  readonly samples: number;
}

function spread(samples: readonly number[]): Spread | null {
  const finite = samples.filter(Number.isFinite);
  if (finite.length === 0) return null;
  const stat = summarize(finite);
  return {
    median: stat.median,
    p95: stat.p95,
    mad: medianAbsoluteDeviation(finite),
    min: stat.min,
    max: stat.max,
    samples: finite.length,
  };
}

/** Blocking time: each long task's time past `LONG_TASK_MS`, of the tasks that start before `until_ms`. */
function blocking_ms(load_sample_value: LoadSample, until_ms: number): number {
  return load_sample_value.longTasks
    .filter((task) => task.startMs < until_ms)
    .reduce((total, task) => total + Math.max(0, task.durationMs - LONG_TASK_MS), 0);
}

function kind_total(
  load_sample_value: LoadSample,
  field: keyof KindBytes,
  kinds: readonly AssetKind[] = ASSET_KINDS,
): number {
  return kinds.reduce((total, kind) => total + load_sample_value.bytes[kind][field], 0);
}

type Unit = "ms" | "KiB" | "MiB" | "count" | "fps" | "score";
type MetricRow = readonly [label: string, unit: Unit, pick: (sample: RoundSample) => number];

const METRICS: readonly MetricRow[] = [
  ["First frame with values, cold", "ms", (sample) => sample.cold.firstValuesFrameMs],
  ["First frame with values, warm", "ms", (sample) => sample.warm.firstValuesFrameMs],
  ["Loading cover gone, cold", "ms", (sample) => sample.cold.coverRemovedMs ?? Number.NaN],
  ["Layout shift until settled, cold", "score", (sample) => sample.cold.layoutShift],
  [
    "Blocking time until values show, cold",
    "ms",
    (sample) => blocking_ms(sample.cold, sample.cold.firstValuesFrameMs),
  ],
  [
    "Blocking time until values show, warm",
    "ms",
    (sample) => blocking_ms(sample.warm, sample.warm.firstValuesFrameMs),
  ],
  [
    "Blocking time until settled, cold",
    "ms",
    (sample) => blocking_ms(sample.cold, Number.POSITIVE_INFINITY),
  ],
  [
    "Longest task over 50 ms, cold",
    "ms",
    (sample) => Math.max(0, ...sample.cold.longTasks.map((task) => task.durationMs)),
  ],
  [
    "Transferred before values show, cold",
    "KiB",
    (sample) => kind_total(sample.cold, "transferBeforeValuesBytes") / KIB,
  ],
  [
    "Transferred by settle, cold",
    "KiB",
    (sample) => kind_total(sample.cold, "transferBytes") / KIB,
  ],
  ["  JS transferred", "KiB", (sample) => sample.cold.bytes.js.transferBytes / KIB],
  ["  JS decoded", "KiB", (sample) => sample.cold.bytes.js.decodedBytes / KIB],
  ["  WASM transferred", "KiB", (sample) => sample.cold.bytes.wasm.transferBytes / KIB],
  ["  WASM decoded", "KiB", (sample) => sample.cold.bytes.wasm.decodedBytes / KIB],
  ["  CSS transferred", "KiB", (sample) => sample.cold.bytes.css.transferBytes / KIB],
  ["  CSS decoded", "KiB", (sample) => sample.cold.bytes.css.decodedBytes / KIB],
  ["Transferred, warm", "KiB", (sample) => kind_total(sample.warm, "transferBytes") / KIB],
  [
    "Extra JS heap (V8)",
    "MiB",
    (sample) => (sample.loadedHeap.jsHeapBytes - sample.blankHeap.jsHeapBytes) / MIB,
  ],
  [
    "Extra DOM heap (Blink)",
    "MiB",
    (sample) => (sample.loadedHeap.blinkHeapBytes - sample.blankHeap.blinkHeapBytes) / MIB,
  ],
  [
    "WASM memory",
    "MiB",
    (sample) => (sample.loadedHeap.wasmMemoryBytes - sample.blankHeap.wasmMemoryBytes) / MIB,
  ],
  [
    "Other ArrayBuffers",
    "MiB",
    (sample) =>
      (sample.loadedHeap.arrayBufferBytes -
        sample.loadedHeap.wasmMemoryBytes -
        (sample.blankHeap.arrayBufferBytes - sample.blankHeap.wasmMemoryBytes)) /
      MIB,
  ],
  ["DOM elements", "count", (sample) => sample.cold.domNodes],
  ["Write 3,000 cells in one call, applied", "ms", (sample) => sample.batchWrite.applyMs],
  ["Write 3,000 cells in one call, painted", "ms", (sample) => sample.batchWrite.paintedMs],
  ["Write 3,000 cells one call each, painted", "ms", (sample) => sample.cellWrite.paintedMs],
  ["Scroll: worst frame interval", "ms", (sample) => sample.scroll.worstFrameMs],
  ["Scroll: stutters (frames ≥ 2 intervals)", "count", (sample) => sample.scroll.stutters],
  ["Scroll: average rate", "fps", (sample) => sample.scroll.averageFps],
  ["Scroll: median frame work", "ms", (sample) => sample.scroll.medianFrameWorkMs],
  ["Scroll: worst frame work", "ms", (sample) => sample.scroll.worstFrameWorkMs],
];

function format_value(value: number, unit: Unit): string {
  if (unit === "count") {
    return Number.isInteger(value) ? value.toLocaleString("en-US") : value.toFixed(1);
  }
  if (unit === "score") return value.toFixed(3);
  return value.toLocaleString("en-US", {
    minimumFractionDigits: unit === "KiB" ? 0 : 1,
    maximumFractionDigits: unit === "KiB" ? 0 : 1,
  });
}

function format_spread(stat: Spread | null, unit: Unit): string {
  if (stat === null) return "—";
  const suffix = unit === "count" || unit === "score" ? "" : ` ${unit}`;
  if (stat.min === stat.max) return `${format_value(stat.median, unit)}${suffix}`;
  return `${format_value(stat.median, unit)}${suffix} (${format_value(stat.min, unit)}–${format_value(stat.max, unit)}, MAD ${format_value(stat.mad, unit)})`;
}

/** Where each phase of a cold load starts and ends, since navigation, and how long it lasts. */
function phase_timeline(load_value: LoadSample): Map<string, { start: number; end: number }> {
  const timeline = new Map<string, { start: number; end: number }>();
  for (const [name, at] of Object.entries(load_value.responses)) {
    timeline.set(name, { start: at, end: at });
  }
  for (const phase of load_value.phases) {
    timeline.set(phase.name, { start: phase.startMs, end: phase.endMs });
  }
  timeline.set("first frame with values", {
    start: load_value.firstValuesFrameMs,
    end: load_value.firstValuesFrameMs,
  });
  if (load_value.coverRemovedMs !== null) {
    timeline.set("loading cover gone", {
      start: load_value.coverRemovedMs,
      end: load_value.coverRemovedMs,
    });
  }
  return timeline;
}

interface PhaseSummary {
  readonly name: string;
  readonly start: Spread | null;
  readonly end: Spread | null;
  readonly duration: Spread | null;
}

function phase_summaries(samples: readonly RoundSample[]): PhaseSummary[] {
  const timelines = samples.map((sample) => phase_timeline(sample.cold));
  const names = [...new Set(timelines.flatMap((timeline) => [...timeline.keys()]))];
  const at = (name: string, pick: (span: { start: number; end: number }) => number): number[] =>
    timelines.map((timeline) => {
      const span = timeline.get(name);
      return span === undefined ? Number.NaN : pick(span);
    });
  return names
    .map((name) => ({
      name,
      start: spread(at(name, (span) => span.start)),
      end: spread(at(name, (span) => span.end)),
      duration: spread(at(name, (span) => span.end - span.start)),
    }))
    .sort((left, right) => (left.start?.median ?? 0) - (right.start?.median ?? 0));
}

interface VariantSummary {
  readonly metrics: Readonly<Record<string, Spread | null>>;
  readonly phases: readonly PhaseSummary[];
}

function summarize_variant(samples: readonly RoundSample[]): VariantSummary {
  return {
    metrics: Object.fromEntries(
      METRICS.map(([label, , pick]) => [label.trim(), spread(samples.map(pick))]),
    ),
    phases: phase_summaries(samples),
  };
}

function asset_table(assets: readonly AssetLoad[]): string[] {
  const listed = assets.filter((asset) => asset.decodedBytes >= LISTED_ASSET_BYTES);
  const rest = assets.filter((asset) => asset.decodedBytes < LISTED_ASSET_BYTES);
  const rows = listed
    .toSorted((left, right) => left.responseEndMs - right.responseEndMs)
    .map(
      (asset) =>
        `| ${asset.path.replace(/-[a-z0-9]{8}(?=\.)/u, "-[hash]")} | ${asset.kind} | ${format_value(asset.transferBytes / KIB, "KiB")} | ${format_value(asset.decodedBytes / KIB, "KiB")} | ${format_value(asset.responseEndMs, "ms")} |`,
    );
  if (rest.length > 0) {
    const transfer = rest.reduce((total, asset) => total + asset.transferBytes, 0);
    const decoded = rest.reduce((total, asset) => total + asset.decodedBytes, 0);
    rows.push(
      `| ${rest.length} smaller files | — | ${format_value(transfer / KIB, "KiB")} | ${format_value(decoded / KIB, "KiB")} | — |`,
    );
  }
  return [
    "| File | Kind | Transferred KiB | Decoded KiB | Arrived (ms) |",
    "|---|---|---:|---:|---:|",
    ...rows,
  ];
}

interface Receipt {
  readonly protocolVersion: number;
  readonly commit: string;
  readonly dirty: boolean;
  readonly timestamp: string;
  readonly machine: string;
  readonly browserVersion: string;
  readonly sheetwriteVersion: string;
  readonly handsontableVersion: string;
  readonly rows: number;
  readonly rounds: number;
  readonly cpuThrottle: number;
  readonly conditions: RunConditions;
  readonly summary: Readonly<Record<string, VariantSummary>>;
  readonly roundOneAssets: Readonly<Record<string, readonly AssetLoad[]>>;
  readonly samples: readonly RoundSample[];
}

function render_markdown(receipt: Receipt): string {
  const variants = Object.keys(receipt.summary);
  const lines = [
    "# Cold-start benchmark",
    "",
    `Sheetwrite ${receipt.sheetwriteVersion} and Handsontable ${receipt.handsontableVersion}, production builds served with Brotli from 127.0.0.1. Headless Chromium ${receipt.browserVersion} on ${receipt.machine}${receipt.cpuThrottle > 1 ? `, CPU slowed ${receipt.cpuThrottle}×` : ""}, ${COLD_START_WINDOW.width} × ${COLD_START_WINDOW.height} window. ${receipt.rows.toLocaleString("en-US")} rows × 8 columns, completed rows locked, two dropdown columns. ${receipt.rounds} rounds, each variant in a fresh browser profile per round. Median (min–max, MAD); times since navigation start.`,
    "",
    `Load average (1, 5, 15 min) ${receipt.conditions.loadAverageStart.map((value) => value.toFixed(1)).join(", ")} at the start and ${receipt.conditions.loadAverageEnd.map((value) => value.toFixed(1)).join(", ")} at the end${receipt.conditions.powerSource === null ? "" : `; power: ${receipt.conditions.powerSource}`}${receipt.conditions.note === "" ? "" : `; ${receipt.conditions.note}`}.`,
    "",
    `| Metric | ${variants.join(" | ")} |`,
    `|---|${variants.map(() => "---:").join("|")}|`,
  ];
  for (const [label, unit] of METRICS) {
    const cells = variants.map((variant) =>
      format_spread(receipt.summary[variant]?.metrics[label.trim()] ?? null, unit),
    );
    lines.push(`| ${label} | ${cells.join(" | ")} |`);
  }

  lines.push("", "## Cold load timeline", "");
  for (const variant of variants) {
    lines.push(
      `### ${variant}`,
      "",
      "| Step | Starts (ms) | Ends (ms) | Takes (ms) |",
      "|---|---:|---:|---:|",
    );
    for (const phase of receipt.summary[variant]?.phases ?? []) {
      const is_point = phase.duration?.max === 0;
      lines.push(
        `| ${phase.name} | ${format_spread(phase.start, "ms")} | ${is_point ? "" : format_spread(phase.end, "ms")} | ${is_point ? "" : format_spread(phase.duration, "ms")} |`,
      );
    }
    lines.push("");
  }

  lines.push("## Files of one cold load (round 1)", "");
  for (const [variant, assets] of Object.entries(receipt.roundOneAssets)) {
    lines.push(`### ${variant}`, "", ...asset_table(assets), "");
  }
  return `${lines.join("\n").trimEnd()}\n`;
}

// Profile --------------------------------------------------------------------

interface ProfileNode {
  readonly id: number;
  readonly callFrame: { readonly functionName: string; readonly url: string };
  readonly children?: readonly number[];
}

interface CpuProfile {
  readonly nodes: readonly ProfileNode[];
  readonly samples?: readonly number[];
  readonly timeDeltas?: readonly number[];
}

/** Inclusive milliseconds by function name, counting a function once per sample. */
function inclusive_times(profile: CpuProfile): Map<string, number> {
  const parent = new Map<number, number>();
  const nodes = new Map<number, ProfileNode>();
  for (const node of profile.nodes) {
    nodes.set(node.id, node);
    for (const child of node.children ?? []) parent.set(child, node.id);
  }
  const totals = new Map<string, number>();
  const samples = profile.samples ?? [];
  const deltas = profile.timeDeltas ?? [];
  samples.forEach((sample, index) => {
    // A sample's time is the gap to the next sample.
    const ms = (deltas[index + 1] ?? 0) / 1_000;
    const seen = new Set<string>();
    for (let id: number | undefined = sample; id !== undefined; id = parent.get(id)) {
      const name = nodes.get(id)?.callFrame.functionName || "(anonymous)";
      if (seen.has(name)) continue;
      seen.add(name);
      totals.set(name, (totals.get(name) ?? 0) + ms);
    }
  });
  return totals;
}

async function profile_variants(options: Options, output: string): Promise<void> {
  const { dir, files } = await build_pages(true);
  const server = serve(files);
  const base = `http://${server.hostname}:${server.port}/`;
  const report: Record<string, unknown> = {};
  try {
    for (const variant of options.variants) {
      process.stderr.write(`cold-start profile: ${variant}\n`);
      report[variant] = await with_fresh_profile(options.cpuThrottle, async (page, cdp) => {
        await page.goto(new URL(BLANK_PAGE, base).href);
        await cdp.send("Profiler.enable");
        await cdp.send("Profiler.setSamplingInterval", { interval: PROFILE_SAMPLING_US });
        await cdp.send("Profiler.start");
        const loaded = await load(page, page_url(base, variant, options.rows));
        const { profile } = await cdp.send("Profiler.stop");
        const top = [...inclusive_times(profile)]
          .toSorted((left, right) => right[1] - left[1])
          .slice(0, PROFILE_TOP_FUNCTIONS)
          .map(([name, ms]) => ({ name, ms: Math.round(ms * 100) / 100 }));
        return { firstValuesFrameMs: loaded.firstValuesFrameMs, phases: loaded.phases, top };
      });
    }
  } finally {
    await server.stop(true);
    await rm(dir, { recursive: true, force: true });
  }
  await mkdir(dirname(output), { recursive: true });
  await writeFile(output, `${JSON.stringify(report, null, 2)}\n`);
}

async function run_benchmark(args: readonly string[]): Promise<void> {
  const options = parse_options(args);
  if (options.profileOutput !== undefined) {
    await profile_variants(options, options.profileOutput);
    return;
  }

  const meta = protocolCaptureMeta();
  const load_average_start = loadavg();
  const power_at_start = power_source();
  const { dir, files } = await build_pages(false);
  const server = serve(files);
  const base = `http://${server.hostname}:${server.port}/`;
  const samples: RoundSample[] = [];
  const round_one_assets: Record<string, readonly AssetLoad[]> = {};
  let browser_version = "unknown";
  try {
    const orders = counterbalancedOrder(options.variants, options.rounds, ORDER_SEED);
    for (const [index, order] of orders.entries()) {
      for (const variant of order) {
        process.stderr.write(`cold-start: round ${index + 1}/${options.rounds}, ${variant}\n`);
        const { sample, assets } = await run_round(base, index + 1, variant, options);
        samples.push(sample);
        if (index === 0) round_one_assets[variant] = assets;
      }
    }
    const browser = await chromium.launch({ headless: true });
    browser_version = browser.version();
    await browser.close();
  } finally {
    await server.stop(true);
    await rm(dir, { recursive: true, force: true });
  }

  const receipt: Receipt = {
    protocolVersion: COLD_START_PROTOCOL_VERSION,
    ...meta,
    machine: machineLabel(),
    browserVersion: browser_version,
    sheetwriteVersion: packageVersion("packages/core/package.json"),
    handsontableVersion: packageVersion("bench/node_modules/handsontable/package.json"),
    rows: options.rows,
    rounds: options.rounds,
    cpuThrottle: options.cpuThrottle,
    conditions: {
      loadAverageStart: load_average_start,
      loadAverageEnd: loadavg(),
      powerSource: power_at_start,
      note: options.conditions,
    },
    summary: Object.fromEntries(
      options.variants.map((variant) => [
        variant,
        summarize_variant(samples.filter((sample) => sample.variant === variant)),
      ]),
    ),
    roundOneAssets: round_one_assets,
    samples,
  };
  const markdown = render_markdown(receipt);
  await mkdir(dirname(options.output), { recursive: true });
  await writeFile(options.output, `${JSON.stringify(receipt, null, 2)}\n`);
  await writeFile(options.markdownOutput, markdown);
  process.stdout.write(markdown);
}

if (import.meta.main) {
  await run_benchmark(process.argv.slice(2).filter((argument) => argument !== "--"));
}
