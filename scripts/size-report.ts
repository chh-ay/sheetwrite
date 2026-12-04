import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative, resolve, sep } from "node:path";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

import { optionValue } from "../bench/src/cli-options.js";
import { readReleaseManifestDigest } from "./release-artifacts.js";
import { readJson } from "./script-io.js";
import {
  assertAttributionAssetsFresh,
  buildAttributionFindings,
  loadBundlerEvidence,
} from "./size-bundler-evidence.js";
import {
  loadPackedArtifacts,
  measureClosure,
  OPTIONAL_PACKAGE_CLOSURES,
  packPackages,
  runCommand,
} from "./size-install.js";
import { PUBLISHABLE_PACKAGE_ORDER } from "./workspace-tooling.js";

export const SIZE_PROTOCOL_VERSION = 2;
export const SIZE_TOOL_NAME = "sheetwrite-delivery-size";
export const SIZE_TOOL_VERSION = "2.0.0";
export const BUNDLER_SOURCE_MAP_MODE = "hidden-external";

export type MetricUnit = "bytes" | "count";
export type PackedCategory =
  | "assets"
  | "css"
  | "declarations"
  | "maps"
  | "metadata"
  | "runtime-js"
  | "runtime-source"
  | "wasm";
export type AssetKind = "css" | "javascript" | "wasm";

export interface PackFile {
  path: string;
  size: number;
}

export interface PackResult {
  filename: string;
  size: number;
  unpackedSize: number;
  files: readonly PackFile[];
}

export interface Metric {
  actual: number;
  unit: MetricUnit;
  category: string;
  owner: string;
}

export interface SizeReleaseSnapshot {
  version: string;
  capturedAt?: string;
  source: string;
  metrics: Record<string, Pick<Metric, "actual" | "unit">>;
}

export interface SizeHistory {
  schemaVersion: 1;
  releases: SizeReleaseSnapshot[];
}

export interface BundlerAsset {
  path: string;
  kind: AssetKind;
  owner: string;
  roles: string[];
}
export interface BundlerProvenance {
  buildMode: string;
  minified: boolean;
  minifier: { name: string; version: string };
  externals: string[];
  target: string;
  sourceMaps: string;
  attributionMethod: string;
}

export interface BundlerModuleAttribution {
  id: string;
  owner: string;
  attribution: "source-map" | "opaque-asset";
  rawBytes: number;
  gzipBytes: number;
  brotliBytes: number;
}
export interface BundlerAttributedAsset {
  path: string;
  sha256: string;
}

export interface BundlerEntryAttribution {
  name: string;
  entry: string;
  eagerImports: string[];
  assets: BundlerAttributedAsset[];
  generatedBytes: number;
  modules: BundlerModuleAttribution[];
}

export interface BundlerEvidence {
  schemaVersion: number;
  bundler: "next" | "vite" | "webpack";
  version: string;
  assets: BundlerAsset[];
  provenance: BundlerProvenance;
  attribution: BundlerEntryAttribution[];
}

export interface PackageReport {
  name: string;
  tarballBytes: number;
  unpackedBytes: number;
  fileCount: number;
  categories: Record<PackedCategory, number>;
}

export interface ClosureReport {
  name: string;
  packageCount: number;
  logicalBytes: number;
  packages: string[];
}

export interface AssetReport extends BundlerAsset {
  rawBytes: number;
  gzipBytes: number;
  brotliBytes: number;
  sha256: string;
}
export interface AttributionFindings {
  comparison: {
    entry: "core-first-paint";
    buildMode: string;
    minified: true;
    externals: string[];
    target: string;
    sourceMaps: string;
    attributionMethod: string;
    minifiers: Record<"next" | "vite", { name: string; version: string }>;
    fixtureAndConfigurationDifferences: Array<{
      bundler: "next" | "vite";
      eagerImports: string[];
      nonSheetwriteRawBytes: number;
      opaqueFrameworkRawBytes: number;
    }>;
  };
  firstPaint: Array<{
    bundler: "next" | "vite";
    generatedBytes: number;
    sheetwriteRawBytes: number;
    rootBarrelRawBytes: number;
    eagerImports: string[];
  }>;
  subpaths: Array<{
    subpath: "sync" | "collaboration" | "rebase" | "persistence";
    publicExportAdded: false;
    decision: "retain-root-export" | "requires-isolated-subpath-proof";
    reason: string;
    retainedModules: Array<{
      bundler: "next" | "vite";
      rawBytes: number;
      brotliBytes: number;
    }>;
    materialWinThreshold: { brotliBytes: 7680; percent: 10 };
  }>;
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

/** `scripts/size-budgets.json`: reviewed evidence, like the benchmark baselines. */
export interface SizeBudgets {
  engine: { firstLoadBrotliBytes: number; modules: Record<string, number> };
}

export interface SizeReport {
  schemaVersion: number;
  protocolVersion: number;
  tool: { name: string; version: string };
  /** Protocol-binding capture stamp; the docs evidence page requires it. */
  meta: { commit: string; dirty: boolean; timestamp: string };
  toolchain: Record<string, string>;
  metrics: Record<string, Metric>;
  packages: PackageReport[];
  closures: ClosureReport[];
  bundlers: Array<{
    name: BundlerEvidence["bundler"];
    version: string;
    provenance: BundlerProvenance;
    attribution: BundlerEntryAttribution[];
    assets: AssetReport[];
  }>;
  attributionFindings: AttributionFindings;
  engine: EngineReport;
  reproduction: string;
}

export const repositoryRoot = resolve(import.meta.dir, "..");
export const bundlerEvidenceRoot = join(repositoryRoot, "test-results/bundlers");
const report_path = join(import.meta.dir, "size-report.json");
const history_path = join(import.meta.dir, "size-history.json");
const budgets_path = join(import.meta.dir, "size-budgets.json");

export const ENGINE_PRIMARY_MODULE = "pkg/sheetwrite_wasm_bg.wasm";
const ENGINE_FAMILY_DIRECTORY = "pkg/families";
/**
 * The engine files a page fetches before its first formula: the primary
 * module, the glue that instantiates it, and the family loader. The first-load
 * budget is the 0.7.4 default engine (394,962 Brotli bytes) plus its glue
 * (7,542): splitting the engine into families must not grow the first load.
 */
export const ENGINE_FIRST_LOAD_FILES = [
  ENGINE_PRIMARY_MODULE,
  "pkg/sheetwrite_wasm_factory.js",
  "families.mjs",
  "pkg/sheetwrite_families.js",
];

/**
 * Brotli bytes a page fetched for the 0.7.4 default engine and its glue, the
 * first load that the engine families replaced.
 */
export const ENGINE_0_7_4_FIRST_LOAD_BROTLI_BYTES = 402_504;

export function isNonNegativeInteger(value: unknown): value is number {
  return (
    typeof value === "number" && Number.isFinite(value) && value >= 0 && Number.isInteger(value)
  );
}

export function compressedSizes(data: Uint8Array): {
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

function add_metric(
  metrics: Record<string, Metric>,
  key: string,
  actual: number,
  unit: MetricUnit,
  category: string,
  owner: string,
): void {
  if (metrics[key] !== undefined) throw new Error(`Duplicate size metric ${key}`);
  if (!isNonNegativeInteger(actual)) throw new Error(`Metric ${key} is non-finite or malformed`);
  metrics[key] = { actual, unit, category, owner };
}

async function report_asset(asset: BundlerAsset): Promise<AssetReport> {
  const absolute_path = resolve(repositoryRoot, asset.path);
  if (!absolute_path.startsWith(`${repositoryRoot}${sep}`)) {
    throw new Error(`Bundler asset escapes repository root: ${asset.path}`);
  }
  const content = await readFile(absolute_path);
  const compressed = compressedSizes(content);
  return {
    ...asset,
    ...compressed,
    sha256: createHash("sha256").update(content).digest("hex"),
  };
}
function metric_segment(value: string): string {
  return value.replace(/[^a-zA-Z0-9]+(.)/g, (_, next: string) => next.toUpperCase());
}

export function addPackageSizeMetrics(
  metrics: Record<string, Metric>,
  report: PackageReport,
): void {
  const prefix = `package.${report.name}`;
  add_metric(
    metrics,
    `${prefix}.tarballBytes`,
    report.tarballBytes,
    "bytes",
    "package-tarball",
    report.name,
  );
  add_metric(
    metrics,
    `${prefix}.unpackedBytes`,
    report.unpackedBytes,
    "bytes",
    "package-unpacked",
    report.name,
  );
  add_metric(
    metrics,
    `${prefix}.fileCount`,
    report.fileCount,
    "count",
    "package-files",
    report.name,
  );
  for (const [category, bytes] of Object.entries(report.categories).sort(([left], [right]) =>
    left.localeCompare(right),
  )) {
    add_metric(
      metrics,
      `${prefix}.${metric_segment(category)}Bytes`,
      bytes,
      "bytes",
      `package-unpacked-${category}`,
      report.name,
    );
  }
}

/**
 * Core's stylesheets as an app loads them: `styles.css` with the parts it
 * imports (all of them, in order), each part on its own with the files it
 * imports (grid.css brings tokens.css and primitives.css), the icon sheet
 * that icons.css loads, and shell.css.
 */
async function core_stylesheets(): Promise<{ name: string; owner: string; bytes: Uint8Array }[]> {
  const core = join(repositoryRoot, "packages/core");
  const index = await readFile(join(core, "styles.css"), "utf8");
  const parts = [...index.matchAll(/@import "\.\/styles\/([a-z-]+)\.css";/g)].map(
    (match) => match[1] ?? "",
  );
  if (parts.length === 0) throw new Error("packages/core/styles.css imports no style parts");
  const part_sheets = await Promise.all(
    parts.map(async (part) => ({
      name: `styles.${metric_segment(part)}`,
      owner: `@sheetwrite/core/styles/${part}.css`,
      bytes: Buffer.from(await inline_css_imports(join(core, "styles", `${part}.css`))),
    })),
  );
  return [
    {
      name: "styles",
      owner: "@sheetwrite/core/styles.css",
      bytes: Buffer.concat(part_sheets.map((sheet) => sheet.bytes)),
    },
    ...part_sheets,
    {
      name: "styles.iconSheet",
      owner: "@sheetwrite/core/styles/icons.svg",
      bytes: await readFile(join(core, "styles/icons.svg")),
    },
    {
      name: "shell",
      owner: "@sheetwrite/core/shell.css",
      bytes: await readFile(join(core, "shell.css")),
    },
  ];
}

/** A stylesheet with its relative `@import`s inlined, as a bundler serves it. */
async function inline_css_imports(path: string): Promise<string> {
  const css = await readFile(path, "utf8");
  const imports = [...css.matchAll(/@import "(\.\/[a-z/-]+\.css)";/g)];
  const inlined = await Promise.all(
    imports.map((match) => inline_css_imports(join(dirname(path), match[1] ?? ""))),
  );
  return imports.reduce(
    (result, match, index) => result.replace(match[0], inlined[index] ?? ""),
    css,
  );
}

/**
 * Brotli bytes of the primary engine module, each family module and the first
 * load, read from an unpacked `@sheetwrite/wasm`, each with its budget from
 * `scripts/size-budgets.json`. Each module's budget is its size when it was set
 * plus 4 KiB, the per-pull-request engine allowance in
 * docs/contributing/rust.md. A module without a budget, or a budget without a
 * module, fails: a new family needs a reviewed budget.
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
        : await loadPackedArtifacts(artifact_directory, temporary_root);
    const tarballs = new Map(packed_packages.map((entry) => [entry.name, entry.tarballPath]));
    const closure_specs: Array<[string, string[]]> = [
      ["core", ["@sheetwrite/wasm", "@sheetwrite/core"]],
      ["react", ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/react"]],
      ["vue", ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/vue"]],
      ["svelte", ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/svelte"]],
      ["core-xlsx", ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/xlsx"]],
      ["core-charts", ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/charts"]],
      [
        "core-formula-assist",
        ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/formula-assist"],
      ],
      ["core-queries", ["@sheetwrite/wasm", "@sheetwrite/core", "@sheetwrite/queries"]],
    ];
    const closures = await Promise.all(
      closure_specs.map(([name, names], index) =>
        measureClosure(name, names, tarballs, temporary_root, index),
      ),
    );
    const repeated_core = await measureClosure(
      "core",
      closure_specs[0]?.[1] ?? [],
      tarballs,
      temporary_root,
      closure_specs.length,
    );
    const core = closures[0];
    if (
      core === undefined ||
      core.packageCount !== repeated_core.packageCount ||
      core.logicalBytes !== repeated_core.logicalBytes ||
      JSON.stringify(core.packages) !== JSON.stringify(repeated_core.packages)
    ) {
      throw new Error("Repeated core clean-install closure measurement was not deterministic");
    }

    const bundler_evidence = await loadBundlerEvidence(reuse_bundlers, artifact_directory);
    const attribution_findings = buildAttributionFindings(bundler_evidence);
    const bundlers: SizeReport["bundlers"] = [];
    for (const evidence of bundler_evidence) {
      const assets = await Promise.all(evidence.assets.map(report_asset));
      assets.sort((left, right) => left.path.localeCompare(right.path));
      assertAttributionAssetsFresh(evidence, assets);
      bundlers.push({
        name: evidence.bundler,
        version: evidence.version,
        provenance: evidence.provenance,
        attribution: evidence.attribution,
        assets,
      });
    }
    bundlers.sort((left, right) => left.name.localeCompare(right.name));

    const metrics: Record<string, Metric> = {};
    for (const entry of packed_packages) addPackageSizeMetrics(metrics, entry.report);
    for (const closure of closures) {
      const prefix = `closure.${closure.name}`;
      add_metric(
        metrics,
        `${prefix}.packageCount`,
        closure.packageCount,
        "count",
        "install-closure",
        closure.name,
      );
      add_metric(
        metrics,
        `${prefix}.logicalBytes`,
        closure.logicalBytes,
        "bytes",
        "install-closure",
        closure.name,
      );
      for (const optional of OPTIONAL_PACKAGE_CLOSURES) {
        if (closure.name === optional.closure) continue;

        add_metric(
          metrics,
          `${prefix}.${optional.metric}`,
          closure.packages.filter((identity) => identity.startsWith(`${optional.packageName}@`))
            .length,
          "count",
          "optional-dependency-isolation",
          closure.name,
        );
      }
    }
    for (const bundler of bundlers) {
      const roles = [...new Set(bundler.assets.flatMap((asset) => asset.roles))].sort();
      for (const role of roles) {
        for (const kind of ["javascript", "css", "wasm"] as const) {
          const selected = bundler.assets.filter(
            (asset) => asset.kind === kind && asset.roles.includes(role),
          );
          if (selected.length === 0) continue;
          const prefix = `bundler.${bundler.name}.${metric_segment(role)}.${kind}`;
          add_metric(
            metrics,
            `${prefix}.rawBytes`,
            selected.reduce((sum, asset) => sum + asset.rawBytes, 0),
            "bytes",
            `browser-${kind}`,
            `${bundler.name}:${role}`,
          );
          add_metric(
            metrics,
            `${prefix}.gzipBytes`,
            selected.reduce((sum, asset) => sum + asset.gzipBytes, 0),
            "bytes",
            `browser-${kind}`,
            `${bundler.name}:${role}`,
          );
          add_metric(
            metrics,
            `${prefix}.brotliBytes`,
            selected.reduce((sum, asset) => sum + asset.brotliBytes, 0),
            "bytes",
            `browser-${kind}`,
            `${bundler.name}:${role}`,
          );
        }
      }
    }
    for (const entry of attribution_findings.firstPaint) {
      add_metric(
        metrics,
        `attribution.${entry.bundler}.coreFirstPaint.sheetwriteRawBytes`,
        entry.sheetwriteRawBytes,
        "bytes",
        "browser-module-attribution",
        `${entry.bundler}:@sheetwrite/core`,
      );
      add_metric(
        metrics,
        `attribution.${entry.bundler}.coreFirstPaint.rootBarrelRawBytes`,
        entry.rootBarrelRawBytes,
        "bytes",
        "browser-module-attribution",
        `${entry.bundler}:@sheetwrite/core`,
      );
    }
    for (const candidate of attribution_findings.subpaths) {
      for (const retained of candidate.retainedModules) {
        add_metric(
          metrics,
          `attribution.${retained.bundler}.${candidate.subpath}.rawBytes`,
          retained.rawBytes,
          "bytes",
          "browser-module-attribution",
          `${retained.bundler}:@sheetwrite/core/${candidate.subpath}`,
        );
        add_metric(
          metrics,
          `attribution.${retained.bundler}.${candidate.subpath}.brotliBytes`,
          retained.brotliBytes,
          "bytes",
          "browser-module-attribution",
          `${retained.bundler}:@sheetwrite/core/${candidate.subpath}`,
        );
      }
    }
    for (const stylesheet of await core_stylesheets()) {
      for (const [metric, value] of Object.entries(compressedSizes(stylesheet.bytes))) {
        add_metric(
          metrics,
          `css.${stylesheet.name}.${metric}`,
          value,
          "bytes",
          "browser-css",
          stylesheet.owner,
        );
      }
    }

    const engine_tarball = tarballs.get("@sheetwrite/wasm");
    if (engine_tarball === undefined) throw new Error("No packed @sheetwrite/wasm to measure");
    const engine = await packed_engine_report(engine_tarball, temporary_root);
    for (const entry of engine.modules) {
      add_metric(
        metrics,
        `engine.${entry.name}.brotliBytes`,
        entry.brotliBytes,
        "bytes",
        "engine-module",
        `@sheetwrite/wasm/${entry.path}`,
      );
    }
    add_metric(
      metrics,
      "engine.firstLoad.brotliBytes",
      engine.firstLoad.brotliBytes,
      "bytes",
      "engine-first-load",
      "@sheetwrite/wasm",
    );

    const node_version = (await runCommand(["node", "--version"])).trim().replace(/^v/, "");
    const npm_version = (await runCommand(["npm", "--version"])).trim();

    return {
      schemaVersion: SIZE_PROTOCOL_VERSION,
      protocolVersion: SIZE_PROTOCOL_VERSION,
      tool: { name: SIZE_TOOL_NAME, version: SIZE_TOOL_VERSION },
      meta: {
        commit: (await runCommand(["git", "rev-parse", "HEAD"])).trim(),
        dirty:
          (await runCommand(["git", "status", "--porcelain", "--untracked-files=no"])).trim()
            .length > 0,
        timestamp: new Date().toISOString(),
      },
      toolchain: {
        bun: Bun.version,
        next: bundlers.find((entry) => entry.name === "next")?.version ?? "missing",
        node: node_version,
        npm: npm_version,
        vite: bundlers.find((entry) => entry.name === "vite")?.version ?? "missing",
        webpack: bundlers.find((entry) => entry.name === "webpack")?.version ?? "missing",
      },
      metrics: Object.fromEntries(
        Object.entries(metrics).sort(([left], [right]) => left.localeCompare(right)),
      ),
      packages: packed_packages
        .map((entry) => entry.report)
        .sort((left, right) => left.name.localeCompare(right.name)),
      closures: closures.sort((left, right) => left.name.localeCompare(right.name)),
      bundlers,
      attributionFindings: attribution_findings,
      engine,
      reproduction: "bun run size:report",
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

export function formatTable(report: SizeReport): string {
  const rows = ["metric\tactual\tunit"];
  for (const [key, metric] of Object.entries(report.metrics)) {
    const [value, unit] = formatMetricDisplay(metric);
    rows.push(`${key}\t${value}\t${unit}`);
  }
  return rows.join("\n");
}

export function formatReleaseComparison(
  current: Record<string, Pick<Metric, "actual" | "unit">>,
  baseline: SizeReleaseSnapshot,
): string {
  const rows = [`metric\tcurrent\tunit\tchange vs v${baseline.version}\tchange %`];
  for (const [key, previous] of Object.entries(baseline.metrics)) {
    const metric = current[key];
    if (metric === undefined || metric.unit !== previous.unit) continue;
    const [value, unit] = formatMetricDisplay(metric);
    const [change, percentage] = formatMetricDelta(metric, previous);
    rows.push(`${key}\t${value}\t${unit}\t${change}\t${percentage}`);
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
      !isNonNegativeInteger(metadata.dist.fileCount) ||
      !isNonNegativeInteger(metadata.dist.unpackedSize)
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
export function validateSizeHistory(value: unknown): SizeHistory {
  if (typeof value !== "object" || value === null) throw new Error("Invalid size history");
  const candidate = value as Partial<SizeHistory>;
  if (candidate.schemaVersion !== 1 || !Array.isArray(candidate.releases)) {
    throw new Error("Invalid size history schema");
  }
  const versions = new Set<string>();
  for (const release of candidate.releases) {
    if (
      typeof release !== "object" ||
      release === null ||
      typeof release.version !== "string" ||
      typeof release.source !== "string" ||
      typeof release.metrics !== "object" ||
      release.metrics === null
    ) {
      throw new Error("Invalid size history release");
    }
    if (versions.has(release.version))
      throw new Error(`Duplicate size release: ${release.version}`);
    versions.add(release.version);
    for (const [key, metric] of Object.entries(release.metrics)) {
      if (
        typeof key !== "string" ||
        typeof metric !== "object" ||
        metric === null ||
        !Number.isFinite(metric.actual) ||
        (metric.unit !== "bytes" && metric.unit !== "count")
      ) {
        throw new Error(`Invalid size history metric: ${release.version}/${key}`);
      }
    }
  }
  return candidate as SizeHistory;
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

async function write_report(report: SizeReport): Promise<void> {
  await rm(join(import.meta.dir, "size-report-failure.json"), { force: true });
  await writeFile(report_path, `${JSON.stringify(report, null, 2)}\n`);
  await runCommand(["bun", "fmt", report_path]);
}

async function write_failure(error: unknown): Promise<void> {
  const message = error instanceof Error ? error.message : String(error);
  await writeFile(
    join(import.meta.dir, "size-report-failure.json"),
    `${JSON.stringify(
      {
        schemaVersion: SIZE_PROTOCOL_VERSION,
        tool: { name: SIZE_TOOL_NAME, version: SIZE_TOOL_VERSION },
        error: message,
        reproduction: "bun run size:report",
      },
      null,
      2,
    )}\n`,
  );
}

async function cli(): Promise<void> {
  const mode = process.argv[2] ?? "report";
  const reuse_bundlers = process.argv.includes("--reuse-bundlers");
  try {
    const artifact_directory = optionValue(process.argv, "--artifacts");
    if (mode !== "report" && mode !== "record") {
      throw new Error(`Unknown size-report mode: ${mode}`);
    }
    const history = await read_size_history();
    if (mode === "record") {
      const version = optionValue(process.argv, "--version");
      if (version === undefined) throw new Error("record mode requires --version");
      if (history.releases.some((release) => release.version === version)) {
        console.log(
          `Published v${version} is already present in ${relative(repositoryRoot, history_path)}`,
        );
        return;
      }
      const release = await capturePublishedRelease(version);
      await record_release(history, release);
      console.log(`Recorded published v${version} in ${relative(repositoryRoot, history_path)}`);
      return;
    }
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
    const report = await build_size_report(reuse_bundlers, artifact_directory);
    await write_report(report);
    console.log(formatTable(report));
    const baseline = history.releases.at(-1);
    if (baseline !== undefined) {
      console.log(
        `\nCurrent workspace vs latest published release:\n${formatReleaseComparison(report.metrics, baseline)}`,
      );
    }
    process.stdout.write(`\nEngine modules (Brotli):\n${formatEngineTable(report.engine)}\n`);
    console.log(`JSON report: ${relative(repositoryRoot, report_path)}`);
    if (artifact_directory !== undefined) {
      console.log(
        `Artifact manifest SHA-512: ${await readReleaseManifestDigest(artifact_directory)}`,
      );
    }
    const over_budget = engineBudgetFailures(report.engine);
    if (over_budget.length > 0) throw new Error(over_budget.join("\n"));
  } catch (error) {
    await write_failure(error);
    throw error;
  }
}

if (import.meta.main) await cli();
