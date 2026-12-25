import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join, relative, resolve } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

import { optionValue } from "../bench/src/cli-options.js";
import {
  checkEvidence,
  dict,
  ISO_TIMESTAMP,
  list,
  literal,
  number,
  object,
  oneOf,
  optional,
  text,
} from "../bench/src/evidence-schema.js";
import { inlineCssImports } from "./flatten-styles.js";
import { readReleaseManifestDigest } from "./release-artifacts.js";
import { readJson } from "./script-io.js";
import {
  CLOSURES,
  loadPackedArtifacts,
  measureClosure,
  packPackages,
  repositoryRoot,
  runCommand,
} from "./size-install.js";
import { PUBLISHABLE_PACKAGE_ORDER } from "./workspace-tooling.js";

const SIZE_REPORT_VERSION = 3;

export type MetricUnit = "bytes" | "count";

export interface Metric {
  actual: number;
  unit: MetricUnit;
}

export interface SizeReleaseSnapshot {
  version: string;
  capturedAt?: string;
  source: string;
  metrics: Record<string, Metric>;
}

export interface SizeHistory {
  schemaVersion: 1;
  releases: SizeReleaseSnapshot[];
}

const BUNDLERS = ["vite", "webpack", "next"] as const;
const ASSET_KINDS = ["javascript", "css", "wasm"] as const;

/** What `test/bundler-fixtures` writes for each bundler: its files and when a page loads them. */
export interface BundlerAssets {
  bundler: (typeof BUNDLERS)[number];
  assets: { path: string; kind: (typeof ASSET_KINDS)[number]; roles: string[] }[];
}

/** One engine module as a browser fetches it, against its delivery budget. */
export interface EngineModuleReport {
  /** `primary`, or the family name. */
  name: string;
  /** Path inside the `@sheetwrite/wasm` package. */
  path: string;
  brotliBytes: number;
  budgetBytes: number;
}

export interface EngineReport {
  modules: EngineModuleReport[];
  /** What a page fetches before its first formula runs. */
  firstLoad: { paths: string[]; brotliBytes: number; budgetBytes: number };
}

/**
 * `scripts/size-budgets.json`: reviewed evidence, like the benchmark baselines.
 * `reason` records how the current budgets were set.
 */
export interface SizeBudgets {
  reason: string;
  engine: { firstLoadBrotliBytes: number; modules: Record<string, number> };
}

export interface SizeReport {
  schemaVersion: number;
  meta: { commit: string; dirty: boolean; timestamp: string };
  metrics: Record<string, Metric>;
  engine: EngineReport;
}

const bundler_assets_root = join(repositoryRoot, "test-results/bundlers");
const report_path = join(import.meta.dir, "size-report.json");
const history_path = join(import.meta.dir, "size-history.json");
const budgets_path = join(import.meta.dir, "size-budgets.json");

export const ENGINE_PRIMARY_MODULE = "pkg/sheetwrite_wasm_bg.wasm";
const ENGINE_FAMILY_DIRECTORY = "pkg/families";
/**
 * The engine files a page fetches before its first formula: the primary
 * module, the glue that instantiates it, and the family loader. The first-load
 * budget is the default engine just before the split (407,346 Brotli bytes)
 * plus its glue (8,461): splitting the engine into families must not grow the
 * first load.
 */
export const ENGINE_FIRST_LOAD_FILES = [
  ENGINE_PRIMARY_MODULE,
  "pkg/sheetwrite_wasm_factory.js",
  "families.mjs",
  "pkg/sheetwrite_families.js",
];

/**
 * Brotli bytes a page fetched for the default engine just before the split
 * and its glue, the first load that the engine families replaced.
 */
export const DEFAULT_ENGINE_FIRST_LOAD_BROTLI_BYTES = 415_807;

function is_non_negative_integer(value: unknown): value is number {
  return Number.isInteger(value) && Number(value) >= 0;
}

function compressedSizes(data: Uint8Array): {
  rawBytes: number;
  gzipBytes: number;
  brotliBytes: number;
} {
  return {
    rawBytes: data.byteLength,
    gzipBytes: gzipSync(data, { level: 9 }).byteLength,
    brotliBytes: brotliCompressSync(data, {
      params: {
        [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_GENERIC,
        [constants.BROTLI_PARAM_QUALITY]: 11,
        [constants.BROTLI_PARAM_SIZE_HINT]: data.byteLength,
      },
    }).byteLength,
  };
}

function metric_segment(value: string): string {
  return value.replace(/[^a-zA-Z0-9]+(.)/g, (_, next: string) => next.toUpperCase());
}

/** What a page downloads at once. No lazy file may be among it. */
const INITIAL_ROLES = new Set([
  "core-initial",
  "react-initial",
  "vue-initial",
  "svelte-initial",
  "shell-initial",
]);

export function leakedLazyAssets({ assets }: BundlerAssets): string[] {
  return assets
    .filter(
      ({ roles }) =>
        roles.some((role) => role.endsWith("-async")) &&
        roles.some((role) => INITIAL_ROLES.has(role)),
    )
    .map(({ path }) => path);
}

async function add_bundler_metrics(metrics: Record<string, Metric>): Promise<void> {
  for (const bundler of BUNDLERS) {
    const found = await readJson<BundlerAssets>(join(bundler_assets_root, `${bundler}.json`));
    const leaked = leakedLazyAssets(found);
    if (leaked.length > 0) {
      throw new Error(`${bundler} loads lazy files with the page: ${leaked.join(", ")}`);
    }
    for (const { path, kind, roles } of found.assets) {
      const sizes = compressedSizes(await readFile(join(repositoryRoot, path)));
      for (const role of roles) {
        for (const [size, bytes] of Object.entries(sizes)) {
          const metric = (metrics[`bundler.${bundler}.${metric_segment(role)}.${kind}.${size}`] ??=
            { actual: 0, unit: "bytes" });
          metric.actual += bytes;
        }
      }
    }
  }
}

/**
 * Core's stylesheets as an app loads them: `styles.css` with the parts it
 * imports (all of them, in order), each part on its own with the files it
 * imports (grid.css brings tokens.css and primitives.css), the icon sheet
 * that icons.css loads, and shell.css.
 */
async function core_stylesheets(): Promise<{ name: string; bytes: Uint8Array }[]> {
  const core = join(repositoryRoot, "packages/core");
  const index = await readFile(join(core, "styles.css"), "utf8");
  const parts = [...index.matchAll(/@import "\.\/styles\/([a-z-]+)\.css";/g)].map(
    (match) => match[1] ?? "",
  );
  if (parts.length === 0) throw new Error("packages/core/styles.css imports no style parts");
  const part_sheets = await Promise.all(
    parts.map(async (part) => ({
      name: `styles.${metric_segment(part)}`,
      bytes: Buffer.from(await inlineCssImports(join(core, "styles", `${part}.css`))),
    })),
  );
  return [
    {
      name: "styles",
      bytes: Buffer.concat(part_sheets.map((sheet) => sheet.bytes)),
    },
    ...part_sheets,
    {
      name: "styles.iconSheet",
      bytes: await readFile(join(core, "styles/icons.svg")),
    },
    {
      name: "shell",
      bytes: await readFile(join(core, "shell.css")),
    },
  ];
}

/**
 * Brotli bytes of the primary engine module, each family module and the first
 * load, read from an unpacked `@sheetwrite/wasm`, each with its budget from
 * `scripts/size-budgets.json`. Each budget is the size CI measured on develop
 * when the budgets were last set, plus a fixed headroom of 2,048 bytes that
 * pull requests share (docs/contributing/rust.md). A module without a budget,
 * or a budget without a module, fails: a new family needs a reviewed budget.
 */
export async function measureEngineModules(
  packageRoot: string,
  budgets: SizeBudgets["engine"],
): Promise<EngineReport> {
  const brotli_bytes = async (path: string): Promise<number> =>
    compressedSizes(await readFile(join(packageRoot, path))).brotliBytes;
  const families = (await readdir(join(packageRoot, ENGINE_FAMILY_DIRECTORY)))
    .filter((file) => file.endsWith(".wasm"))
    .sort();
  const paths = new Map([
    ["primary", ENGINE_PRIMARY_MODULE],
    ...families.map(
      (file) => [basename(file, ".wasm"), `${ENGINE_FAMILY_DIRECTORY}/${file}`] as const,
    ),
  ]);
  const unbudgeted = [...paths.keys()].filter((name) => budgets.modules[name] === undefined);
  const stale = Object.keys(budgets.modules).filter((name) => !paths.has(name));
  if (unbudgeted.length > 0 || stale.length > 0) {
    throw new Error(
      `scripts/size-budgets.json does not match the engine modules (no budget: ${unbudgeted.join(", ") || "none"}; no module: ${stale.join(", ") || "none"})`,
    );
  }
  const modules = await Promise.all(
    [...paths].map(async ([name, path]) => ({
      name,
      path,
      brotliBytes: await brotli_bytes(path),
      budgetBytes: budgets.modules[name] ?? 0,
    })),
  );
  const first_load = await Promise.all(ENGINE_FIRST_LOAD_FILES.map(brotli_bytes));
  return {
    modules,
    firstLoad: {
      paths: ENGINE_FIRST_LOAD_FILES,
      brotliBytes: first_load.reduce((sum, bytes) => sum + bytes, 0),
      budgetBytes: budgets.firstLoadBrotliBytes,
    },
  };
}

/** Each engine module and the first load that exceed their budget, as messages. */
export function engineBudgetFailures(engine: EngineReport): string[] {
  return [...engine.modules, { name: "first load", ...engine.firstLoad }]
    .filter((entry) => entry.brotliBytes > entry.budgetBytes)
    .map(
      (entry) =>
        `Engine ${entry.name} is ${entry.brotliBytes.toLocaleString("en-US")} Brotli bytes, over its budget of ${entry.budgetBytes.toLocaleString("en-US")}`,
    );
}

export function formatEngineTable(engine: EngineReport): string {
  const row = (name: string, path: string, brotli: number, budget: number): string =>
    `${name}\t${path}\t${brotli.toLocaleString("en-US")}\t${budget.toLocaleString("en-US")}\t${brotli > budget ? "over" : "ok"}`;
  return [
    "engine module\tfile\tbrotli B\tbudget B\tstatus",
    ...engine.modules.map((entry) =>
      row(entry.name, entry.path, entry.brotliBytes, entry.budgetBytes),
    ),
    row(
      "first load",
      engine.firstLoad.paths.join(" + "),
      engine.firstLoad.brotliBytes,
      engine.firstLoad.budgetBytes,
    ),
  ].join("\n");
}

/** The engine report of the packed `@sheetwrite/wasm` tarball, unpacked under `temporary_root`. */
async function packed_engine_report(
  tarball_path: string,
  temporary_root: string,
): Promise<EngineReport> {
  const directory = join(temporary_root, "engine-modules");
  await mkdir(directory);
  await runCommand(["tar", "-xzf", tarball_path, "-C", directory]);
  const budgets = await readJson<SizeBudgets>(budgets_path);
  return measureEngineModules(join(directory, "package"), budgets.engine);
}

async function build_size_report(
  reuse_bundlers: boolean,
  artifact_directory?: string,
): Promise<SizeReport> {
  const temporary_root = await mkdtemp(join(tmpdir(), "sheetwrite-size-report-"));
  try {
    const packed_packages =
      artifact_directory === undefined
        ? await packPackages(temporary_root)
        : await loadPackedArtifacts(artifact_directory);
    const tarballs = new Map(packed_packages.map((entry) => [entry.name, entry.tarballPath]));
    const metrics: Record<string, Metric> = {};
    for (const { name, tarballBytes, unpackedBytes, fileCount } of packed_packages) {
      metrics[`package.${name}.tarballBytes`] = { actual: tarballBytes, unit: "bytes" };
      metrics[`package.${name}.unpackedBytes`] = { actual: unpackedBytes, unit: "bytes" };
      metrics[`package.${name}.fileCount`] = { actual: fileCount, unit: "count" };
    }

    const closures = await Promise.all(
      Object.entries(CLOSURES).map(([name, packages]) =>
        measureClosure(name, packages, tarballs, temporary_root),
      ),
    );
    for (const { name, packageCount, logicalBytes } of closures) {
      metrics[`closure.${name}.packageCount`] = { actual: packageCount, unit: "count" };
      metrics[`closure.${name}.logicalBytes`] = { actual: logicalBytes, unit: "bytes" };
    }

    if (!reuse_bundlers) {
      const artifacts =
        artifact_directory === undefined ? [] : ["--artifacts", resolve(artifact_directory)];
      await runCommand(["node", "test/bundler-fixtures/run.mjs", ...artifacts]);
    }
    await add_bundler_metrics(metrics);

    for (const { name, bytes } of await core_stylesheets()) {
      for (const [size, actual] of Object.entries(compressedSizes(bytes))) {
        metrics[`css.${name}.${size}`] = { actual, unit: "bytes" };
      }
    }

    const engine_tarball = tarballs.get("@sheetwrite/wasm");
    if (engine_tarball === undefined) throw new Error("No packed @sheetwrite/wasm to measure");
    const engine = await packed_engine_report(engine_tarball, temporary_root);
    for (const entry of [...engine.modules, { name: "firstLoad", ...engine.firstLoad }]) {
      metrics[`engine.${entry.name}.brotliBytes`] = { actual: entry.brotliBytes, unit: "bytes" };
    }

    const changes = await runCommand(["git", "status", "--porcelain", "--untracked-files=no"]);
    return {
      schemaVersion: SIZE_REPORT_VERSION,
      meta: {
        commit: (await runCommand(["git", "rev-parse", "HEAD"])).trim(),
        dirty: changes.trim() !== "",
        timestamp: new Date().toISOString(),
      },
      metrics: Object.fromEntries(
        Object.entries(metrics).sort(([left], [right]) => left.localeCompare(right)),
      ),
      engine,
    };
  } finally {
    await rm(temporary_root, { recursive: true, force: true });
  }
}

export function formatMetricDisplay(
  metric: Pick<Metric, "actual" | "unit">,
): readonly [value: string, unit: string] {
  if (metric.unit === "count") return [metric.actual.toLocaleString("en-US"), "count"];
  if (metric.actual >= 1024 ** 3) return [(metric.actual / 1024 ** 3).toFixed(2), "GiB"];
  if (metric.actual >= 1024 ** 2) return [(metric.actual / 1024 ** 2).toFixed(2), "MiB"];
  if (metric.actual >= 1024) return [(metric.actual / 1024).toFixed(1), "KiB"];
  return [metric.actual.toLocaleString("en-US"), "B"];
}

export function formatMetricDelta(
  current: Pick<Metric, "actual" | "unit">,
  previous: Pick<Metric, "actual" | "unit"> | undefined,
): readonly [change: string, percentage: string] {
  if (previous === undefined || previous.unit !== current.unit) return ["not tracked", "—"];
  const delta = current.actual - previous.actual;
  const [magnitude, unit] = formatMetricDisplay({
    actual: Math.abs(delta),
    unit: current.unit,
  });
  const change = delta === 0 ? `0 ${unit}` : `${delta > 0 ? "+" : "-"}${magnitude} ${unit}`;
  // A change too small to show reads "0.0%", never "-0.0%" or "+0.0%".
  const shown_percent = previous.actual === 0 ? "" : ((delta / previous.actual) * 100).toFixed(1);
  const percentage =
    previous.actual === 0
      ? current.actual === 0
        ? "0.0%"
        : "new"
      : Number(shown_percent) === 0
        ? "0.0%"
        : `${delta > 0 ? "+" : ""}${shown_percent}%`;
  return [change, percentage];
}

function format_table(report: SizeReport): string {
  const rows = ["metric\tactual\tunit"];
  for (const [key, metric] of Object.entries(report.metrics)) {
    rows.push([key, ...formatMetricDisplay(metric)].join("\t"));
  }
  return rows.join("\n");
}

function format_release_comparison(
  current: Record<string, Metric>,
  baseline: SizeReleaseSnapshot,
): string {
  const rows = [`metric\tcurrent\tunit\tchange vs v${baseline.version}\tchange %`];
  for (const [key, previous] of Object.entries(baseline.metrics)) {
    const metric = current[key];
    if (metric === undefined || metric.unit !== previous.unit) continue;
    rows.push(
      [key, ...formatMetricDisplay(metric), ...formatMetricDelta(metric, previous)].join("\t"),
    );
  }
  return rows.join("\n");
}

function assert_release_version(version: string): void {
  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(`Invalid release version: ${version}`);
  }
}

export interface RegistryAccess {
  fetch: (url: string) => Promise<Response>;
  sleep: (milliseconds: number) => Promise<unknown>;
  log: (message: string) => void;
}

const PUBLISHED_WAIT_LIMIT_MS = 600_000;

// npm lists a new version, and serves its tarball, a few minutes after publishing.
// Wait out a 404 or network error with backoff; fail on any other status.
async function fetch_published(
  url: string,
  label: string,
  access: RegistryAccess,
): Promise<Response | undefined> {
  let waited = 0;
  let delay = 10_000;
  for (;;) {
    let response: Response | undefined;
    let reason: string;
    try {
      response = await access.fetch(url);
      if (response.status !== 404) return response;
      reason = "404";
    } catch (error) {
      reason = error instanceof Error ? error.message : String(error);
    }
    if (waited + delay > PUBLISHED_WAIT_LIMIT_MS) return response;
    access.log(`${label}: ${reason}; retrying in ${delay / 1000} s`);
    await access.sleep(delay);
    waited += delay;
    delay = Math.min(delay * 2, 60_000);
  }
}

export async function capturePublishedRelease(
  version: string,
  access: RegistryAccess = {
    fetch: (url) => fetch(url),
    sleep: Bun.sleep,
    log: console.log,
  },
): Promise<SizeReleaseSnapshot> {
  assert_release_version(version);
  const metrics: SizeReleaseSnapshot["metrics"] = {};
  for (const package_name of PUBLISHABLE_PACKAGE_ORDER) {
    const metadata_response = await fetch_published(
      `https://registry.npmjs.org/${encodeURIComponent(package_name)}/${encodeURIComponent(version)}`,
      `${package_name}@${version} metadata`,
      access,
    );
    if (!metadata_response?.ok) {
      throw new Error(`Published package not found: ${package_name}@${version}`);
    }
    const metadata = (await metadata_response.json()) as {
      dist?: { fileCount?: number; tarball?: string; unpackedSize?: number };
      version?: string;
    };
    if (
      metadata.version !== version ||
      !metadata.dist?.tarball ||
      !is_non_negative_integer(metadata.dist.fileCount) ||
      !is_non_negative_integer(metadata.dist.unpackedSize)
    ) {
      throw new Error(`Incomplete registry size metadata: ${package_name}@${version}`);
    }
    const tarball_response = await fetch_published(
      metadata.dist.tarball,
      `${package_name}@${version} tarball`,
      access,
    );
    if (!tarball_response?.ok) throw new Error(`Cannot download ${package_name}@${version}`);
    const prefix = `package.${package_name}`;
    metrics[`${prefix}.tarballBytes`] = {
      actual: (await tarball_response.arrayBuffer()).byteLength,
      unit: "bytes",
    };
    metrics[`${prefix}.unpackedBytes`] = {
      actual: metadata.dist.unpackedSize,
      unit: "bytes",
    };
    metrics[`${prefix}.fileCount`] = {
      actual: metadata.dist.fileCount,
      unit: "count",
    };
  }
  return {
    version,
    capturedAt: new Date().toISOString(),
    source: "npm registry published artifacts",
    metrics,
  };
}
const SIZE_HISTORY = object({
  schemaVersion: literal(1),
  releases: list(
    object({
      version: text(),
      capturedAt: optional(ISO_TIMESTAMP),
      source: text(),
      metrics: dict(object({ actual: number(), unit: oneOf(["bytes", "count"]) })),
    }),
    { uniqueBy: (release: SizeReleaseSnapshot) => release.version },
  ),
});

export function validateSizeHistory(
  value: unknown,
  file = "scripts/size-history.json",
): SizeHistory {
  checkEvidence<SizeHistory>(SIZE_HISTORY, value, file);
  return value;
}

async function read_size_history(): Promise<SizeHistory> {
  return validateSizeHistory(await readJson<unknown>(history_path));
}

async function record_release(history: SizeHistory, release: SizeReleaseSnapshot): Promise<void> {
  if (history.releases.some((entry) => entry.version === release.version)) {
    throw new Error(`Size history already contains v${release.version}`);
  }
  const updated: SizeHistory = {
    schemaVersion: 1,
    releases: [...history.releases, release],
  };
  await writeFile(history_path, `${JSON.stringify(updated, null, 2)}\n`);
  await runCommand(["bun", "fmt", history_path]);
}

async function record(version: string | undefined): Promise<void> {
  if (version === undefined) throw new Error("record mode requires --version");
  const history = await read_size_history();
  const file = relative(repositoryRoot, history_path);
  if (history.releases.some((release) => release.version === version)) {
    console.log(`Published v${version} is already present in ${file}`);
    return;
  }
  await record_release(history, await capturePublishedRelease(version));
  console.log(`Recorded published v${version} in ${file}`);
}

async function report(): Promise<void> {
  const artifact_directory = optionValue(process.argv, "--artifacts");
  const required_artifacts = process.env.SHEETWRITE_RELEASE_ARTIFACTS;
  if (process.env.SHEETWRITE_ARTIFACT_ONLY === "1" && artifact_directory === undefined) {
    throw new Error("Artifact-only size reporting requires --artifacts");
  }
  if (
    required_artifacts !== undefined &&
    (artifact_directory === undefined ||
      resolve(artifact_directory) !== resolve(required_artifacts))
  ) {
    throw new Error("Size report artifact input differs from the canonical artifact set");
  }

  const sizes = await build_size_report(
    process.argv.includes("--reuse-bundlers"),
    artifact_directory,
  );
  // On one line, so that the formatter keeps each metric on a line of its own.
  await writeFile(report_path, JSON.stringify(sizes));
  await runCommand(["bun", "fmt", report_path]);
  console.log(format_table(sizes));
  const baseline = (await read_size_history()).releases.at(-1);
  if (baseline !== undefined) {
    console.log(
      `\nCurrent workspace vs latest published release:\n${format_release_comparison(sizes.metrics, baseline)}`,
    );
  }
  process.stdout.write(`\nEngine modules (Brotli):\n${formatEngineTable(sizes.engine)}\n`);
  console.log(`JSON report: ${relative(repositoryRoot, report_path)}`);
  if (artifact_directory !== undefined) {
    console.log(
      `Artifact manifest SHA-512: ${await readReleaseManifestDigest(artifact_directory)}`,
    );
  }
  const over_budget = engineBudgetFailures(sizes.engine);
  if (over_budget.length > 0) throw new Error(over_budget.join("\n"));
}

if (import.meta.main) {
  const mode = process.argv[2] ?? "report";
  if (mode === "report") await report();
  else if (mode === "record") await record(optionValue(process.argv, "--version"));
  else throw new Error(`Unknown size-report mode: ${mode}`);
}
