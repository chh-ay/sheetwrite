import { existsSync, readFileSync } from "node:fs";
import { cpus, release } from "node:os";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { DEFAULT_SEED } from "./dataset.js";
import {
  checkEvidence,
  dict,
  evidenceError,
  GIT_SHA,
  NON_NEGATIVE,
  number,
  object,
  refine,
  SHA256,
  text,
} from "./evidence-schema.js";
import { sha256 } from "./harness.js";
import { RENDER_PROTOCOL_VERSION } from "./render-protocol.js";
import type { Stat } from "./stats.js";
import { summarize } from "./stats.js";

export const PERFORMANCE_GATE_PROTOCOL_VERSION = 1 as const;
/** Data v2 uses full GC and a fresh document between ingest samples. */
export const DATA_GATE_PROTOCOL_VERSION = 2 as const;
export type BenchmarkMode = "full" | "smoke";

export const MATRIX_IDS = {
  // v2: every timed data sample runs after a forced full GC, so v1 numbers are
  // a different sampling method and must never be compared with v2 numbers.
  data: {
    full: "data-full-v2",
    smoke: "data-smoke-v2",
  },
  paged: {
    full: "paged-full-v1",
    smoke: "paged-smoke-v1",
  },
  range: {
    full: "range-full-v1",
    smoke: "range-smoke-v1",
  },
  formula: {
    full: "formula-full-v1",
    smoke: "formula-smoke-v1",
  },
  render: {
    full: "render-full-v1",
    smoke: "render-smoke-v1",
  },
} as const;

export interface GateIdentity<
  ProtocolVersion extends
    | typeof PERFORMANCE_GATE_PROTOCOL_VERSION
    | typeof DATA_GATE_PROTOCOL_VERSION = typeof PERFORMANCE_GATE_PROTOCOL_VERSION,
> {
  readonly protocolVersion: ProtocolVersion;
  readonly mode: BenchmarkMode;
  readonly matrixId: string;
}

export interface MatrixValidation {
  readonly expectedKeys: readonly string[];
  readonly observedKeys: readonly string[];
  readonly missingKeys: readonly string[];
  readonly duplicateKeys: readonly string[];
  readonly unexpectedKeys: readonly string[];
}

function sorted(values: Iterable<string>): string[] {
  return [...values].sort((left, right) => left.localeCompare(right));
}

/** Validate an exact result matrix. Every diagnostic contains the canonical key. */
export function validateExactMatrix(
  family: string,
  expected: readonly string[],
  observed: readonly string[],
): MatrixValidation {
  const expected_keys = sorted(expected);
  const observed_keys = sorted(observed);
  const expected_set = new Set(expected_keys);
  if (expected_set.size !== expected_keys.length) {
    throw new Error(`${family} expected matrix contains duplicate keys`);
  }

  const counts = new Map<string, number>();
  for (const key of observed_keys) counts.set(key, (counts.get(key) ?? 0) + 1);
  const missing_keys = expected_keys.filter((key) => !counts.has(key));
  const duplicate_keys = sorted([...counts].filter(([, count]) => count > 1).map(([key]) => key));
  const unexpected_keys = sorted([...counts.keys()].filter((key) => !expected_set.has(key)));
  const diagnostics = [
    ...missing_keys.map((key) => `missing ${key}`),
    ...duplicate_keys.map((key) => `duplicate ${key}`),
    ...unexpected_keys.map((key) => `unexpected ${key}`),
  ];
  if (diagnostics.length > 0) {
    throw new Error(`${family} matrix is not exact: ${diagnostics.join("; ")}`);
  }
  return {
    expectedKeys: expected_keys,
    observedKeys: observed_keys,
    missingKeys: missing_keys,
    duplicateKeys: duplicate_keys,
    unexpectedKeys: unexpected_keys,
  };
}

export function assertFiniteNonNegative(value: number, path: string): void {
  if (!Number.isFinite(value) || value < 0) {
    throw new Error(`${path} must be finite and non-negative`);
  }
}

/** The fields of a persisted `Stat` summary; `validateRawStat` proves it derives from its samples. */
export const STAT_FIELDS = {
  median: NON_NEGATIVE,
  p95: NON_NEGATIVE,
  mean: NON_NEGATIVE,
  stddev: NON_NEGATIVE,
  min: NON_NEGATIVE,
  max: NON_NEGATIVE,
  iters: number({ min: 1, integer: true }),
};
export const STAT_SHAPE = object(STAT_FIELDS);

export function validateStat(stat: Stat, path: string): void {
  for (const field of ["median", "p95", "mean", "stddev", "min", "max"] as const) {
    assertFiniteNonNegative(stat[field], `${path}.${field}`);
  }
  if (!Number.isInteger(stat.iters) || stat.iters <= 0) {
    throw new Error(`${path}.iters must prove a non-empty sample`);
  }
  if (
    stat.min > stat.median ||
    stat.median > stat.p95 ||
    stat.p95 > stat.max ||
    stat.mean < stat.min ||
    stat.mean > stat.max
  ) {
    throw new Error(`${path} contains an impossible finite summary`);
  }
}

/** Require raw evidence and prove its persisted summary is derived, not trusted. */
export function validateRawStat(samples: readonly number[], stat: Stat, path: string): void {
  if (samples.length === 0) throw new Error(`${path} has an empty sample`);
  for (const [index, sample] of samples.entries()) {
    assertFiniteNonNegative(sample, `${path}.samples[${index}]`);
  }
  validateStat(stat, `${path}.stat`);
  const actual = summarize(samples);
  for (const field of ["median", "p95", "mean", "stddev", "min", "max", "iters"] as const) {
    const observed = stat[field];
    if (observed !== actual[field]) {
      throw new Error(
        `${path}.stat.${field} does not match raw samples: expected ${actual[field]}, observed ${observed}`,
      );
    }
  }
}

export interface HarnessFingerprint {
  readonly digest: string;
  readonly protocol: string;
  readonly matrix: string;
  readonly dataset: string;
  readonly sampling: string;
  readonly schema: string;
  readonly sources: Readonly<Record<string, string>>;
}

export interface ControlledRunnerFingerprint {
  readonly os: string;
  readonly arch: string;
  readonly cpu: string;
  readonly bun: string;
  readonly node: string;
  readonly browser: string;
  readonly powerMode: string;
  readonly concurrency: number;
}

const REPOSITORY_ROOT = resolve(fileURLToPath(new URL("../..", import.meta.url)));

export const HARNESS_SOURCE_FILES = [
  "bench/package.json",
  "bench/src/dataset.ts",
  "bench/src/dom-setup.ts",
  "bench/src/handsontable-runtime.ts",
  "bench/src/render-bench.html",
  "bench/src/render-bench.ts",
  "bench/src/render-driver.ts",
  "bench/src/render-gate.ts",
  "bench/src/render-protocol.ts",
  "bench/src/render-scenarios.ts",
  "bench/src/stats.ts",
  "bun.lock",
] as const;

function dependency_fingerprint(value: unknown, field: string): Record<string, string> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new TypeError(`bench/package.json ${field} must be an object`);
  }
  return Object.fromEntries(
    Object.entries(value)
      .map(([name, version]) => {
        if (typeof version !== "string") {
          throw new TypeError(`bench/package.json ${field}.${name} must be a string`);
        }
        return [name, version] as const;
      })
      .sort(([left], [right]) => left.localeCompare(right)),
  );
}

export function fingerprintRenderHarnessManifest(manifest: unknown): string {
  if (manifest === null || typeof manifest !== "object" || Array.isArray(manifest)) {
    throw new TypeError("bench/package.json must be an object");
  }
  const package_manifest = manifest as {
    readonly scripts?: Readonly<Record<string, unknown>>;
    readonly dependencies?: unknown;
    readonly devDependencies?: unknown;
  };
  const prepare = package_manifest.scripts?.["bench:render:prepare"];
  if (typeof prepare !== "string") {
    throw new TypeError("bench/package.json scripts.bench:render:prepare must be a string");
  }
  return sha256(
    JSON.stringify({
      scripts: { "bench:render:prepare": prepare },
      dependencies: dependency_fingerprint(package_manifest.dependencies, "dependencies"),
      devDependencies: dependency_fingerprint(package_manifest.devDependencies, "devDependencies"),
    }),
  );
}

export function computeHarnessFingerprint(
  matrix: string,
  sampling: string,
  root = REPOSITORY_ROOT,
): HarnessFingerprint {
  const sources: Record<string, string> = {};
  for (const relative_path of HARNESS_SOURCE_FILES) {
    const bytes = readFileSync(resolve(root, relative_path));
    sources[relative_path] =
      relative_path === "bench/package.json"
        ? fingerprintRenderHarnessManifest(JSON.parse(bytes.toString("utf8")) as unknown)
        : sha256(bytes);
  }
  const protocol = `performance=${PERFORMANCE_GATE_PROTOCOL_VERSION};render=${RENDER_PROTOCOL_VERSION}`;
  const dataset = `seed=0x${DEFAULT_SEED.toString(16)};schema=id,date,customer,city,amount`;
  const schema = "typed-render-artifact-v1;controlled-baseline-v2";
  const payload = JSON.stringify({ protocol, matrix, dataset, sampling, schema, sources });
  return { digest: sha256(payload), protocol, matrix, dataset, sampling, schema, sources };
}

export function currentRunnerFingerprint(
  browser: string,
  powerMode: string,
  concurrency: number,
): ControlledRunnerFingerprint {
  if (powerMode.trim().length === 0) throw new Error("controlled runner power mode is required");
  if (!Number.isInteger(concurrency) || concurrency <= 0) {
    throw new Error("controlled runner concurrency must be a positive integer");
  }
  return {
    os: `${process.platform} ${release()}`,
    arch: process.arch,
    cpu: cpus()[0]?.model ?? "unknown",
    bun: Bun.version,
    node: process.versions.node,
    browser,
    powerMode,
    concurrency,
  };
}

function flatten_fingerprint(value: unknown, path: string, output: Record<string, unknown>): void {
  if (value !== null && typeof value === "object" && !Array.isArray(value)) {
    for (const [key, nested] of Object.entries(value)) {
      flatten_fingerprint(nested, `${path}.${key}`, output);
    }
    return;
  }
  output[path] = value;
}

export function fingerprintMismatches<T extends object>(
  expected: T,
  observed: T,
  prefix: string,
): string[] {
  const left: Record<string, unknown> = {};
  const right: Record<string, unknown> = {};
  flatten_fingerprint(expected, prefix, left);
  flatten_fingerprint(observed, prefix, right);
  const keys = new Set([...Object.keys(left), ...Object.keys(right)]);
  return sorted(
    [...keys]
      .filter((key) => JSON.stringify(left[key]) !== JSON.stringify(right[key]))
      .map(
        (key) =>
          `${key}: expected ${JSON.stringify(left[key])}, observed ${JSON.stringify(right[key])}`,
      ),
  );
}

/**
 * The full engine's package before 0.8.0, when the engine shipped as two packages. Older captures
 * and baselines file its files under `packages/formulas/`.
 */
export const LEGACY_FULL_ENGINE_PACKAGE = "formulas";
export type BenchmarkEnginePackage = "wasm" | typeof LEGACY_FULL_ENGINE_PACKAGE;

/**
 * The release whose engine `SHEETWRITE_BENCH_ENGINE_ROOT` holds when a capture
 * measures an older release's engine under the current harness. Unset, the
 * root is only another engine checkout, such as a side of the paired gate.
 */
export const BASELINE_VERSION_VARIABLE = "SHEETWRITE_BENCH_BASELINE_VERSION";

/**
 * The release a capture of this checkout is published as, when its packages do
 * not carry that version yet: a release measured on the branch head before its
 * version commit, which bumps only package versions. Unset, a capture is
 * published as the version of `packages/core`.
 */
export const RELEASE_OVERRIDE_VARIABLE = "SHEETWRITE_BENCH_RELEASE";

/** The release a capture is published as, and the core version at the measured commit. */
export interface CaptureRelease {
  readonly release: string;
  readonly coreVersion: string;
}

/** Reads `packages/core`'s version under `root` and applies {@link RELEASE_OVERRIDE_VARIABLE}. */
export function captureRelease(root: string = REPOSITORY_ROOT): CaptureRelease {
  const manifest: unknown = JSON.parse(
    readFileSync(resolve(root, "packages/core/package.json"), "utf8"),
  );
  const core_version =
    typeof manifest === "object" && manifest !== null && "version" in manifest
      ? String(manifest.version)
      : "";
  if (!RELEASE_VERSION.test(core_version)) {
    throw new Error(`Cannot read the core version under ${root}`);
  }
  const override = process.env[RELEASE_OVERRIDE_VARIABLE];
  if (override !== undefined && !RELEASE_VERSION.test(override)) {
    throw new Error(`${RELEASE_OVERRIDE_VARIABLE} must be a release version, not ${override}`);
  }
  return { release: override ?? core_version, coreVersion: core_version };
}

/**
 * Checks the release that capture receipts name against the release their
 * capture metadata publishes. A receipt whose core version differs from that
 * release is accepted only when the metadata's `releaseOverride` states the same
 * release and core version. Receipts written before receipts named a release
 * carry neither field and are not checked. Returns the problem, if any.
 */
export function captureReleaseProblem(
  published: string,
  releaseOverride: unknown,
  receipts: readonly unknown[],
): string | undefined {
  const override =
    typeof releaseOverride === "object" && releaseOverride !== null
      ? (releaseOverride as Record<string, unknown>)
      : undefined;
  if (releaseOverride !== undefined && override?.release !== published) {
    return `releaseOverride must name the published release ${published}`;
  }
  for (const receipt of receipts) {
    const metadata =
      typeof receipt === "object" && receipt !== null && "metadata" in receipt
        ? (receipt.metadata as Record<string, unknown> | undefined)
        : undefined;
    const { release, coreVersion: core_version } = metadata ?? {};
    if (release === undefined && core_version === undefined) continue;
    if (release !== published) {
      return `a capture receipt names release ${String(release)}, not ${published}`;
    }
    if (core_version !== published && override?.coreVersion !== core_version) {
      return `a capture receipt measured core ${String(core_version)} as ${published} without a releaseOverride`;
    }
  }
  return undefined;
}

/** The frozen harness remains current; only these engine files come from the baseline release. */
export interface EngineBaselineContext {
  /** `<release> engine (WASM) under <major.minor> core and harness`. */
  label: string;
  engineCommit: string;
  harnessCommit: string;
  engineFiles: Record<string, string>;
  currentWasmFiles: Record<string, string>;
}

const ENGINE_RUNTIME_FILES = [
  "loader-node.mjs",
  "loader-state.mjs",
  "pkg/sheetwrite_wasm.js",
  "pkg/sheetwrite_wasm_factory.js",
  "pkg/sheetwrite_wasm_bg.wasm",
] as const;
/** The family loader of an engine split into a primary module and families, from 0.8.0. */
const SPLIT_ENGINE_RUNTIME_FILES = ["families.mjs", "pkg/sheetwrite_families.js"] as const;
/** The one engine binary of this checkout, the counterpart of either older engine package. */
const CURRENT_ENGINE_WASM = "packages/wasm/pkg/sheetwrite_wasm_bg.wasm";
const BASELINE_LABEL = /^(\d+\.\d+\.\d+) engine \(WASM\) under (\d+\.\d+) core and harness$/u;
const RELEASE_VERSION = /^(\d+)\.(\d+)\.\d+$/u;

/** The baseline engine release and the harness release line a context label names. */
export function parseEngineBaselineLabel(
  label: string,
): { engineVersion: string; harnessVersion: string } | undefined {
  const match = BASELINE_LABEL.exec(label);
  if (match?.[1] === undefined || match[2] === undefined) return undefined;
  return { engineVersion: match[1], harnessVersion: match[2] };
}

export const ENGINE_BASELINE_CONTEXT_SHAPE = object({
  label: refine(
    text(),
    (label) => parseEngineBaselineLabel(label as string) !== undefined,
    "must read `<release> engine (WASM) under <major.minor> core and harness`",
  ),
  engineCommit: GIT_SHA,
  harnessCommit: GIT_SHA,
  engineFiles: dict(SHA256),
  currentWasmFiles: dict(SHA256),
});

/** Checks a baseline engine context, read from `field` of `file` (empty when it is the file). */
export function validateEngineBaselineContext(
  context: unknown,
  harnessCommit: string,
  packages: readonly BenchmarkEnginePackage[],
  file = "baseline engine context",
  field = "",
): asserts context is EngineBaselineContext {
  checkEvidence<EngineBaselineContext>(ENGINE_BASELINE_CONTEXT_SHAPE, context, file, field);
  const at = (key: string): string => (field === "" ? key : `${field}.${key}`);
  if (context.harnessCommit !== harnessCommit) {
    throw evidenceError(file, at("harnessCommit"), `must be the harness commit ${harnessCommit}`);
  }
  const split = packages.some((name) => `packages/${name}/families.mjs` in context.engineFiles);
  const runtime_paths = packages.flatMap((name) =>
    engine_runtime_files(split).map((path) => `packages/${name}/${path}`),
  );
  const wasm_paths = packages.map((name) => `packages/${name}/pkg/sheetwrite_wasm_bg.wasm`);
  validateExactMatrix(
    `${file}: ${at("engineFiles")}`,
    runtime_paths,
    Object.keys(context.engineFiles),
  );
  validateExactMatrix(
    `${file}: ${at("currentWasmFiles")}`,
    wasm_paths,
    Object.keys(context.currentWasmFiles),
  );
  for (const path of wasm_paths) {
    if (context.engineFiles[path] === context.currentWasmFiles[path]) {
      throw evidenceError(
        file,
        at(`engineFiles.${path}`),
        "is the current WASM, not the baseline's",
      );
    }
  }
}

function engine_runtime_files(split: boolean): readonly string[] {
  return split ? [...ENGINE_RUNTIME_FILES, ...SPLIT_ENGINE_RUNTIME_FILES] : ENGINE_RUNTIME_FILES;
}

export function captureEngineBaselineContext(
  harnessCommit: string,
  packages: readonly BenchmarkEnginePackage[],
): EngineBaselineContext | undefined {
  const root = process.env.SHEETWRITE_BENCH_ENGINE_ROOT;
  const baseline_version = process.env[BASELINE_VERSION_VARIABLE];
  // The paired gate also points the root at this checkout; that side is the candidate, not a baseline.
  if (root === undefined || resolve(root) === REPOSITORY_ROOT || baseline_version === undefined) {
    return undefined;
  }
  const version_of = (checkout: string, name: string): unknown => {
    const manifest: unknown = JSON.parse(
      readFileSync(resolve(checkout, `packages/${name}/package.json`), "utf8"),
    );
    return typeof manifest === "object" && manifest !== null && "version" in manifest
      ? manifest.version
      : undefined;
  };
  if (packages.some((name) => version_of(root, name) !== baseline_version)) {
    throw new Error(`Baseline engine packages are not version ${baseline_version}`);
  }
  const harness_release = RELEASE_VERSION.exec(captureRelease().release);
  if (harness_release === null) throw new Error("Cannot read the harness release version");

  const ref = process.env.SHEETWRITE_BENCH_ENGINE_REF ?? "HEAD";
  const commit = Bun.spawnSync(["git", "rev-parse", "--verify", `${ref}^{commit}`], {
    cwd: root,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (commit.exitCode !== 0) throw new Error("Cannot identify baseline engine commit");
  const engine_commit = commit.stdout.toString().trim();
  // A bench-only patch may change HEAD, but must not change the claimed engine code.
  const engine_diff = Bun.spawnSync(
    ["git", "diff", "--exit-code", engine_commit, "--", "packages"],
    {
      cwd: root,
      stdout: "pipe",
      stderr: "pipe",
    },
  );
  if (engine_diff.exitCode !== 0)
    throw new Error("Baseline packages differ from the claimed engine ref");
  const split = existsSync(resolve(root, "packages/wasm/families.mjs"));
  const context: EngineBaselineContext = {
    label: `${baseline_version} engine (WASM) under ${harness_release[1]}.${harness_release[2]} core and harness`,
    engineCommit: engine_commit,
    harnessCommit,
    engineFiles: Object.fromEntries(
      packages.flatMap((name) =>
        engine_runtime_files(split).map((path) => {
          const key = `packages/${name}/${path}`;
          return [key, sha256(readFileSync(resolve(root, key)))];
        }),
      ),
    ),
    // An older baseline's full engine has its counterpart in this checkout's one engine.
    currentWasmFiles: Object.fromEntries(
      packages.map((name) => [
        `packages/${name}/pkg/sheetwrite_wasm_bg.wasm`,
        sha256(readFileSync(resolve(REPOSITORY_ROOT, CURRENT_ENGINE_WASM))),
      ]),
    ),
  };
  validateEngineBaselineContext(context, harnessCommit, packages);
  return context;
}
