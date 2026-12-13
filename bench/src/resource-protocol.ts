import {
  assertRuntimeResourceSnapshot,
  RUNTIME_RESOURCE_SCHEMA_VERSION,
  type RuntimeResourceOperation,
  type RuntimeResourcePhase,
  type RuntimeResourcePhaseDelta,
  type RuntimeResourceSnapshot,
  type TransientResourcePeak,
} from "@sheetwrite/core";

import {
  asserted,
  checkEvidence,
  COUNT,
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
} from "./evidence-schema.js";
import type { BenchmarkMode } from "./gate-protocol.js";

export const RESOURCE_BENCHMARK_SCHEMA_VERSION = 1 as const;
export const RESOURCE_FULL_SCENARIOS = [
  "dense-ingest",
  "paged-startup",
  "first-page",
  "deep-jump",
  "dirty-edit-clear",
  "formula-recompute",
  "exact-auto-fit",
  "export",
  "snapshot",
  "sort-filter-refusal",
  "teardown",
] as const;
export const RESOURCE_SMOKE_SCENARIOS = [
  "dense-ingest",
  "paged-startup",
  "first-page",
  "dirty-edit-clear",
  "teardown",
] as const satisfies readonly ResourceScenarioId[];

export type ResourceScenarioId = (typeof RESOURCE_FULL_SCENARIOS)[number];
type ResourceAdmissionRule =
  | "settled-owner-share"
  | "capacity-slack"
  | "transient-peak"
  | "boundary-amplification"
  | "timing-profile";

export interface ResourceScenarioResult {
  readonly id: ResourceScenarioId;
  readonly operation: RuntimeResourceOperation;
  readonly durationMs: number;
  readonly phases: Readonly<Partial<Record<RuntimeResourcePhase, RuntimeResourceSnapshot>>>;
  readonly deltas: readonly RuntimeResourcePhaseDelta[];
  readonly transientPeaks: readonly TransientResourcePeak[];
  readonly sentinel: string;
}

export interface ResourceOptimizationEvidence {
  readonly owner: string;
  readonly scenario: ResourceScenarioId;
  readonly admissionRule: ResourceAdmissionRule;
  readonly observed: number;
  readonly threshold: number;
  readonly unit: "ratio" | "bytes" | "calls" | "milliseconds";
  readonly before: number;
  readonly timingBeforeMs: number;
  readonly timingAfterMs: number;
  readonly after: number;
  readonly budgetBefore: number;
  readonly budgetAfter: number;
  readonly profileArtifact: string | null;
}

export interface ResourceBenchmarkArtifact {
  readonly schemaVersion: typeof RESOURCE_BENCHMARK_SCHEMA_VERSION;
  readonly resourceSchemaVersion: typeof RUNTIME_RESOURCE_SCHEMA_VERSION;
  readonly mode: BenchmarkMode;
  readonly provenance: {
    readonly commit: string;
    readonly runtime: string;
    readonly forcedGcCheckpoints: readonly RuntimeResourcePhase[];
  };
  readonly scenarios: readonly ResourceScenarioResult[];
  readonly optimizations: readonly ResourceOptimizationEvidence[];
}

const OPERATION_BY_SCENARIO: Record<ResourceScenarioId, RuntimeResourceOperation> = {
  "dense-ingest": "ingest",
  "paged-startup": "startup",
  "first-page": "ingest",
  "deep-jump": "scroll",
  "dirty-edit-clear": "dirty-clear",
  "formula-recompute": "formula-recompute",
  "exact-auto-fit": "auto-fit",
  export: "export",
  snapshot: "snapshot",
  "sort-filter-refusal": "scroll",
  teardown: "teardown",
};

const PHASES = ["before", "peak", "settled", "after-destroy"] as const;
const SNAPSHOT = asserted((value) =>
  assertRuntimeResourceSnapshot(value as RuntimeResourceSnapshot),
);
const SCENARIO = object({
  id: oneOf(RESOURCE_FULL_SCENARIOS),
  operation: text(),
  durationMs: NON_NEGATIVE,
  phases: object({
    before: SNAPSHOT,
    peak: SNAPSHOT,
    settled: SNAPSHOT,
    "after-destroy": optional(SNAPSHOT),
  }),
  deltas: list(
    object({
      schemaVersion: literal(RUNTIME_RESOURCE_SCHEMA_VERSION),
      operation: text(),
      from: oneOf(PHASES),
      to: oneOf(PHASES),
      owners: list(
        object({
          owner: text(),
          logicalBytes: number({ integer: true }),
          allocatedBytes: number({ integer: true }),
          entries: number({ integer: true }),
        }),
      ),
      runtime: object({
        usedJSHeapSize: nullable(number()),
        arrayBufferBytes: nullable(number()),
        externalBytes: nullable(number()),
        browserBackingStoreBytes: nullable(number()),
      }),
    }),
  ),
  transientPeaks: list(
    object({
      owner: text(),
      peakBytes: COUNT,
      allocations: COUNT,
      measurement: literal("instrumented-operation-peak"),
    }),
    { uniqueBy: (peak: TransientResourcePeak) => peak.owner },
  ),
  sentinel: text(),
});
const OPTIMIZATION = object({
  owner: text(),
  scenario: oneOf(RESOURCE_FULL_SCENARIOS),
  admissionRule: oneOf([
    "settled-owner-share",
    "capacity-slack",
    "transient-peak",
    "boundary-amplification",
    "timing-profile",
  ] satisfies ResourceAdmissionRule[]),
  observed: number(),
  threshold: number(),
  unit: oneOf(["ratio", "bytes", "calls", "milliseconds"]),
  before: COUNT,
  timingBeforeMs: NON_NEGATIVE,
  timingAfterMs: NON_NEGATIVE,
  after: COUNT,
  budgetBefore: number({ integer: true }),
  budgetAfter: number({ integer: true }),
  profileArtifact: nullable(text()),
});
const RESOURCE_ARTIFACT = object({
  schemaVersion: literal(RESOURCE_BENCHMARK_SCHEMA_VERSION),
  resourceSchemaVersion: literal(RUNTIME_RESOURCE_SCHEMA_VERSION),
  mode: oneOf(["full", "smoke"]),
  provenance: object({
    commit: text(),
    runtime: text(),
    forcedGcCheckpoints: refine(
      list(oneOf(PHASES)),
      (value) => (value as string[]).includes("settled"),
      "must include the settled checkpoint",
    ),
  }),
  scenarios: list(SCENARIO, { uniqueBy: (scenario: ResourceScenarioResult) => scenario.id }),
  optimizations: list(OPTIMIZATION, {
    uniqueBy: (optimization: ResourceOptimizationEvidence) => optimization.owner,
  }),
});

export function validateResourceBenchmark(
  value: unknown,
  expectedMode: BenchmarkMode,
  file = "bench/results/resource-results.json",
): asserts value is ResourceBenchmarkArtifact {
  checkEvidence<ResourceBenchmarkArtifact>(RESOURCE_ARTIFACT, value, file);
  if (value.mode !== expectedMode) throw evidenceError(file, "mode", `must be ${expectedMode}`);

  const measured = new Set<ResourceScenarioId>();
  for (const [index, scenario] of value.scenarios.entries()) {
    const field = `scenarios[${index}]`;
    measured.add(scenario.id);
    if (scenario.operation !== OPERATION_BY_SCENARIO[scenario.id]) {
      throw evidenceError(
        file,
        `${field}.operation`,
        `must be ${OPERATION_BY_SCENARIO[scenario.id]}`,
      );
    }
    for (const [phase, snapshot] of Object.entries(scenario.phases)) {
      if (snapshot.operation !== scenario.operation || snapshot.phase !== phase) {
        throw evidenceError(file, `${field}.phases.${phase}`, "names another operation or phase");
      }
    }
    if ((scenario.id === "teardown") !== (scenario.phases["after-destroy"] !== undefined)) {
      throw evidenceError(file, `${field}.phases`, "has after-destroy for teardown only");
    }
    if (scenario.id === "formula-recompute" && scenario.transientPeaks.length === 0) {
      throw evidenceError(file, `${field}.transientPeaks`, "must account the transient matrices");
    }
    for (const [delta_index, delta] of scenario.deltas.entries()) {
      if (delta.operation !== scenario.operation) {
        throw evidenceError(
          file,
          `${field}.deltas[${delta_index}].operation`,
          `must be ${scenario.operation}`,
        );
      }
    }
  }
  const expected = expectedMode === "full" ? RESOURCE_FULL_SCENARIOS : RESOURCE_SMOKE_SCENARIOS;
  for (const id of expected) {
    if (!measured.has(id))
      throw evidenceError(file, "scenarios", `missing resource scenario ${id}`);
  }
  if (measured.size !== expected.length) {
    throw evidenceError(file, "scenarios", `must be exactly the ${expectedMode} scenarios`);
  }

  for (const [index, optimization] of value.optimizations.entries()) {
    const field = `optimizations[${index}]`;
    if (!measured.has(optimization.scenario)) {
      throw evidenceError(file, `${field}.scenario`, "was not measured");
    }
    if (optimization.observed <= optimization.threshold) {
      throw evidenceError(file, `${field}.observed`, "did not cross its admission threshold");
    }
    if (optimization.after >= optimization.before) {
      throw evidenceError(file, `${field}.after`, "lacks a lower before/after measurement");
    }
    if (
      optimization.budgetAfter < optimization.after ||
      optimization.budgetAfter >= optimization.budgetBefore
    ) {
      throw evidenceError(
        file,
        `${field}.budgetAfter`,
        "budget was not lowered around the measured result",
      );
    }
    if (optimization.admissionRule === "timing-profile" && optimization.profileArtifact === null) {
      throw evidenceError(
        file,
        `${field}.profileArtifact`,
        "timing admission requires a CPU profile",
      );
    }
  }
}
