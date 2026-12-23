import { readFileSync } from "node:fs";
import { cpus, release } from "node:os";

import {
  boolean,
  checkEvidence,
  COUNT,
  dict,
  either,
  evidenceError,
  GIT_SHA,
  ISO_TIMESTAMP,
  list,
  literal,
  NON_NEGATIVE,
  number,
  object,
  oneOf,
  optional,
  SHA256,
  type Shape,
  text,
  variant,
} from "./evidence-schema.js";
import {
  ENGINE_GLUE_PATH,
  ENGINE_PACKAGE,
  type FormulaMatrixScenario,
  RESIDENT_FAMILY_FILES,
  WASM_PATH,
} from "./formula-engine.js";
import { expectedFormulaOutput } from "./formula-fixtures.js";
import {
  type BenchmarkEnginePackage,
  type BenchmarkMode,
  type EngineBaselineContext,
  captureEngineBaselineContext,
  ENGINE_BASELINE_CONTEXT_SHAPE,
  LEGACY_FULL_ENGINE_PACKAGE,
  MATRIX_IDS,
  PERFORMANCE_GATE_PROTOCOL_VERSION,
  STAT_SHAPE,
  validateEngineBaselineContext,
  type GateIdentity,
  validateExactMatrix,
  validateRawStat,
} from "./gate-protocol.js";
import { sha256 } from "./harness.js";
import type { Stat } from "./stats.js";

export const FORMULA_SUPPORT_SOURCE_FILES = [
  "bench/src/formula-artifact.ts",
  "bench/src/formula-engine.ts",
  "bench/src/formula-fixtures.ts",
] as const;

/** Evidence files that recorded the harness before these files existed leave their hashes out. */
const LATER_SOURCE_FILE_GROUPS: readonly (readonly string[])[] = [
  FORMULA_SUPPORT_SOURCE_FILES,
  ["bench/src/evidence-schema.ts"],
];

const HARNESS_SOURCE_URLS = {
  "bench/package.json": new URL("../package.json", import.meta.url),
  "bench/src/formula-bench.ts": new URL("./formula-bench.ts", import.meta.url),
  "bench/src/formula-artifact.ts": new URL("./formula-artifact.ts", import.meta.url),
  "bench/src/formula-engine.ts": new URL("./formula-engine.ts", import.meta.url),
  "bench/src/formula-fixtures.ts": new URL("./formula-fixtures.ts", import.meta.url),
  "bench/src/formula-dataset.ts": new URL("./formula-dataset.ts", import.meta.url),
  "bench/src/evidence-schema.ts": new URL("./evidence-schema.ts", import.meta.url),
  "bench/src/gate-protocol.ts": new URL("./gate-protocol.ts", import.meta.url),
  "bench/src/protocol-meta.ts": new URL("./protocol-meta.ts", import.meta.url),
  "bench/src/stats.ts": new URL("./stats.ts", import.meta.url),
  "bun.lock": new URL("../../bun.lock", import.meta.url),
} as const;
const ENGINE_SOURCE_FILENAMES = ["sheetwrite_wasm.js", "sheetwrite_wasm_bg.wasm"] as const;
/** A resident capture of an engine split into families also hashes each family it loaded. */
const FAMILY_SOURCE_FILE = /^packages\/wasm\/pkg\/families\/[a-zA-Z]+\.wasm$/u;

/** The provenance keys of a capture that measured the engine in `packages/<engine_package>`. */
function formula_source_files(
  engine_package: BenchmarkEnginePackage,
  family_files: readonly string[],
): string[] {
  return [
    ...Object.keys(HARNESS_SOURCE_URLS),
    ...ENGINE_SOURCE_FILENAMES.map((filename) => `packages/${engine_package}/pkg/${filename}`),
    ...family_files,
  ].sort();
}

/**
 * The engine package named by a capture's provenance keys, after checking the
 * keys are exactly that package's set. Older captures, such as the committed
 * full-engine results, file the full engine's hashes under `packages/wasm/`
 * keys too, so a `wasm` key set names where the hashes are, and the hashes
 * name the binary.
 */
function formula_source_engine_package(
  files: Readonly<Record<string, string>>,
  file: string,
): BenchmarkEnginePackage {
  const engine_package =
    `packages/${LEGACY_FULL_ENGINE_PACKAGE}/pkg/sheetwrite_wasm_bg.wasm` in files
      ? LEGACY_FULL_ENGINE_PACKAGE
      : "wasm";
  const expected = formula_source_files(
    engine_package,
    Object.keys(files).filter((path) => FAMILY_SOURCE_FILE.test(path)),
  );
  const unrecorded = LATER_SOURCE_FILE_GROUPS.filter((group) =>
    group.every((path) => !(path in files)),
  ).flat();
  const recorded_keys = expected.filter((path) => !unrecorded.includes(path));
  const actual = Object.keys(files).sort();
  if (
    actual.length !== recorded_keys.length ||
    actual.some((key, index) => key !== recorded_keys[index])
  ) {
    throw evidenceError(file, "source.files", `must contain exactly ${recorded_keys.join(", ")}`);
  }
  return engine_package;
}

export const FORMULA_BENCHMARK_SCHEMA_VERSION = 2 as const;
/** The provenance keys this process records, for the engine it loads. */
export function formulaWorkloadKey(workload: Pick<FormulaWorkloadResult, "id" | "size">): string {
  return `workload=${workload.id};size=${workload.size}`;
}

export const FORMULA_SOURCE_FILES = formula_source_files(
  ENGINE_PACKAGE,
  Object.keys(RESIDENT_FAMILY_FILES),
);
export const FORMULA_ARTIFACT_MAX_BYTES = 2 * 1024 * 1024;
export const DEFAULT_SAMPLES = 5;
export const SMOKE_SAMPLES = 2;
export const FORMULA_PROTOCOL = "formula-benchmark-v2";
const FORMULA_BASELINE_FILE = "bench/results/formula-results.json";
const FORMULA_CAPTURE = "formula capture";
const RUNNER_GC_POLICY = "Bun.gc(true) before every measured sample";
const ALLOCATION_FIELDS = ["retainedBytes", "peakTransientBytes", "transientAllocations"] as const;
const MIB = 1024 * 1024;
const TIMING_REGRESSION_RATIO = 1.25;
const TIMING_REGRESSION_FLOOR_MS = 0.1;
export const PRELIMINARY_BLOCKER =
  "preliminary capture has no schema-v2 baseline with attributed per-workload allocation samples";
export const OUTPUT_CAPTURE_BLOCKER =
  "capture written outside the tracked results file has no baseline comparison";
/**
 * A gated capture reads the tracked baseline. A rebaseline capture is a new baseline whose gate is
 * a passed paired A/A run of formula-gate.ts on its own engine, named by its report. The other
 * kinds record a blocked gate instead.
 */
export type FormulaCaptureKind = "gated" | "rebaseline" | "preliminary" | "output";
export const FORMULA_GATE_TOLERANCE =
  "exact matrix/output/provenance; raw summaries derived; timing median/p95 <= max(baseline*1.25, baseline+0.1ms); no attributed allocation or aggregate WASM regression";
export const TIMING_METHOD =
  "one complete untimed warmup fixture, then monotonic wall time for each fresh fixture after forced GC";
export const ALLOCATION_METHOD =
  "post-run store-owned allocated bytes plus evaluator peak transient matrix bytes and matrix allocation count for each timed fixture";
export const CORRECTNESS_METHOD =
  "every warmup and measured fixture is checked against the workload's exact expected output before its sample is accepted";

export type FormulaOutput = number | string;

export interface FormulaAllocationSample {
  retainedBytes: number;
  peakTransientBytes: number;
  transientAllocations: number;
}

export interface FormulaAllocationStat {
  retainedBytes: Stat;
  peakTransientBytes: Stat;
  transientAllocations: Stat;
}

export interface FormulaWorkloadResult {
  id: string;
  size: number;
  samplesMs: number[];
  stat: Stat;
  allocationSamples?: FormulaAllocationSample[];
  allocationStat?: FormulaAllocationStat;
  output?: FormulaOutput;
}

export interface FormulaBlockedWorkload {
  id: string;
  size: number;
  status: "blocked";
  owner: "FormulaArraysWT";
  reason: string;
}

export interface FormulaMemoryResult {
  formulas: number;
  wasmDeltaBytes: number;
}

export interface FormulaRunnerProvenance {
  command: string[];
  bun: string;
  node: string;
  platform: string;
  kernel: string;
  arch: string;
  cpu: string;
  concurrency: 1;
  gc: typeof RUNNER_GC_POLICY;
}

export interface FormulaSourceProvenance {
  protocol: typeof FORMULA_PROTOCOL;
  commit: string;
  files: Record<string, string>;
  digest: string;
  baselineContext?: EngineBaselineContext;
}

export interface PassedRegressionGate {
  status: "passed";
  baselineCommit: string;
  baselineSourceDigest: string;
  /** A rebaseline names its paired A/A gate report, relative to `bench/`, and its bytes' SHA-256. */
  pairedGateReport?: string;
  pairedGateSha256?: string;
}

export interface BlockedRegressionGate {
  status: "blocked";
  blocker: string;
}

export interface FormulaBenchmarkResult extends GateIdentity {
  schemaVersion?: typeof FORMULA_BENCHMARK_SCHEMA_VERSION;
  meta: {
    bun: string;
    platform: string;
    arch: string;
    commit: string;
    dirty: boolean;
    timestamp: string;
  };
  runner?: FormulaRunnerProvenance;
  source?: FormulaSourceProvenance;
  methodology?: {
    warmupSamples: 1;
    measuredSamples: number;
    timing: string;
    allocation: string;
    correctness: string;
  };
  workloads: FormulaWorkloadResult[];
  blockedWorkloads?: FormulaBlockedWorkload[];
  memory: FormulaMemoryResult[];
  gates: {
    passed: boolean;
    tolerance: string;
    regression?: PassedRegressionGate | BlockedRegressionGate;
  };
}

export type CompleteFormulaWorkloadResult = Omit<
  FormulaWorkloadResult,
  "allocationSamples" | "allocationStat" | "output"
> & {
  allocationSamples: FormulaAllocationSample[];
  allocationStat: FormulaAllocationStat;
  output: FormulaOutput;
};

export type CompleteFormulaBenchmarkResult = Omit<
  FormulaBenchmarkResult,
  "schemaVersion" | "runner" | "source" | "methodology" | "workloads" | "blockedWorkloads" | "gates"
> & {
  schemaVersion: typeof FORMULA_BENCHMARK_SCHEMA_VERSION;
  runner: FormulaRunnerProvenance;
  source: FormulaSourceProvenance;
  methodology: NonNullable<FormulaBenchmarkResult["methodology"]>;
  workloads: CompleteFormulaWorkloadResult[];
  blockedWorkloads: FormulaBlockedWorkload[];
  gates: Omit<FormulaBenchmarkResult["gates"], "regression"> & {
    regression: PassedRegressionGate | BlockedRegressionGate;
  };
};

export function outputsEqual(actual: FormulaOutput, expected: FormulaOutput): boolean {
  if (typeof actual !== typeof expected) return false;
  if (typeof actual === "string" || typeof expected === "string") return actual === expected;
  if (!Number.isFinite(actual) || !Number.isFinite(expected)) return false;
  const tolerance = 1e-9 * Math.max(1, Math.abs(expected));
  return Math.abs(actual - expected) <= tolerance;
}

export function formulaSourceDigest(
  commit: string,
  files: Readonly<Record<string, string>>,
  baselineContext?: EngineBaselineContext,
): string {
  return sha256(
    JSON.stringify({
      protocol: FORMULA_PROTOCOL,
      commit,
      files,
      ...(baselineContext === undefined ? {} : { baselineContext }),
    }),
  );
}

export function currentFormulaSourceProvenance(commit: string): FormulaSourceProvenance {
  const urls: Readonly<Record<string, URL>> = {
    ...HARNESS_SOURCE_URLS,
    [`packages/${ENGINE_PACKAGE}/pkg/sheetwrite_wasm.js`]: ENGINE_GLUE_PATH,
    [`packages/${ENGINE_PACKAGE}/pkg/sheetwrite_wasm_bg.wasm`]: WASM_PATH,
    ...RESIDENT_FAMILY_FILES,
  };
  const files: Record<string, string> = {};
  for (const path of FORMULA_SOURCE_FILES) {
    const url = urls[path];
    if (url === undefined) throw new Error(`formula source ${path} has no file`);
    files[path] = sha256(readFileSync(url));
  }
  const baseline_context = captureEngineBaselineContext(commit, [ENGINE_PACKAGE]);
  return {
    protocol: FORMULA_PROTOCOL,
    commit,
    files,
    ...(baseline_context === undefined ? {} : { baselineContext: baseline_context }),
    digest: formulaSourceDigest(commit, files, baseline_context),
  };
}

function runner_command(mode: BenchmarkMode, capture: FormulaCaptureKind, path?: string): string[] {
  return [
    "bun",
    "run",
    "src/formula-bench.ts",
    ...(mode === "smoke" ? ["--smoke"] : []),
    ...(capture === "preliminary" ? ["--preliminary"] : []),
    ...(capture === "output" && path !== undefined ? ["--output", path] : []),
    ...(capture === "rebaseline" && path !== undefined ? ["--rebaseline", path] : []),
  ];
}

/**
 * An output capture records the path it was written to, and a rebaseline the gate report it read,
 * so validation checks their shape.
 */
function runner_command_matches(
  mode: BenchmarkMode,
  capture: FormulaCaptureKind,
  command: readonly string[],
): boolean {
  if (capture !== "output" && capture !== "rebaseline") {
    return JSON.stringify(command) === JSON.stringify(runner_command(mode, capture));
  }
  const path = command.at(-1) ?? "";
  return (
    path.length > 0 &&
    JSON.stringify(command) === JSON.stringify(runner_command(mode, capture, path))
  );
}

export function currentRunnerProvenance(
  mode: BenchmarkMode,
  capture: FormulaCaptureKind,
  outputPath?: string,
): FormulaRunnerProvenance {
  return {
    command: runner_command(mode, capture, outputPath),
    bun: Bun.version,
    node: process.versions.node,
    platform: process.platform,
    kernel: release(),
    arch: process.arch,
    cpu: cpus()[0]?.model ?? "unknown",
    concurrency: 1,
    gc: RUNNER_GC_POLICY,
  };
}

export function formulaRegressionBaselineIdentity(baseline: FormulaBenchmarkResult): {
  commit: string;
  sourceDigest: string;
} {
  return {
    commit: baseline.meta.commit,
    sourceDigest: baseline.source?.digest ?? sha256(JSON.stringify(baseline)),
  };
}

/** The ordered gate rows a capture must contain; the runner owns them. */
export interface FormulaArtifactMatrix {
  workloadKeys(mode: BenchmarkMode, scenario?: FormulaMatrixScenario): string[];
  legacyWorkloadKeys(): string[];
  memoryKeys(mode: BenchmarkMode): string[];
  readonly shapeRowIds: readonly string[];
}

/** A blocked capture declares why it carries no baseline comparison. */
function formula_capture_kind(
  regression: PassedRegressionGate | BlockedRegressionGate,
): FormulaCaptureKind {
  if (regression.status === "passed") {
    return regression.pairedGateReport === undefined ? "gated" : "rebaseline";
  }
  return regression.blocker === PRELIMINARY_BLOCKER ? "preliminary" : "output";
}

const POSITIVE_INTEGER = number({ min: 1, integer: true });

/** The complete schema-v2 artifact of a `mode` capture with `samples` measured samples. */
function formula_artifact_shape(mode: BenchmarkMode, samples: number): Shape {
  const measured = (entry: Shape) => list(entry, { length: samples });
  const allocation = (entry: Shape) =>
    object(Object.fromEntries(ALLOCATION_FIELDS.map((field) => [field, entry])));
  return object({
    protocolVersion: literal(PERFORMANCE_GATE_PROTOCOL_VERSION),
    mode: literal(mode),
    matrixId: literal(MATRIX_IDS.formula[mode]),
    schemaVersion: literal(FORMULA_BENCHMARK_SCHEMA_VERSION),
    meta: object({
      bun: text(),
      platform: text(),
      arch: text(),
      commit: GIT_SHA,
      dirty: boolean(),
      timestamp: ISO_TIMESTAMP,
    }),
    runner: object({
      command: list(text({ empty: true })),
      bun: text(),
      node: text(),
      platform: text(),
      kernel: text(),
      arch: text(),
      cpu: text(),
      concurrency: literal(1),
      gc: literal(RUNNER_GC_POLICY),
    }),
    source: object({
      protocol: literal(FORMULA_PROTOCOL),
      commit: GIT_SHA,
      files: dict(SHA256),
      digest: SHA256,
      baselineContext: optional(ENGINE_BASELINE_CONTEXT_SHAPE),
    }),
    methodology: object({
      warmupSamples: literal(1),
      measuredSamples: literal(samples),
      timing: literal(TIMING_METHOD),
      allocation: literal(ALLOCATION_METHOD),
      correctness: literal(CORRECTNESS_METHOD),
    }),
    workloads: list(
      object({
        id: text(),
        size: POSITIVE_INTEGER,
        samplesMs: measured(NON_NEGATIVE),
        stat: STAT_SHAPE,
        allocationSamples: measured(allocation(COUNT)),
        allocationStat: allocation(STAT_SHAPE),
        output: either(number(), text({ empty: true }), "a number or a string"),
      }),
    ),
    blockedWorkloads: literal([]),
    memory: list(object({ formulas: POSITIVE_INTEGER, wasmDeltaBytes: COUNT })),
    gates: object({
      passed: boolean(),
      tolerance: literal(FORMULA_GATE_TOLERANCE),
      regression: variant("status", {
        passed: object({
          status: literal("passed"),
          baselineCommit: GIT_SHA,
          baselineSourceDigest: SHA256,
          pairedGateReport: optional(text()),
          pairedGateSha256: optional(SHA256),
        }),
        blocked: object({
          status: literal("blocked"),
          blocker: oneOf([PRELIMINARY_BLOCKER, OUTPUT_CAPTURE_BLOCKER]),
        }),
      }),
    }),
  });
}

function validate_artifact_bound(result: unknown, file: string): void {
  const bytes = Buffer.byteLength(JSON.stringify(result));
  if (bytes > FORMULA_ARTIFACT_MAX_BYTES) {
    throw evidenceError(
      file,
      "",
      `exceeded the ${FORMULA_ARTIFACT_MAX_BYTES} byte safety ceiling: ${bytes}`,
    );
  }
}

function validate_provenance(
  result: CompleteFormulaBenchmarkResult,
  capture: FormulaCaptureKind,
  file: string,
): void {
  if (!runner_command_matches(result.mode, capture, result.runner.command)) {
    throw evidenceError(file, "runner.command", "does not match the declared capture mode");
  }
  for (const field of ["bun", "platform", "arch"] as const) {
    if (result.runner[field] !== result.meta[field]) {
      throw evidenceError(file, `runner.${field}`, `must equal meta.${field}`);
    }
  }
  if (result.source.commit !== result.meta.commit) {
    throw evidenceError(file, "source.commit", "must equal meta.commit");
  }
  const recorded_package = formula_source_engine_package(result.source.files, file);
  const context = result.source.baselineContext;
  if (context !== undefined) {
    const field = "source.baselineContext";
    const wasm_paths = Object.keys(context.currentWasmFiles);
    const packages = (["wasm", LEGACY_FULL_ENGINE_PACKAGE] as const).filter((name) =>
      wasm_paths.includes(`packages/${name}/pkg/sheetwrite_wasm_bg.wasm`),
    );
    const package_name = packages[0];
    if (packages.length !== 1 || package_name === undefined || wasm_paths.length !== 1) {
      throw evidenceError(file, `${field}.currentWasmFiles`, "must name one formula engine");
    }
    validateEngineBaselineContext(context, result.source.commit, packages, file, field);
    for (const filename of ENGINE_SOURCE_FILENAMES) {
      if (
        (recorded_package !== "wasm" && recorded_package !== package_name) ||
        result.source.files[`packages/${recorded_package}/pkg/${filename}`] !==
          context.engineFiles[`packages/${package_name}/pkg/${filename}`]
      ) {
        throw evidenceError(file, `source.files`, `${filename} is not the baseline engine's`);
      }
    }
  }
  const digest = formulaSourceDigest(
    result.source.commit,
    result.source.files,
    result.source.baselineContext,
  );
  if (result.source.digest !== digest) {
    throw evidenceError(file, "source.digest", "does not match its file hashes");
  }
}

/** Ceilings no workload may reach, whatever its baseline, as `[p95 limit, rejection]`. */
const ALLOCATION_CEILINGS: Readonly<
  Record<(typeof ALLOCATION_FIELDS)[number], readonly [number, string]>
> = {
  retainedBytes: [512 * MIB, "exceeded the 512 MiB attributed retained-allocation ceiling"],
  peakTransientBytes: [256 * MIB, "exceeded the 256 MiB transient-allocation ceiling"],
  transientAllocations: [1_000_000, "exceeded the transient-allocation-count ceiling"],
};

function validate_formula_evidence(
  matrix: FormulaArtifactMatrix,
  value: unknown,
  file: string,
  expected_mode: BenchmarkMode,
  require_passed_gate: boolean,
  workload_keys: (result: CompleteFormulaBenchmarkResult) => string[] = () =>
    matrix.workloadKeys(expected_mode),
): asserts value is CompleteFormulaBenchmarkResult {
  validate_artifact_bound(value, file);
  const expected_samples = expected_mode === "smoke" ? SMOKE_SAMPLES : DEFAULT_SAMPLES;
  checkEvidence<CompleteFormulaBenchmarkResult>(
    formula_artifact_shape(expected_mode, expected_samples),
    value,
    file,
  );
  const result = value;
  validateExactMatrix(
    `${file}: workloads`,
    workload_keys(result),
    result.workloads.map(formulaWorkloadKey),
  );
  validateExactMatrix(
    `${file}: memory`,
    matrix.memoryKeys(expected_mode),
    result.memory.map((memory) => `memory=formulas=${memory.formulas}`),
  );
  const regression = result.gates.regression;
  if (
    regression.status === "passed" &&
    (regression.pairedGateReport === undefined) !== (regression.pairedGateSha256 === undefined)
  ) {
    throw evidenceError(file, "gates.regression", "must name the A/A report with its SHA-256");
  }
  const capture = formula_capture_kind(regression);
  validate_provenance(result, capture, file);

  for (const [index, workload] of result.workloads.entries()) {
    const field = `workloads[${index}]`;
    validateRawStat(workload.samplesMs, workload.stat, `${file}: ${field}`);
    for (const allocation of ALLOCATION_FIELDS) {
      validateRawStat(
        workload.allocationSamples.map((sample) => sample[allocation]),
        workload.allocationStat[allocation],
        `${file}: ${field}.allocation.${allocation}`,
      );
      const [ceiling, rejection] = ALLOCATION_CEILINGS[allocation];
      if (workload.allocationStat[allocation].p95 >= ceiling) {
        throw evidenceError(file, `${field}.allocationStat.${allocation}.p95`, rejection);
      }
    }
    const expected = expectedFormulaOutput(workload.id, workload.size);
    if (!outputsEqual(workload.output, expected)) {
      throw evidenceError(file, `${field}.output`, `must be ${String(expected)}`);
    }
    if (workload.stat.p95 >= 30_000) {
      throw evidenceError(
        file,
        `${field}.stat.p95`,
        "exceeded the 30 second absolute safety ceiling",
      );
    }
  }
  for (const [index, memory] of result.memory.entries()) {
    if (memory.wasmDeltaBytes >= 512 * MIB) {
      throw evidenceError(
        file,
        `memory[${index}].wasmDeltaBytes`,
        "exceeded the 512 MiB absolute safety ceiling",
      );
    }
  }

  if (require_passed_gate) {
    if (!result.gates.passed || regression.status !== "passed") {
      throw evidenceError(file, "gates", "must record a passed regression gate");
    }
    if (
      capture === "rebaseline" &&
      (regression.baselineCommit !== result.meta.commit ||
        regression.baselineSourceDigest !== result.source.digest ||
        regression.pairedGateReport !== result.runner.command.at(-1))
    ) {
      throw evidenceError(
        file,
        "gates.regression",
        "rebaseline is not bound to its own capture and A/A report",
      );
    }
  } else if (result.gates.passed || capture === "gated") {
    throw evidenceError(file, "gates", "blocked result must fail closed with its declared blocker");
  }

  if (expected_mode === "full") {
    for (const id of [
      "independent-parse-load",
      "independent-first-recompute",
      "criteria-range-edit",
      "lookup-range-edit",
      "formula-constant-edit",
      "sum-multi-range",
      "sumifs-3-criteria",
      "countif-100k",
      "sumproduct-vector-edit",
      "sumproduct-matrix-edit",
      "criteria-multi-range-edit",
      "percentile-covariance",
      "let-reuse-edit",
      "let-repeat",
      "let-many",
      ...matrix.shapeRowIds,
      "incremental-dependency-closure-edit",
      "spill-sequence-admission",
    ]) {
      const index = result.workloads.findIndex(
        (candidate) => candidate.id === id && candidate.size === 100_000,
      );
      if ((result.workloads[index]?.stat.p95 ?? 0) >= 5_000) {
        throw evidenceError(
          file,
          `workloads[${index}].stat.p95`,
          "exceeded the 5 second 100K safety ceiling",
        );
      }
    }
    const memory_index = result.memory.findIndex((memory) => memory.formulas === 100_000);
    if ((result.memory[memory_index]?.wasmDeltaBytes ?? 0) >= 256 * MIB) {
      throw evidenceError(
        file,
        `memory[${memory_index}].wasmDeltaBytes`,
        "exceeded the 256 MiB 100K safety ceiling",
      );
    }
  }
}

export function validateFormulaBenchmark(
  matrix: FormulaArtifactMatrix,
  result: FormulaBenchmarkResult,
  expectedMode: BenchmarkMode = result.mode,
  file = FORMULA_CAPTURE,
): asserts result is CompleteFormulaBenchmarkResult {
  validate_formula_evidence(matrix, result, file, expectedMode, true);
}

function timing_regression_limit(baseline: number, floor_ms: number): number {
  return Math.max(baseline * TIMING_REGRESSION_RATIO, baseline + floor_ms);
}

/**
 * A workload whose baseline median is under 1 ms runs at the GC and timer
 * floor. With five samples, p95 is the slowest single sample, and the 0.5.0
 * timing-rounds A/A study measured a 33–466% spread on those rows, so they
 * gate their median only. Their median also moves with code they do not run:
 * two points of that study with the same Rust engine (#103, and #106, which
 * changed only TypeScript) differed by up to 0.29 ms, so the median floor is
 * 0.3 ms instead of 0.1 ms.
 */
const SUB_MILLISECOND_BASELINE_MS = 1;
const SUB_MILLISECOND_MEDIAN_FLOOR_MS = 0.3;

function is_sub_millisecond(baseline: FormulaWorkloadResult): boolean {
  return baseline.stat.median < SUB_MILLISECOND_BASELINE_MS;
}

/**
 * An older baseline may leave out expanded workloads. Every core workload must still be listed,
 * and no key outside the current full matrix is allowed.
 */
function regression_baseline_workload_keys(
  matrix: FormulaArtifactMatrix,
  baseline: CompleteFormulaBenchmarkResult,
): string[] {
  const observed = baseline.workloads.map(formulaWorkloadKey);
  const candidates = [
    matrix.workloadKeys("full", "primary"),
    matrix.workloadKeys("full", "resident"),
    matrix.legacyWorkloadKeys(),
  ];
  for (const expected of candidates) {
    if (expected.length === observed.length && expected.every((key) => observed.includes(key))) {
      return expected;
    }
  }
  const observed_set = new Set(observed);
  const recognised = new Set(matrix.workloadKeys("full", "resident"));
  const core = matrix.legacyWorkloadKeys();
  if (
    observed.length > 0 &&
    core.length > 0 &&
    core.every((key) => observed_set.has(key)) &&
    observed.every((key) => recognised.has(key))
  ) {
    return observed;
  }
  throw new Error("formula regression baseline does not match the current or legacy full matrix");
}

/** Checks a baseline: a full capture that may leave out the expanded rows an older engine lacks. */
function validate_formula_baseline(
  matrix: FormulaArtifactMatrix,
  baseline: unknown,
  file: string,
): asserts baseline is CompleteFormulaBenchmarkResult {
  validate_formula_evidence(matrix, baseline, file, "full", true, (result) =>
    regression_baseline_workload_keys(matrix, result),
  );
}

function validate_formula_baseline_binding(
  matrix: FormulaArtifactMatrix,
  candidate: FormulaBenchmarkResult,
  baseline: FormulaBenchmarkResult,
  candidate_file: string,
): asserts candidate is CompleteFormulaBenchmarkResult {
  validate_formula_baseline(matrix, baseline, FORMULA_BASELINE_FILE);
  validateFormulaBenchmark(matrix, candidate, candidate.mode, candidate_file);
  const baseline_identity = formulaRegressionBaselineIdentity(baseline);
  const regression = candidate.gates.regression as PassedRegressionGate;
  if (
    regression.baselineCommit !== baseline_identity.commit ||
    regression.baselineSourceDigest !== baseline_identity.sourceDigest
  ) {
    throw evidenceError(
      candidate_file,
      "gates.regression",
      "is not bound to the supplied baseline provenance",
    );
  }
}

/** Read and validate the committed baseline, `results/formula-results.json`. */
export function readCommittedFormulaBaseline(
  matrix: FormulaArtifactMatrix,
): FormulaBenchmarkResult {
  const raw_baseline = readFileSync(
    new URL("../results/formula-results.json", import.meta.url),
    "utf8",
  );
  const baseline_bytes = Buffer.byteLength(raw_baseline);
  if (baseline_bytes > FORMULA_ARTIFACT_MAX_BYTES) {
    throw new Error(
      `formula baseline artifact exceeded the ${FORMULA_ARTIFACT_MAX_BYTES} byte safety ceiling: ${baseline_bytes}`,
    );
  }
  const baseline: unknown = JSON.parse(raw_baseline);
  validate_formula_baseline(matrix, baseline, FORMULA_BASELINE_FILE);
  const regression = baseline.gates.regression as PassedRegressionGate;
  if (regression.pairedGateReport !== undefined) {
    const report = readFileSync(new URL(`../${regression.pairedGateReport}`, import.meta.url));
    if (sha256(report) !== regression.pairedGateSha256) {
      throw evidenceError(
        FORMULA_BASELINE_FILE,
        "gates.regression.pairedGateSha256",
        "does not match the paired A/A gate report",
      );
    }
  }
  return baseline;
}

/** One compared gate value and the limit the baseline rule allows it. */
interface GateRow {
  row: string;
  baseline: number;
  candidate: number;
  ruleLimit: number;
}

function assert_within_gate(gate: GateRow): void {
  if (gate.candidate > gate.ruleLimit) {
    throw new Error(
      `${gate.row} regression: baseline ${gate.baseline}, candidate ${gate.candidate}, limit ${gate.ruleLimit}`,
    );
  }
}

export function validateFormulaRegression(
  matrix: FormulaArtifactMatrix,
  candidate: FormulaBenchmarkResult,
  baseline: FormulaBenchmarkResult,
  candidateFile = FORMULA_CAPTURE,
): void {
  validate_formula_baseline_binding(matrix, candidate, baseline, candidateFile);
  const baseline_workloads = new Map(
    baseline.workloads.map((workload) => [formulaWorkloadKey(workload), workload]),
  );

  let compared_workloads = 0;
  for (const workload of candidate.workloads) {
    const key = formulaWorkloadKey(workload);
    const previous = baseline_workloads.get(key);
    if (previous === undefined) continue;
    compared_workloads += 1;
    const sub_millisecond = is_sub_millisecond(previous);
    for (const field of ["median", "p95"] as const) {
      if (field === "p95" && sub_millisecond) continue;
      const before = previous.stat[field];
      assert_within_gate({
        row: `${key}.${field}`,
        baseline: before,
        candidate: workload.stat[field],
        ruleLimit: timing_regression_limit(
          before,
          sub_millisecond ? SUB_MILLISECOND_MEDIAN_FLOOR_MS : TIMING_REGRESSION_FLOOR_MS,
        ),
      });
    }
    if (previous.allocationStat !== undefined) {
      for (const allocation of [
        "retainedBytes",
        "peakTransientBytes",
        "transientAllocations",
      ] as const) {
        for (const field of ["median", "p95"] as const) {
          const before = previous.allocationStat[allocation][field];
          assert_within_gate({
            row: `${key}.allocation.${allocation}.${field}`,
            baseline: before,
            candidate: workload.allocationStat[allocation][field],
            ruleLimit: before,
          });
        }
      }
    }
  }
  if (compared_workloads === 0) {
    throw new Error("formula regression baseline has no workloads compatible with the candidate");
  }

  const baseline_memory = new Map(
    baseline.memory.map((entry) => [entry.formulas, entry.wasmDeltaBytes]),
  );
  for (const memory of candidate.memory) {
    const before = baseline_memory.get(memory.formulas);
    if (before === undefined) continue;
    assert_within_gate({
      row: `memory=formulas=${memory.formulas}.wasmDeltaBytes`,
      baseline: before,
      candidate: memory.wasmDeltaBytes,
      ruleLimit: before,
    });
  }
}

export function validateFormulaCapture(
  matrix: FormulaArtifactMatrix,
  candidate: FormulaBenchmarkResult,
  baseline?: FormulaBenchmarkResult,
  candidateFile = FORMULA_CAPTURE,
): void {
  if (baseline === undefined) {
    // A release baseline's engine may predate expanded rows; see runWorkloads in formula-bench.ts.
    const older_engine =
      candidate.mode === "full" && candidate.source?.baselineContext !== undefined;
    validate_formula_evidence(
      matrix,
      candidate,
      candidateFile,
      candidate.mode,
      candidate.gates.regression?.status === "passed" &&
        candidate.gates.regression.pairedGateReport !== undefined,
      older_engine ? (result) => regression_baseline_workload_keys(matrix, result) : undefined,
    );
  } else if (candidate.mode === "smoke") {
    validate_formula_baseline_binding(matrix, candidate, baseline, candidateFile);
  } else {
    validateFormulaRegression(matrix, candidate, baseline, candidateFile);
  }
}

export function validateCurrentCaptureProvenance(
  result: CompleteFormulaBenchmarkResult,
  capture: FormulaCaptureKind,
  outputPath?: string,
): void {
  const current_source = currentFormulaSourceProvenance(result.meta.commit);
  if (JSON.stringify(result.source) !== JSON.stringify(current_source)) {
    throw new Error("formula capture source provenance does not match current source bytes");
  }
  const current_runner = currentRunnerProvenance(result.mode, capture, outputPath);
  if (JSON.stringify(result.runner) !== JSON.stringify(current_runner)) {
    throw new Error("formula capture runner provenance does not match the current runner");
  }
}
