import { SEMVER_VERSION } from "./engine-versions.js";
import {
  boolean,
  checkEvidence,
  COUNT,
  dict,
  evidenceError,
  list,
  literal,
  NON_NEGATIVE,
  nullable,
  number,
  object,
  oneOf,
  optional,
  refine,
  text,
  variant,
} from "./evidence-schema.js";
import type { AggregateSample } from "./stats.js";
import { counterbalancedOrder, summarizeFinite } from "./stats.js";

export const RENDER_PROTOCOL_VERSION = 1;
export const RENDER_MINIMUM_SAMPLE_MS = 100;
/**
 * Untimed aggregate samples before each scenario's measured ones. With one,
 * the scenario that ran first in a page was still on code the browser had not
 * finished optimizing: edit-open on 0.7.0 with #1169 and #1172 measured 1.51×
 * 0.6.1 first in the page and 1.16× second. With five, it measures 1.13–1.21×
 * in either place.
 */
export const RENDER_WARMUP_SAMPLES = 5;
export const RENDER_MAX_LAUNCH_ATTEMPTS = 2;
export const RENDER_VIEWPORT = { width: 640, height: 480 } as const;
export const RENDER_ORDER_SEED = 0x51c0ffee;
export const WINDOW_TRANSFER_ORDER_SEED = 0x57494e44;
export const WINDOW_TRANSFER_BASELINE_SCENARIO_ID = "window-transfer.scroll.baseline" as const;
export const WINDOW_TRANSFER_UPPER_BOUND_SCENARIO_ID =
  "window-transfer.scroll.reuse-decoded-view-upper-bound" as const;
export const WINDOW_TRANSFER_SCENARIO_IDS = [
  WINDOW_TRANSFER_BASELINE_SCENARIO_ID,
  WINDOW_TRANSFER_UPPER_BOUND_SCENARIO_ID,
] as const;
export type WindowTransferScenarioId = (typeof WINDOW_TRANSFER_SCENARIO_IDS)[number];
export type RenderDataValidity = "product-valid" | "pixel-data-invalid";

export const ENGINE_IDS = ["sheetwrite", "handsontable"] as const;
export type EngineId = (typeof ENGINE_IDS)[number];

export type ScenarioGroup =
  | "view-scrolling"
  | "editing"
  | "altering"
  | "arrow-keys-navigation"
  | "formatting"
  | "merges"
  | "formulae"
  | "geometry";

export const RENDER_SCENARIOS = [
  { id: "scroll-down.top-left", group: "view-scrolling" },
  { id: "scroll-down.middle", group: "view-scrolling" },
  { id: "scroll-smooth.same-window", group: "view-scrolling" },
  { id: "scroll-right.top-left", group: "view-scrolling" },
  { id: "edit-open.top-left", group: "editing" },
  { id: "edit-open.middle", group: "editing" },
  { id: "edit-open.bottom-right", group: "editing" },
  { id: "edit-commit.middle", group: "editing" },
  { id: "altering.insert-5-rows-top", group: "altering" },
  { id: "altering.remove-5-rows-top", group: "altering" },
  { id: "arrow-down.top-left", group: "arrow-keys-navigation" },
  { id: "arrow-right.middle", group: "arrow-keys-navigation" },
  { id: "formatted-paint.top-left", group: "formatting" },
  { id: "merge-heavy.paint", group: "merges" },
] as const satisfies readonly { readonly id: string; readonly group: ScenarioGroup }[];

export const DIAGNOSTIC_RENDER_SCENARIOS = [
  { id: "formula-dense.paint", group: "formulae" },
  { id: "text-heavy.long-scroll", group: "view-scrolling" },
  { id: "wrap-heavy.scroll", group: "view-scrolling" },
  { id: "search-many.scroll", group: "view-scrolling" },
  { id: "frozen.scroll", group: "view-scrolling" },
  { id: "hscroll-small", group: "view-scrolling" },
  { id: "cond-format.scroll", group: "formatting" },
  { id: "number-format.hscroll", group: "formatting" },
  { id: "scroll-fractional.same-window", group: "view-scrolling" },
  { id: "geometry-unresized.1m", group: "geometry" },
  { id: "wrap-unicode.paint.200", group: "formatting" },
  { id: "wrap-unicode.paint.2000", group: "formatting" },
  { id: "wrap-unicode.paint.20000", group: "formatting" },
  { id: WINDOW_TRANSFER_BASELINE_SCENARIO_ID, group: "view-scrolling" },
  { id: WINDOW_TRANSFER_UPPER_BOUND_SCENARIO_ID, group: "view-scrolling" },
] as const satisfies readonly { readonly id: string; readonly group: ScenarioGroup }[];

export const ALL_RENDER_SCENARIOS = [...RENDER_SCENARIOS, ...DIAGNOSTIC_RENDER_SCENARIOS] as const;

export type ScenarioId = (typeof ALL_RENDER_SCENARIOS)[number]["id"];

export function scenarioDataValidity(scenarioId: ScenarioId): RenderDataValidity | undefined {
  if (scenarioId === WINDOW_TRANSFER_BASELINE_SCENARIO_ID) return "product-valid";
  if (scenarioId === WINDOW_TRANSFER_UPPER_BOUND_SCENARIO_ID) return "pixel-data-invalid";
  return undefined;
}
export type FailureStage =
  | "build"
  | "launch"
  | "mount"
  | "warmup"
  | "measure"
  | "validate"
  | "teardown";

export interface ScenarioIdentity {
  readonly runId: string;
  readonly round: number;
  readonly engine: EngineId;
  readonly rows: number;
  readonly scenarioId: ScenarioId;
  readonly group: ScenarioGroup;
  /** Required only for the controlled visible-window transfer diagnostic pair. */
  readonly dataValidity?: RenderDataValidity;
}

export interface ValidationObservation {
  readonly checkpoint: string;
  readonly expected: string;
  readonly observed: string;
  readonly passed: boolean;
}

export interface MemoryDelta {
  readonly beforeBytes: number | null;
  readonly afterBytes: number | null;
  readonly deltaBytes: number | null;
}

/** The formatter's caches in earlier artifacts. The engine formats now, so new runs have none. */
interface RenderResourceMetrics {
  readonly compiledFormats: number;
  readonly numberFormatters: number;
  readonly formatCacheEntries: number;
  readonly numberFormatterCacheEntries: number;
  /** Captured before month and day names came from the locale table; no longer counted. */
  readonly dateTimeFormatters?: number;
  readonly dateTimeFormatterCacheEntries?: number;
}

export interface MergeIndexResourceMetrics {
  readonly indexConstructions: number;
  readonly candidatesExamined: number;
}

export interface WindowTransferMetrics {
  /** Timed paint calls completed by the coordinator. */
  readonly logicalFrames: number;
  /** Visible-window reads requested by the coordinator. */
  readonly windowReadRequests: number;
  /** Requests that performed a fresh WASM window read and decode. */
  readonly logicalWindowReads: number;
  /** Exact copied WASM-to-JS output payload bytes. */
  readonly copiedBytes: number;
  /** Exact consuming output-accessor return allocations. */
  readonly outputAllocationEvents: number;
  readonly copiedBytesPerLogicalFrame: number;
  readonly outputAllocationEventsPerLogicalFrame: number;
  readonly copiedBytesPerLogicalRead: number | null;
  readonly outputAllocationEventsPerLogicalRead: number | null;
}

export function createWindowTransferMetrics(input: {
  readonly logicalFrames: number;
  readonly windowReadRequests: number;
  readonly logicalWindowReads: number;
  readonly copiedBytes: number;
  readonly outputAllocationEvents: number;
}): WindowTransferMetrics {
  if (
    !Number.isSafeInteger(input.logicalFrames) ||
    input.logicalFrames <= 0 ||
    !Number.isSafeInteger(input.windowReadRequests) ||
    input.windowReadRequests < 0 ||
    !Number.isSafeInteger(input.logicalWindowReads) ||
    input.logicalWindowReads < 0 ||
    input.logicalWindowReads > input.windowReadRequests ||
    !Number.isSafeInteger(input.copiedBytes) ||
    input.copiedBytes < 0 ||
    !Number.isSafeInteger(input.outputAllocationEvents) ||
    input.outputAllocationEvents < 0
  ) {
    throw new RangeError("invalid visible-window transfer counters");
  }
  return {
    ...input,
    copiedBytesPerLogicalFrame: input.copiedBytes / input.logicalFrames,
    outputAllocationEventsPerLogicalFrame: input.outputAllocationEvents / input.logicalFrames,
    copiedBytesPerLogicalRead:
      input.logicalWindowReads === 0 ? null : input.copiedBytes / input.logicalWindowReads,
    outputAllocationEventsPerLogicalRead:
      input.logicalWindowReads === 0
        ? null
        : input.outputAllocationEvents / input.logicalWindowReads,
  };
}

export interface MeasuredSample extends AggregateSample {
  readonly index: number;
  readonly windowTransfer?: WindowTransferMetrics;
}

export interface SuccessfulScenario extends ScenarioIdentity {
  readonly status: "success";
  readonly operationCount: number;
  readonly rawSamples: readonly MeasuredSample[];
  readonly medianMs: number;
  readonly p95Ms: number;
  readonly madMs: number;
  readonly validation: readonly ValidationObservation[];
  readonly memory: MemoryDelta;
  readonly resources?: RenderResourceMetrics;
  readonly mergeResources?: MergeIndexResourceMetrics;
  readonly windowTransfer?: WindowTransferMetrics;
}

export interface FailedScenario extends ScenarioIdentity {
  readonly status: "failed";
  readonly stage: FailureStage;
  readonly errorClass: string;
  readonly message: string;
  readonly timeout: boolean;
  readonly crash: boolean;
  readonly consoleErrors: readonly string[];
  readonly pageErrors: readonly string[];
  readonly partialSamples: readonly MeasuredSample[];
  readonly validation: readonly ValidationObservation[];
  readonly memory: MemoryDelta;
}

export type ScenarioResult = SuccessfulScenario | FailedScenario;

export interface BrowserLaunchAttempt {
  readonly round: number;
  readonly engine: EngineId;
  readonly rows: number;
  readonly attempt: number;
  readonly success: boolean;
  readonly errorClass: string | null;
  readonly message: string | null;
}

export interface RenderRunMetadata {
  readonly commit: string;
  readonly dirty: boolean;
  readonly timestamp: string;
  readonly bunVersion: string;
  readonly nodeVersion: string;
  readonly browserVersion: string;
  readonly os: string;
  readonly arch: string;
  readonly cpu: string;
  readonly engineVersions: Readonly<Record<EngineId, string>>;
  readonly datasetSeed: number;
  readonly datasetHashes: Readonly<Record<string, string>>;
  readonly viewport: { readonly width: number; readonly height: number };
  readonly measuredSamples: number;
  readonly warmupSamples: number;
  readonly minimumSampleDurationMs: number;
  readonly rounds: number;
  readonly orderSeed: number;
  readonly engineOrder: readonly (readonly EngineId[])[];
  readonly launchAttempts: readonly BrowserLaunchAttempt[];
  /** Present only when the controlled window-transfer diagnostic pair is configured. */
  readonly windowTransferScenarioOrder?: readonly (readonly WindowTransferScenarioId[])[];
}

export interface RenderRunConfig {
  readonly engines: readonly EngineId[];
  readonly rows: readonly number[];
  readonly scenarios: readonly ScenarioId[];
}

export interface CompletenessSummary {
  readonly expectedKeys: readonly string[];
  readonly observedKeys: readonly string[];
  readonly missingKeys: readonly string[];
  readonly duplicateKeys: readonly string[];
  readonly unexpectedKeys: readonly string[];
  readonly failedKeys: readonly string[];
  readonly complete: boolean;
  readonly successful: boolean;
}

export interface RenderBenchmarkArtifact {
  readonly protocolVersion: typeof RENDER_PROTOCOL_VERSION;
  readonly runId: string;
  readonly metadata: RenderRunMetadata;
  readonly config: RenderRunConfig;
  readonly results: readonly ScenarioResult[];
  readonly completeness: CompletenessSummary;
  readonly reproductionCommands: readonly string[];
}

export interface BrowserCombinationResult {
  readonly protocolVersion: typeof RENDER_PROTOCOL_VERSION;
  readonly runId: string;
  readonly round: number;
  readonly engine: EngineId;
  readonly rows: number;
  readonly datasetHash: string;
  readonly results: readonly ScenarioResult[];
}

const SCENARIO_GROUPS = new Map<ScenarioId, ScenarioGroup>(
  ALL_RENDER_SCENARIOS.map((scenario) => [scenario.id, scenario.group]),
);

export function scenarioGroup(scenarioId: ScenarioId): ScenarioGroup {
  const group = SCENARIO_GROUPS.get(scenarioId);
  if (!group) throw new RangeError(`unknown render scenario: ${scenarioId}`);
  return group;
}

export function renderMatrixKey(identity: ScenarioIdentity): string {
  return `round=${identity.round};engine=${identity.engine};rows=${identity.rows};scenario=${identity.scenarioId}`;
}

export function expectedMatrixKeys(config: RenderRunConfig, rounds: number): string[] {
  const keys: string[] = [];
  for (let round = 1; round <= rounds; round++) {
    for (const engine of config.engines) {
      for (const rows of config.rows) {
        for (const scenario_id of config.scenarios) {
          keys.push(
            renderMatrixKey({
              runId: "expected",
              round,
              engine,
              rows,
              scenarioId: scenario_id,
              group: scenarioGroup(scenario_id),
            }),
          );
        }
      }
    }
  }
  return keys.sort();
}

export function summarizeCompleteness(
  config: RenderRunConfig,
  rounds: number,
  results: readonly ScenarioResult[],
): CompletenessSummary {
  const expected_keys = expectedMatrixKeys(config, rounds);
  const expected_set = new Set(expected_keys);
  const observed_keys = results.map(renderMatrixKey).sort();
  const counts = new Map<string, number>();
  for (const key of observed_keys) counts.set(key, (counts.get(key) ?? 0) + 1);
  const missing_keys = expected_keys.filter((key) => !counts.has(key));
  const duplicate_keys = [...counts]
    .filter(([, count]) => count > 1)
    .map(([key]) => key)
    .sort();
  const unexpected_keys = [...counts.keys()].filter((key) => !expected_set.has(key)).sort();
  const failed_keys = results
    .filter((result): result is FailedScenario => result.status === "failed")
    .map(renderMatrixKey)
    .sort();
  const complete =
    missing_keys.length === 0 && duplicate_keys.length === 0 && unexpected_keys.length === 0;
  return {
    expectedKeys: expected_keys,
    observedKeys: observed_keys,
    missingKeys: missing_keys,
    duplicateKeys: duplicate_keys,
    unexpectedKeys: unexpected_keys,
    failedKeys: failed_keys,
    complete,
    successful: complete && failed_keys.length === 0,
  };
}

export interface ParseRenderOptions {
  /** The file the artifact was read from, named in every rejection. */
  readonly file?: string;
  readonly expectedRunId?: string;
  readonly nowMs?: number;
  readonly maxAgeMs?: number;
}

const POSITIVE_INTEGER = number({ min: 1, integer: true });
const ENGINE = oneOf(ENGINE_IDS);
const SCENARIO_ID = oneOf(ALL_RENDER_SCENARIOS.map((scenario) => scenario.id));
const WINDOW_TRANSFER = object({
  logicalFrames: POSITIVE_INTEGER,
  windowReadRequests: COUNT,
  logicalWindowReads: COUNT,
  copiedBytes: COUNT,
  outputAllocationEvents: COUNT,
  copiedBytesPerLogicalFrame: NON_NEGATIVE,
  outputAllocationEventsPerLogicalFrame: NON_NEGATIVE,
  copiedBytesPerLogicalRead: nullable(number()),
  outputAllocationEventsPerLogicalRead: nullable(number()),
});
const MEASURED_SAMPLE = object({
  index: COUNT,
  durationMs: NON_NEGATIVE,
  operationCount: POSITIVE_INTEGER,
  perOperationMs: NON_NEGATIVE,
  windowTransfer: optional(WINDOW_TRANSFER),
});
const SCENARIO_FIELDS = {
  runId: text(),
  round: POSITIVE_INTEGER,
  engine: ENGINE,
  rows: POSITIVE_INTEGER,
  scenarioId: SCENARIO_ID,
  group: oneOf(ALL_RENDER_SCENARIOS.map((scenario) => scenario.group)),
  dataValidity: optional(oneOf(["product-valid", "pixel-data-invalid"])),
  validation: list(
    object({
      checkpoint: text(),
      expected: text({ empty: true }),
      observed: text({ empty: true }),
      passed: boolean(),
    }),
  ),
  memory: object({
    beforeBytes: nullable(number()),
    afterBytes: nullable(number()),
    deltaBytes: nullable(number()),
  }),
};
const SCENARIO_RESULT = variant("status", {
  success: object({
    ...SCENARIO_FIELDS,
    status: literal("success"),
    operationCount: POSITIVE_INTEGER,
    rawSamples: list(MEASURED_SAMPLE),
    medianMs: NON_NEGATIVE,
    p95Ms: NON_NEGATIVE,
    madMs: NON_NEGATIVE,
    resources: optional(
      object({
        compiledFormats: COUNT,
        numberFormatters: COUNT,
        formatCacheEntries: COUNT,
        numberFormatterCacheEntries: COUNT,
        // Earlier artifacts counted Intl date formatters, which no longer exist.
        dateTimeFormatters: optional(COUNT),
        dateTimeFormatterCacheEntries: optional(COUNT),
      }),
    ),
    mergeResources: optional(object({ indexConstructions: COUNT, candidatesExamined: COUNT })),
    windowTransfer: optional(WINDOW_TRANSFER),
  }),
  failed: object({
    ...SCENARIO_FIELDS,
    status: literal("failed"),
    stage: oneOf(["build", "launch", "mount", "warmup", "measure", "validate", "teardown"]),
    errorClass: text(),
    message: text(),
    timeout: boolean(),
    crash: boolean(),
    consoleErrors: list(text({ empty: true })),
    pageErrors: list(text({ empty: true })),
    partialSamples: list(MEASURED_SAMPLE),
  }),
});
const UNIQUE = { nonEmpty: true, uniqueBy: (entry: string | number) => entry };
const KEYS = list(text({ empty: true }));
const RENDER_ARTIFACT = object({
  protocolVersion: literal(RENDER_PROTOCOL_VERSION),
  runId: text(),
  metadata: object({
    commit: text(),
    dirty: boolean(),
    timestamp: refine(
      text(),
      (value) => Number.isFinite(Date.parse(value as string)),
      "must be an ISO timestamp",
    ),
    bunVersion: text(),
    nodeVersion: text(),
    browserVersion: text(),
    os: text(),
    arch: text(),
    cpu: text(),
    engineVersions: object({ sheetwrite: SEMVER_VERSION, handsontable: SEMVER_VERSION }),
    datasetSeed: COUNT,
    datasetHashes: dict(text()),
    viewport: object({ width: POSITIVE_INTEGER, height: POSITIVE_INTEGER }),
    measuredSamples: POSITIVE_INTEGER,
    warmupSamples: COUNT,
    minimumSampleDurationMs: number({ min: RENDER_MINIMUM_SAMPLE_MS }),
    rounds: POSITIVE_INTEGER,
    orderSeed: COUNT,
    engineOrder: list(list(ENGINE)),
    launchAttempts: list(
      object({
        round: POSITIVE_INTEGER,
        engine: ENGINE,
        rows: POSITIVE_INTEGER,
        attempt: POSITIVE_INTEGER,
        success: boolean(),
        errorClass: nullable(text()),
        message: nullable(text()),
      }),
    ),
    windowTransferScenarioOrder: optional(list(list(oneOf(WINDOW_TRANSFER_SCENARIO_IDS)))),
  }),
  config: object({
    engines: list(ENGINE, UNIQUE),
    rows: list(POSITIVE_INTEGER, UNIQUE),
    scenarios: list(SCENARIO_ID, UNIQUE),
  }),
  results: list(SCENARIO_RESULT),
  completeness: object({
    expectedKeys: KEYS,
    observedKeys: KEYS,
    missingKeys: KEYS,
    duplicateKeys: KEYS,
    unexpectedKeys: KEYS,
    failedKeys: KEYS,
    complete: boolean(),
    successful: boolean(),
  }),
  reproductionCommands: KEYS,
});

function check_window_transfer(metrics: WindowTransferMetrics, file: string, field: string): void {
  const expected = createWindowTransferMetrics(metrics);
  for (const key of Object.keys(expected) as (keyof WindowTransferMetrics)[]) {
    if (metrics[key] !== expected[key]) {
      throw evidenceError(file, `${field}.${key}`, "does not match its exact counters");
    }
  }
}

function check_samples(samples: readonly MeasuredSample[], file: string, field: string): void {
  for (const [index, sample] of samples.entries()) {
    const at = `${field}[${index}]`;
    const expected_per_operation = sample.durationMs / sample.operationCount;
    if (
      Math.abs(sample.perOperationMs - expected_per_operation) >
      Number.EPSILON * Math.max(1, sample.durationMs)
    ) {
      throw evidenceError(file, `${at}.perOperationMs`, "must be durationMs / operationCount");
    }
    if (sample.windowTransfer !== undefined) {
      check_window_transfer(sample.windowTransfer, file, `${at}.windowTransfer`);
    }
  }
}

/** The rules of one scenario result its shape cannot state. */
function check_scenario(
  result: ScenarioResult,
  measured_samples: number,
  minimum_sample_ms: number,
  file: string,
  field: string,
): void {
  if (result.group !== scenarioGroup(result.scenarioId)) {
    throw evidenceError(file, `${field}.group`, `must be ${scenarioGroup(result.scenarioId)}`);
  }
  const expected_data_validity = scenarioDataValidity(result.scenarioId);
  if (result.dataValidity !== expected_data_validity) {
    throw evidenceError(
      file,
      `${field}.dataValidity`,
      expected_data_validity === undefined
        ? "is reserved for window-transfer diagnostics"
        : `must be ${expected_data_validity} for ${result.scenarioId}`,
    );
  }
  const {
    beforeBytes: before_bytes,
    afterBytes: after_bytes,
    deltaBytes: delta_bytes,
  } = result.memory;
  const null_values = [before_bytes, after_bytes, delta_bytes].filter((entry) => entry === null);
  if (null_values.length !== 0 && null_values.length !== 3) {
    throw evidenceError(file, `${field}.memory`, "must hold three numbers or three nulls");
  }
  if (before_bytes !== null && after_bytes !== null && delta_bytes !== after_bytes - before_bytes) {
    throw evidenceError(file, `${field}.memory.deltaBytes`, "must be afterBytes - beforeBytes");
  }
  if (result.status === "failed") {
    check_samples(result.partialSamples, file, `${field}.partialSamples`);
    return;
  }

  const samples = result.rawSamples;
  check_samples(samples, file, `${field}.rawSamples`);
  if (samples.length !== measured_samples) {
    throw evidenceError(file, `${field}.rawSamples`, `must contain ${measured_samples} samples`);
  }
  for (const [index, sample] of samples.entries()) {
    if (sample.index !== index) {
      throw evidenceError(file, `${field}.rawSamples[${index}].index`, `must be ${index}`);
    }
    if (sample.durationMs < minimum_sample_ms) {
      throw evidenceError(
        file,
        `${field}.rawSamples[${index}]`,
        `is below the ${minimum_sample_ms} ms aggregate minimum`,
      );
    }
  }
  if (result.validation.length === 0 || result.validation.some((check) => !check.passed)) {
    throw evidenceError(file, `${field}.validation`, "must hold only passing checkpoints");
  }
  if (result.dataValidity === undefined) {
    if (
      result.windowTransfer !== undefined ||
      samples.some((sample) => sample.windowTransfer !== undefined)
    ) {
      throw evidenceError(
        file,
        `${field}.windowTransfer`,
        "is reserved for the controlled diagnostic pair",
      );
    }
  } else {
    if (result.engine !== "sheetwrite") {
      throw evidenceError(file, `${field}.engine`, "must be sheetwrite for window transfer");
    }
    const totals = {
      logicalFrames: 0,
      windowReadRequests: 0,
      logicalWindowReads: 0,
      copiedBytes: 0,
      outputAllocationEvents: 0,
    };
    for (const [index, sample] of samples.entries()) {
      const at = `${field}.rawSamples[${index}].windowTransfer`;
      const metrics = sample.windowTransfer;
      if (metrics === undefined) throw evidenceError(file, at, "is required");
      if (
        metrics.logicalFrames !== sample.operationCount ||
        metrics.windowReadRequests !== metrics.logicalFrames
      ) {
        throw evidenceError(file, at, "must account for every timed frame");
      }
      const reads_nothing =
        metrics.logicalWindowReads === 0 &&
        metrics.copiedBytes === 0 &&
        metrics.outputAllocationEvents === 0;
      const reads_every_frame =
        metrics.logicalWindowReads === metrics.logicalFrames &&
        metrics.copiedBytes > 0 &&
        metrics.outputAllocationEvents > 0;
      if (result.dataValidity === "product-valid" ? !reads_every_frame : !reads_nothing) {
        throw evidenceError(
          file,
          at,
          result.dataValidity === "product-valid"
            ? "is missing baseline read counters"
            : "upper bound performed a fresh read",
        );
      }
      for (const key of Object.keys(totals) as (keyof typeof totals)[]) totals[key] += metrics[key];
    }
    const expected = createWindowTransferMetrics(totals);
    const recorded = result.windowTransfer;
    if (recorded === undefined) throw evidenceError(file, `${field}.windowTransfer`, "is required");
    for (const key of Object.keys(expected) as (keyof WindowTransferMetrics)[]) {
      if (recorded[key] !== expected[key]) {
        throw evidenceError(
          file,
          `${field}.windowTransfer.${key}`,
          "does not match its raw samples",
        );
      }
    }
  }
  const summary = summarizeFinite(samples.map((sample) => sample.perOperationMs));
  const operation_count = samples.reduce((total, sample) => total + sample.operationCount, 0);
  if (
    result.operationCount !== operation_count ||
    result.medianMs !== summary.median ||
    result.p95Ms !== summary.p95 ||
    result.madMs !== summary.mad
  ) {
    throw evidenceError(file, field, "summary does not match its raw samples");
  }
}

/** Checks one scenario result, read from `field` of `file`. */
export function parseScenarioResult(
  value: unknown,
  measuredSamples: number,
  minimumSampleDurationMs: number,
  file = "render scenario result",
  field = "",
): ScenarioResult {
  checkEvidence<ScenarioResult>(SCENARIO_RESULT, value, file, field);
  check_scenario(value, measuredSamples, minimumSampleDurationMs, file, field);
  return value;
}

export interface WindowTransferComparison {
  readonly rows: number;
  readonly baselineRepetitionMediansMs: readonly number[];
  readonly upperBoundRepetitionMediansMs: readonly number[];
  readonly baselineMedianMs: number;
  readonly upperBoundMedianMs: number;
  readonly estimatedWindowTransferCostMs: number;
  readonly crossVariantSpreadMs: number;
  readonly maximumWithinVariantSpreadMs: number;
  /** True only when the cross-variant effect exceeds both repetition-median spreads. */
  readonly resolved: boolean;
}

export function summarizeWindowTransferComparisons(
  artifact: Pick<RenderBenchmarkArtifact, "config" | "metadata" | "results">,
): WindowTransferComparison[] {
  if (
    !WINDOW_TRANSFER_SCENARIO_IDS.every((scenario) => artifact.config.scenarios.includes(scenario))
  ) {
    return [];
  }
  return artifact.config.rows.map((rows) => {
    const repetition_medians = (scenario_id: WindowTransferScenarioId): number[] => {
      const matching = artifact.results
        .filter(
          (result): result is SuccessfulScenario =>
            result.rows === rows &&
            result.engine === "sheetwrite" &&
            result.scenarioId === scenario_id &&
            result.status === "success",
        )
        .sort((left, right) => left.round - right.round);
      if (
        matching.length !== artifact.metadata.rounds ||
        matching.some((result, index) => result.round !== index + 1)
      ) {
        throw new TypeError(
          `window-transfer comparison for ${rows} rows requires one successful result per repetition`,
        );
      }
      return matching.map((result) => result.medianMs);
    };
    const baseline_repetition_medians_ms = repetition_medians(WINDOW_TRANSFER_BASELINE_SCENARIO_ID);
    const upper_bound_repetition_medians_ms = repetition_medians(
      WINDOW_TRANSFER_UPPER_BOUND_SCENARIO_ID,
    );
    const baseline_median_ms = summarizeFinite(baseline_repetition_medians_ms).median;
    const upper_bound_median_ms = summarizeFinite(upper_bound_repetition_medians_ms).median;
    const maximum_within_variant_spread_ms = Math.max(
      Math.max(...baseline_repetition_medians_ms) - Math.min(...baseline_repetition_medians_ms),
      Math.max(...upper_bound_repetition_medians_ms) -
        Math.min(...upper_bound_repetition_medians_ms),
    );
    const estimated_window_transfer_cost_ms = baseline_median_ms - upper_bound_median_ms;
    const cross_variant_spread_ms = Math.abs(estimated_window_transfer_cost_ms);
    return {
      rows,
      baselineRepetitionMediansMs: baseline_repetition_medians_ms,
      upperBoundRepetitionMediansMs: upper_bound_repetition_medians_ms,
      baselineMedianMs: baseline_median_ms,
      upperBoundMedianMs: upper_bound_median_ms,
      estimatedWindowTransferCostMs: estimated_window_transfer_cost_ms,
      crossVariantSpreadMs: cross_variant_spread_ms,
      maximumWithinVariantSpreadMs: maximum_within_variant_spread_ms,
      resolved: cross_variant_spread_ms > maximum_within_variant_spread_ms,
    };
  });
}

export function parseRenderArtifact(
  value: unknown,
  options: ParseRenderOptions = {},
): RenderBenchmarkArtifact {
  const file = options.file ?? "render artifact";
  checkEvidence<RenderBenchmarkArtifact>(RENDER_ARTIFACT, value, file);
  const { metadata, config, results, completeness } = value;
  if (options.expectedRunId !== undefined && value.runId !== options.expectedRunId) {
    throw evidenceError(
      file,
      "runId",
      `is a stale render result: expected run ${options.expectedRunId}, observed ${value.runId}`,
    );
  }
  if (
    options.maxAgeMs !== undefined &&
    (options.nowMs ?? Date.now()) - Date.parse(metadata.timestamp) > options.maxAgeMs
  ) {
    throw evidenceError(file, "metadata.timestamp", "is a stale render result timestamp");
  }
  if (metadata.engineOrder.length !== metadata.rounds) {
    throw evidenceError(file, "metadata.engineOrder", "must hold one order per round");
  }
  const configured_window_transfer_scenarios = config.scenarios.filter((scenario) =>
    WINDOW_TRANSFER_SCENARIO_IDS.includes(scenario as WindowTransferScenarioId),
  );
  if (configured_window_transfer_scenarios.length === 0) {
    if (metadata.windowTransferScenarioOrder !== undefined) {
      throw evidenceError(
        file,
        "metadata.windowTransferScenarioOrder",
        "is reserved for the diagnostic pair",
      );
    }
  } else {
    if (configured_window_transfer_scenarios.length !== WINDOW_TRANSFER_SCENARIO_IDS.length) {
      throw evidenceError(
        file,
        "config.scenarios",
        "must run the window-transfer baseline and upper bound together",
      );
    }
    if (config.engines.length !== 1 || config.engines[0] !== "sheetwrite") {
      throw evidenceError(file, "config.engines", "must be only sheetwrite for window transfer");
    }
    const expected_order = counterbalancedOrder(
      WINDOW_TRANSFER_SCENARIO_IDS,
      metadata.rounds,
      WINDOW_TRANSFER_ORDER_SEED,
    );
    if (JSON.stringify(metadata.windowTransferScenarioOrder) !== JSON.stringify(expected_order)) {
      throw evidenceError(
        file,
        "metadata.windowTransferScenarioOrder",
        "is not the required counterbalance",
      );
    }
  }
  for (const [round, order] of metadata.engineOrder.entries()) {
    if (
      order.length !== config.engines.length ||
      config.engines.some((engine) => !order.includes(engine))
    ) {
      throw evidenceError(
        file,
        `metadata.engineOrder[${round}]`,
        "must order the configured engines",
      );
    }
  }
  for (const rows of config.rows) {
    if (metadata.datasetHashes[String(rows)] === undefined) {
      throw evidenceError(file, "metadata.datasetHashes", `is missing ${rows}`);
    }
  }
  for (const [index, attempt] of metadata.launchAttempts.entries()) {
    if (attempt.success !== (attempt.errorClass === null && attempt.message === null)) {
      throw evidenceError(
        file,
        `metadata.launchAttempts[${index}]`,
        "success and error fields disagree",
      );
    }
  }
  for (const [index, result] of results.entries()) {
    const field = `results[${index}]`;
    check_scenario(result, metadata.measuredSamples, metadata.minimumSampleDurationMs, file, field);
    if (result.runId !== value.runId) {
      throw evidenceError(file, `${field}.runId`, "is a stale scenario run ID");
    }
  }
  for (let round = 1; round <= metadata.rounds; round++) {
    for (const engine of config.engines) {
      for (const rows of config.rows) {
        const attempts = metadata.launchAttempts.filter(
          (attempt) =>
            attempt.round === round && attempt.engine === engine && attempt.rows === rows,
        );
        const browser_process = `round ${round}, ${engine}, ${rows} rows`;
        if (attempts.length === 0 || attempts.length > RENDER_MAX_LAUNCH_ATTEMPTS) {
          throw evidenceError(
            file,
            "metadata.launchAttempts",
            `must record 1-${RENDER_MAX_LAUNCH_ATTEMPTS} attempts for ${browser_process}`,
          );
        }
        if (
          attempts.some((attempt, index) => attempt.attempt !== index + 1) ||
          attempts.slice(0, -1).some((attempt) => attempt.success)
        ) {
          throw evidenceError(
            file,
            "metadata.launchAttempts",
            `must count up to the first success for ${browser_process}`,
          );
        }
        if (attempts.at(-1)?.success !== true) {
          const combination = results.filter(
            (result) => result.round === round && result.engine === engine && result.rows === rows,
          );
          if (
            combination.length !== config.scenarios.length ||
            combination.some((result) => result.status !== "failed" || result.stage !== "launch")
          ) {
            throw evidenceError(
              file,
              "results",
              `must keep the exhausted launch failure of ${browser_process}`,
            );
          }
        }
      }
    }
  }
  const actual_completeness = summarizeCompleteness(config, metadata.rounds, results);
  for (const field of Object.keys(actual_completeness) as (keyof CompletenessSummary)[]) {
    if (JSON.stringify(completeness[field]) !== JSON.stringify(actual_completeness[field])) {
      throw evidenceError(file, `completeness.${field}`, "does not match the results");
    }
  }
  if (!completeness.complete) {
    throw evidenceError(file, "completeness", "render artifact matrix is incomplete or duplicated");
  }
  if (completeness.successful && configured_window_transfer_scenarios.length > 0) {
    summarizeWindowTransferComparisons(value);
  }
  return value;
}

export function parseRenderArtifactJson(
  json: string,
  options: ParseRenderOptions = {},
): RenderBenchmarkArtifact {
  return parseRenderArtifact(JSON.parse(json) as unknown, options);
}

function escape_markdown(value: string): string {
  return value.replaceAll("|", "\\|").replaceAll("\n", " ");
}

function format_ms(value: number): string {
  if (value >= 100) return value.toFixed(1);
  if (value >= 1) return value.toFixed(3);
  return value.toFixed(5);
}

export function renderBenchmarkMarkdown(value: RenderBenchmarkArtifact): string {
  const artifact = parseRenderArtifact(value);
  const lines: string[] = [
    "# Auditable render benchmark",
    "",
    `Protocol version: **${artifact.protocolVersion}**  `,
    `Run ID: \`${artifact.runId}\`  `,
    `Matrix: **${artifact.completeness.successful ? "complete and successful" : "complete with structured failures"}**`,
    "",
  ];
  if (!artifact.completeness.successful) {
    lines.push(
      "> Comparative headline ratios are intentionally omitted because one or more cells failed.",
      "",
    );
  }
  lines.push(
    "## Environment",
    "",
    "| Field | Value |",
    "|:--|:--|",
    `| Commit | \`${escape_markdown(artifact.metadata.commit)}\` (${artifact.metadata.dirty ? "dirty" : "clean"}) |`,
    `| Timestamp | ${artifact.metadata.timestamp} |`,
    `| Runtime | Bun ${escape_markdown(artifact.metadata.bunVersion)}; Node ${escape_markdown(artifact.metadata.nodeVersion)} |`,
    `| Browser | ${escape_markdown(artifact.metadata.browserVersion)} |`,
    `| OS / arch | ${escape_markdown(artifact.metadata.os)} / ${escape_markdown(artifact.metadata.arch)} |`,
    `| CPU | ${escape_markdown(artifact.metadata.cpu)} |`,
    `| Engines | Sheetwrite ${escape_markdown(artifact.metadata.engineVersions.sheetwrite)}; Handsontable ${escape_markdown(artifact.metadata.engineVersions.handsontable)} |`,
    `| Dataset | seed ${artifact.metadata.datasetSeed}; ${Object.entries(
      artifact.metadata.datasetHashes,
    )
      .map(([rows, hash]) => `${Number(rows).toLocaleString("en-US")} rows = \`${hash}\``)
      .join("; ")} |`,
    `| Viewport | ${artifact.metadata.viewport.width} × ${artifact.metadata.viewport.height} |`,
    `| Sampling | ${artifact.metadata.warmupSamples} excluded warmup aggregate(s), ${artifact.metadata.measuredSamples} measured aggregate(s), minimum ${artifact.metadata.minimumSampleDurationMs} ms each |`,
    `| Counterbalance | seed ${artifact.metadata.orderSeed}; ${artifact.metadata.engineOrder
      .map((order, index) => `round ${index + 1}: ${order.join(" → ")}`)
      .join("; ")} |`,
    `| Browser launches | ${artifact.metadata.launchAttempts.length} attempt(s); ${artifact.metadata.launchAttempts.filter((attempt) => !attempt.success).length} failed attempt(s), all recorded in raw JSON |`,
    "",
    "Every cell below is linked to the raw JSON. Timings are per logical operation and use every measured sample; p95 is linearly interpolated and MAD is the median absolute deviation. Setup, cleanup, and declared warmups are excluded.",
    "",
    "## Results",
    "",
    "| round | rows | scenario / raw identity | Sheetwrite | Handsontable |",
    "|---:|---:|:--|:--|:--|",
  );

  const by_key = new Map(artifact.results.map((result) => [renderMatrixKey(result), result]));
  for (let round = 1; round <= artifact.metadata.rounds; round++) {
    for (const rows of artifact.config.rows) {
      for (const scenario_id of artifact.config.scenarios) {
        const cells = artifact.config.engines.map((engine) => {
          const identity: ScenarioIdentity = {
            runId: artifact.runId,
            round,
            engine,
            rows,
            scenarioId: scenario_id,
            group: scenarioGroup(scenario_id),
          };
          const result = by_key.get(renderMatrixKey(identity));
          if (!result) return "**INCOMPLETE — missing cell**";
          if (result.status === "failed") {
            return `**FAILED (${result.stage})** — ${escape_markdown(result.errorClass)}: ${escape_markdown(result.message)}`;
          }
          const transfer = result.windowTransfer;
          const transfer_evidence =
            transfer === undefined
              ? ""
              : `; validity ${result.dataValidity}; copied/frame ${transfer.copiedBytesPerLogicalFrame.toFixed(3)} B; allocations/frame ${transfer.outputAllocationEventsPerLogicalFrame.toFixed(3)}; copied/read ${transfer.copiedBytesPerLogicalRead === null ? "n/a" : `${transfer.copiedBytesPerLogicalRead.toFixed(3)} B`}; allocations/read ${transfer.outputAllocationEventsPerLogicalRead === null ? "n/a" : transfer.outputAllocationEventsPerLogicalRead.toFixed(3)}`;
          return `median ${format_ms(result.medianMs)} ms; p95 ${format_ms(result.p95Ms)}; MAD ${format_ms(result.madMs)}; ${result.rawSamples.length} samples / ${result.operationCount} ops${transfer_evidence}`;
        });
        const identity_label = `r${round}-${rows}-${scenario_id}`;
        lines.push(
          `| ${round} | ${rows.toLocaleString("en-US")} | [\`${escape_markdown(identity_label)}\`](./render-results.json) | ${cells.join(" | ")} |`,
        );
      }
    }
  }

  if (
    artifact.completeness.successful &&
    WINDOW_TRANSFER_SCENARIO_IDS.every((scenario) => artifact.config.scenarios.includes(scenario))
  ) {
    lines.push(
      "",
      "## Visible-window transfer diagnostic",
      "",
      "> The reuse upper bound deliberately paints a prior decoded view. Its pixels/data are invalid and it is not a product-valid rendering result.",
      "",
      `Counterbalanced scenario order: ${artifact.metadata.windowTransferScenarioOrder
        ?.map((order, index) => `round ${index + 1}: ${order.join(" → ")}`)
        .join("; ")}`,
      "",
      "| rows | baseline repetition medians | upper-bound repetition medians | estimated transfer cost | cross-variant spread | maximum within-variant spread | resolution |",
      "|---:|:--|:--|---:|---:|---:|:--|",
    );
    for (const comparison of summarizeWindowTransferComparisons(artifact)) {
      lines.push(
        `| ${comparison.rows.toLocaleString("en-US")} | ${comparison.baselineRepetitionMediansMs.map(format_ms).join(", ")} ms | ${comparison.upperBoundRepetitionMediansMs.map(format_ms).join(", ")} ms | ${format_ms(comparison.estimatedWindowTransferCostMs)} ms | ${format_ms(comparison.crossVariantSpreadMs)} ms | ${format_ms(comparison.maximumWithinVariantSpreadMs)} ms | ${comparison.resolved ? "resolved" : "unresolved"} |`,
      );
    }
  }

  lines.push("", "## Reproduce", "");
  for (const command of artifact.reproductionCommands) lines.push(`- \`${command}\``);
  lines.push(
    "",
    "The JSON artifact is authoritative. This Markdown file is generated from it and must not be edited by hand.",
    "",
  );
  return lines.join("\n");
}
