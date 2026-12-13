import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { isAbsolute, relative, resolve } from "node:path";

import { optionValue } from "./cli-options.js";
import {
  checkEvidence,
  COUNT,
  evidenceError,
  GIT_SHA,
  list,
  literal,
  nullable,
  number,
  object,
  oneOf,
  refine,
  SHA256,
  type Shape,
  text,
} from "./evidence-schema.js";
import { quantile } from "./stats.js";

const MATCHED_FORMULA_EVIDENCE_VERSION = 1 as const;
const MATCHED_FORMULA_PROTOCOL = "formula-corrected-baseline-matched-v1" as const;
const MATCHED_BOOTSTRAP_RESAMPLES = 100_000 as const;
const MATCHED_BOOTSTRAP_SEED = 0x5eed as const;
const MATCHED_CONFIDENCE = 0.95 as const;
const MATCHED_ROUNDS = 20;
const MATCHED_STATISTIC = "candidate percentile / baseline percentile - 1, expressed as percent";
const MATCHED_PAIRING =
  "paired alternating rounds; bootstrap resamples whole rounds with replacement";
const REPOSITORY_ROOT = new URL("../..", import.meta.url).pathname;

const WORKLOADS = [
  "independent-parse-load/1000",
  "error-propagation/1000",
  "scalar-edit-affects-1000/1000",
  "shared-range-edit/1000",
  "removed-sheet-ref/1000",
  "wide-fan-out-edit/1000",
  "wide-fan-out-edit/100000",
] as const;
const ALLOCATION_FIELDS = [
  "allocationAvailable",
  "retainedBytes",
  "retainedDeltaBytes",
  "peakTransientBytes",
  "transientAllocations",
] as const;
type Workload = (typeof WORKLOADS)[number];
const SIDES = ["baseline", "post94"] as const;
type Side = (typeof SIDES)[number];
type RawSample = {
  ms: number;
  allocationAvailable: boolean;
  retainedBytes: number | null;
  retainedDeltaBytes: number | null;
  peakTransientBytes: number | null;
  transientAllocations: number | null;
};
type RawRound = {
  round: number;
  order: Side[];
  samples: Record<Workload, Record<Side, RawSample>>;
};
export type MatchedRawArtifact = {
  protocol: typeof MATCHED_FORMULA_PROTOCOL;
  harnessSha256: string;
  sides: Record<Side, { commit: string; pkg: string }>;
  releaseBuild: Record<string, unknown>;
  controls: Record<string, unknown>;
  workloadBoundaries: Record<string, string>;
  rounds: RawRound[];
};
type Percentile = { value: number; ciPct: [number, number] };
type WorkloadEvidence = {
  raw: { baselineMs: number[]; candidateMs: number[] };
  median: Percentile;
  p95: Percentile;
  allocation: { exact: true };
};
export type MatchedFormulaEvidence = {
  evidenceVersion: typeof MATCHED_FORMULA_EVIDENCE_VERSION;
  protocol: typeof MATCHED_FORMULA_PROTOCOL;
  candidateCommit: string;
  baselineCommit: string;
  harnessSha256: string;
  rawArtifactSha256: string;
  wasmSha256: { baseline: string; candidate: string };
  releaseBuild: Record<string, unknown>;
  controls: Record<string, unknown>;
  workloadBoundaries: Record<string, string>;
  bootstrap: {
    resamples: number;
    seed: number;
    confidence: number;
    statistic: string;
    pairing: string;
  };
  rounds: RawRound[];
  workloads: Record<Workload, WorkloadEvidence>;
  gates: { passed: boolean; failures: string[]; allocationEquality: true };
};
type BuildOptions = {
  baselineWasmSha256: string;
  candidateWasmSha256: string;
  harnessSha256: string;
  rawArtifactSha256: string;
};

function per_workload(shape: Shape): Shape {
  return object(Object.fromEntries(WORKLOADS.map((workload) => [workload, shape])));
}
const RAW_SAMPLE = object({
  ms: number(),
  allocationAvailable: literal(true),
  retainedBytes: nullable(number()),
  retainedDeltaBytes: nullable(number()),
  peakTransientBytes: nullable(number()),
  transientAllocations: nullable(number()),
});
const ROUNDS = list(
  object({
    round: COUNT,
    order: list(oneOf(SIDES), { length: SIDES.length }),
    samples: per_workload(object({ baseline: RAW_SAMPLE, post94: RAW_SAMPLE })),
  }),
  { length: MATCHED_ROUNDS },
);
const RELEASE_BUILD = object({
  rust: literal("opt-level=3,lto=fat,codegen-units=1"),
  wasmOpt: literal("-O3"),
  bun: text(),
});
const CONTROLS = object({
  cpuAffinity: literal([12]),
  concurrency: literal(1),
  warmupsPerSidePerWorkload: literal(1),
  alternatingPairs: literal(MATCHED_ROUNDS),
  platformProfile: literal("performance"),
  governor: literal("powersave"),
  energyPerformancePreference: literal("performance"),
});
const RAW_SIDE = object({
  commit: GIT_SHA,
  pkg: refine(
    text(),
    (value) => !isAbsolute(value as string),
    "must be relative to the checkout root",
  ),
});
const RAW_ARTIFACT = object({
  protocol: literal(MATCHED_FORMULA_PROTOCOL),
  harnessSha256: SHA256,
  sides: object({ baseline: RAW_SIDE, post94: RAW_SIDE }),
  releaseBuild: RELEASE_BUILD,
  controls: CONTROLS,
  workloadBoundaries: per_workload(text()),
  rounds: ROUNDS,
});
const PERCENTILE = object({ value: number(), ciPct: list(number(), { length: 2 }) });
const MATCHED_EVIDENCE = object({
  evidenceVersion: literal(MATCHED_FORMULA_EVIDENCE_VERSION),
  protocol: literal(MATCHED_FORMULA_PROTOCOL),
  candidateCommit: GIT_SHA,
  baselineCommit: GIT_SHA,
  harnessSha256: SHA256,
  rawArtifactSha256: SHA256,
  wasmSha256: object({ baseline: SHA256, candidate: SHA256 }),
  releaseBuild: RELEASE_BUILD,
  controls: CONTROLS,
  workloadBoundaries: per_workload(text()),
  bootstrap: object({
    resamples: literal(MATCHED_BOOTSTRAP_RESAMPLES),
    seed: literal(MATCHED_BOOTSTRAP_SEED),
    confidence: literal(MATCHED_CONFIDENCE),
    statistic: literal(MATCHED_STATISTIC),
    pairing: literal(MATCHED_PAIRING),
  }),
  rounds: ROUNDS,
  workloads: per_workload(
    object({
      raw: object({
        baselineMs: list(number(), { length: MATCHED_ROUNDS }),
        candidateMs: list(number(), { length: MATCHED_ROUNDS }),
      }),
      median: PERCENTILE,
      p95: PERCENTILE,
      allocation: object({ exact: literal(true) }),
    }),
  ),
  gates: object({
    passed: literal(true),
    failures: list(text(), { length: 0 }),
    allocationEquality: literal(true),
  }),
});

function delta(before: readonly number[], after: readonly number[], p: number): number {
  return (quantile(after, p) / quantile(before, p) - 1) * 100;
}
function next_random(state: { value: number }): number {
  state.value ^= state.value << 13;
  state.value ^= state.value >>> 17;
  state.value ^= state.value << 5;
  return state.value >>> 0;
}
function bootstrap(
  before: number[],
  after: number[],
  resamples: number,
  seed: number,
  p: number,
): Percentile {
  const estimates = new Array<number>(resamples);
  const sampled_before = new Array<number>(before.length);
  const sampled_after = new Array<number>(after.length);
  const state = { value: seed >>> 0 || 1 };
  for (let sample = 0; sample < resamples; sample++) {
    for (let index = 0; index < before.length; index++) {
      const picked = next_random(state) % before.length;
      sampled_before[index] = before[picked]!;
      sampled_after[index] = after[picked]!;
    }
    estimates[sample] = delta(sampled_before, sampled_after, p);
  }
  return {
    value: delta(before, after, p),
    ciPct: [quantile(estimates, 0.025), quantile(estimates, 0.975)],
  };
}
function sha256(path: string): string {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}
function exact_allocation(before: RawSample, after: RawSample): boolean {
  return ALLOCATION_FIELDS.every((field) => before[field] === after[field]);
}
/** The rules across rounds that the shapes cannot state; the raw artifact and the evidence share them. */
function check_rounds(file: string, commits: Record<Side, string>, rounds: RawRound[]): void {
  if (commits.baseline === commits.post94) {
    throw evidenceError(file, "commits", "must name two different commits");
  }
  for (const [round_index, round] of rounds.entries()) {
    const field = `rounds[${round_index}]`;
    if (round.round !== round_index + 1) {
      throw evidenceError(file, `${field}.round`, `must be ${round_index + 1}`);
    }
    const expected_order: Side[] = round_index % 2 === 0 ? [...SIDES] : [...SIDES].reverse();
    if (JSON.stringify(round.order) !== JSON.stringify(expected_order)) {
      throw evidenceError(file, `${field}.order`, `must alternate: ${expected_order.join(", ")}`);
    }
    for (const workload of WORKLOADS) {
      if (!exact_allocation(round.samples[workload].baseline, round.samples[workload].post94)) {
        throw evidenceError(
          file,
          `${field}.samples.${workload}`,
          "allocation differs between the sides",
        );
      }
    }
  }
}
function check_raw(raw: unknown, file: string): asserts raw is MatchedRawArtifact {
  checkEvidence<MatchedRawArtifact>(RAW_ARTIFACT, raw, file);
  check_rounds(
    file,
    { baseline: raw.sides.baseline.commit, post94: raw.sides.post94.commit },
    raw.rounds,
  );
}
export function buildMatchedEvidence(
  raw: MatchedRawArtifact,
  options: BuildOptions,
  rawFile = "bench/results/formula-regression-raw.json",
): MatchedFormulaEvidence {
  check_raw(raw, rawFile);
  const resamples = MATCHED_BOOTSTRAP_RESAMPLES;
  const seed = MATCHED_BOOTSTRAP_SEED;
  if (raw.harnessSha256 !== options.harnessSha256) {
    throw evidenceError(rawFile, "harnessSha256", "does not match the harness source");
  }
  const workloads = {} as Record<Workload, WorkloadEvidence>;
  const failures: string[] = [];
  for (const workload of WORKLOADS) {
    const baseline_ms = raw.rounds.map((round) => round.samples[workload].baseline.ms);
    const candidate_ms = raw.rounds.map((round) => round.samples[workload].post94.ms);
    const median = bootstrap(baseline_ms, candidate_ms, resamples, seed ^ workload.length, 0.5);
    const p95 = bootstrap(baseline_ms, candidate_ms, resamples, seed ^ workload.length, 0.95);
    workloads[workload] = {
      raw: { baselineMs: baseline_ms, candidateMs: candidate_ms },
      median,
      p95,
      allocation: { exact: true },
    };
    if (median.ciPct[0] > 0) failures.push(`${workload}: median CI indicates regression`);
    if (p95.ciPct[0] > 0) failures.push(`${workload}: p95 CI indicates regression`);
  }
  const evidence: MatchedFormulaEvidence = {
    evidenceVersion: MATCHED_FORMULA_EVIDENCE_VERSION,
    protocol: MATCHED_FORMULA_PROTOCOL,
    candidateCommit: raw.sides.post94.commit,
    baselineCommit: raw.sides.baseline.commit,
    harnessSha256: options.harnessSha256,
    rawArtifactSha256: options.rawArtifactSha256,
    wasmSha256: { baseline: options.baselineWasmSha256, candidate: options.candidateWasmSha256 },
    releaseBuild: raw.releaseBuild,
    controls: raw.controls,
    workloadBoundaries: raw.workloadBoundaries,
    bootstrap: {
      resamples,
      seed,
      confidence: MATCHED_CONFIDENCE,
      statistic: MATCHED_STATISTIC,
      pairing: MATCHED_PAIRING,
    },
    rounds: raw.rounds,
    workloads,
    gates: { passed: failures.length === 0, failures, allocationEquality: true },
  };
  validateMatchedEvidence(evidence);
  return evidence;
}
export function validateMatchedEvidence(
  evidence: unknown,
  expectedProvenance?: { rawArtifactSha256?: string; harnessSha256?: string },
  file = "bench/results/formula-regression-results.json",
): asserts evidence is MatchedFormulaEvidence {
  checkEvidence<MatchedFormulaEvidence>(MATCHED_EVIDENCE, evidence, file);
  for (const field of ["rawArtifactSha256", "harnessSha256"] as const) {
    const expected = expectedProvenance?.[field];
    if (expected !== undefined && evidence[field] !== expected) {
      throw evidenceError(file, field, `must be ${expected}`);
    }
  }
  check_rounds(
    file,
    { baseline: evidence.baselineCommit, post94: evidence.candidateCommit },
    evidence.rounds,
  );
  for (const workload of WORKLOADS) {
    const observed = evidence.workloads[workload];
    const field = `workloads.${workload}`;
    const expected_baseline = evidence.rounds.map((round) => round.samples[workload].baseline.ms);
    const expected_candidate = evidence.rounds.map((round) => round.samples[workload].post94.ms);
    if (
      JSON.stringify(observed.raw.baselineMs) !== JSON.stringify(expected_baseline) ||
      JSON.stringify(observed.raw.candidateMs) !== JSON.stringify(expected_candidate)
    ) {
      throw evidenceError(file, `${field}.raw`, "does not match the rounds");
    }
    const expected_median = bootstrap(
      expected_baseline,
      expected_candidate,
      evidence.bootstrap.resamples,
      evidence.bootstrap.seed ^ workload.length,
      0.5,
    );
    const expected_p95 = bootstrap(
      expected_baseline,
      expected_candidate,
      evidence.bootstrap.resamples,
      evidence.bootstrap.seed ^ workload.length,
      0.95,
    );
    if (
      JSON.stringify(observed.median) !== JSON.stringify(expected_median) ||
      JSON.stringify(observed.p95) !== JSON.stringify(expected_p95)
    ) {
      throw evidenceError(file, field, "bootstrap statistics do not match the rounds");
    }
    if (observed.median.ciPct[0] > 0 || observed.p95.ciPct[0] > 0) {
      throw evidenceError(file, field, "has a confidence interval above zero: a regression");
    }
  }
}
async function main(): Promise<void> {
  const args = process.argv.slice(2);
  const input = resolve(
    optionValue(args, "--input") ??
      new URL("../results/formula-regression-raw.json", import.meta.url).pathname,
  );
  const output = resolve(
    optionValue(args, "--output") ??
      new URL("../results/formula-regression-results.json", import.meta.url).pathname,
  );
  const harness = resolve(
    optionValue(args, "--harness") ??
      new URL("./matched-formula-harness.ts", import.meta.url).pathname,
  );
  // The raw artifact names each side's engine package relative to the
  // checkout that ran the harness; `--root` names that checkout here.
  const root = resolve(optionValue(args, "--root") ?? new URL("../..", import.meta.url).pathname);
  const raw_file = relative(REPOSITORY_ROOT, input);
  const raw: unknown = JSON.parse(readFileSync(input, "utf8"));
  check_raw(raw, raw_file);
  const evidence = buildMatchedEvidence(
    raw,
    {
      baselineWasmSha256: sha256(resolve(root, raw.sides.baseline.pkg, "sheetwrite_wasm_bg.wasm")),
      candidateWasmSha256: sha256(resolve(root, raw.sides.post94.pkg, "sheetwrite_wasm_bg.wasm")),
      harnessSha256: sha256(harness),
      rawArtifactSha256: sha256(input),
    },
    raw_file,
  );
  await Bun.write(output, `${JSON.stringify(evidence, null, 2)}\n`);
  console.log(
    JSON.stringify({ output, candidate: evidence.candidateCommit, passed: evidence.gates.passed }),
  );
}
if (import.meta.main) await main();
