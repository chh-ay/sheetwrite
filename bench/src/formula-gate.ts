import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { optionValue } from "./cli-options.js";
import { expectedFormulaWorkloadKeys, type FormulaGateCapture } from "./formula-bench.js";
import { COLD_FAMILY_CASES, type ColdFamilyResult } from "./formula-cold-family.js";
import {
  type EngineScenario,
  type FormulaMatrixScenario,
  MATRIX_SCENARIO,
  PRELOADED_FAMILIES,
} from "./formula-engine.js";
import { validateExactMatrix } from "./gate-protocol.js";
import { summarize, upperMedian } from "./stats.js";

/** The ratio limits below were measured at seven pairs; fewer pairs would make them too tight. */
const MINIMUM_PAIRS = 7;
const DEFAULT_PAIRS = MINIMUM_PAIRS;
const HARNESS_ROOT = new URL("../../", import.meta.url).pathname;
const HARNESS = new URL("./formula-bench.ts", import.meta.url).pathname;
const COLD_FAMILY_HARNESS = new URL("./formula-cold-family.ts", import.meta.url).pathname;
const GATE_SCENARIOS: readonly EngineScenario[] = ["resident", "primary", "cold-family"];
const ALLOCATION_ROW = ".allocation.";
const ENGINE_DIGEST = /^[0-9a-f]{64}$/u;

export interface FormulaGatePair {
  base: FormulaGateCapture;
  candidate: FormulaGateCapture;
}

/**
 * The highest median paired candidate/base ratio each row may reach at seven
 * pairs. 56 same-engine AB/BA pairs from eight gates on a shared machine, in
 * quiet and loaded windows, were resampled 20,000 times into seven-pair
 * medians. Each limit is `1 + 1.2 × (q99.9 − 1)`, at least 1.15, rounded up
 * to 0.05. bench/README.md lists the quantiles and the smallest regression
 * each row reliably fails.
 */
const MEASURED_RATIO_LIMITS: Readonly<Record<string, number>> = {
  "workload=independent-parse-load;size=1000": 1.55,
  "workload=independent-first-recompute;size=1000": 1.7,
  "workload=independent-parse-load;size=10000": 1.65,
  "workload=independent-first-recompute;size=10000": 1.3,
  "workload=independent-parse-load;size=100000": 1.2,
  "workload=independent-first-recompute;size=100000": 1.25,
  "workload=linear-chain;size=8": 1.45,
  "workload=linear-chain;size=16": 1.3,
  "workload=linear-chain;size=32": 1.3,
  "workload=linear-chain;size=64": 1.2,
  "workload=wide-fan-out-edit;size=1000": 1.25,
  "workload=wide-fan-out-edit;size=100000": 1.2,
  "workload=diamond-edit;size=32": 1.25,
  "workload=shared-range-edit;size=1000": 1.3,
  "workload=distinct-range-edit;size=1000": 1.3,
  "workload=cross-sheet-range-edit;size=1000": 1.3,
  "workload=scalar-edit-affects-0;size=1000": 1.35,
  "workload=scalar-edit-affects-1;size=1": 1.2,
  "workload=scalar-edit-affects-1000;size=1000": 1.25,
  "workload=scalar-edit-affects-100000;size=100000": 1.2,
  "workload=formula-constant-edit;size=100000": 1.25,
  "workload=topology-remove-add;size=10000": 1.2,
  "workload=cycles;size=1000": 1.25,
  "workload=removed-sheet-ref;size=1000": 1.3,
  "workload=error-propagation;size=1000": 1.2,
  "workload=criteria-range-edit;size=100000": 1.25,
  "workload=lookup-range-edit;size=100000": 1.2,
  // Rows without the 56-pair resampling above keep the 1.2 default.
  "workload=xlookup-mixed-exact;size=10000": 1.2,
  "workload=xlookup-mixed-exact;size=100000": 1.2,
  "workload=vlookup-many;size=1000": 1.15,
  "workload=vlookup-many-edit;size=1000": 1.15,
  "workload=vlookup-many-sorted;size=1000": 1.15,
  "workload=vlookup-many-sorted-edit;size=1000": 1.2,
  "workload=xlookup-many;size=1000": 1.2,
  "workload=xlookup-many-edit;size=1000": 1.25,
  "workload=xlookup-many-sorted;size=1000": 1.2,
  "workload=xlookup-many-sorted-edit;size=1000": 1.2,
  "workload=text-lookup-many;size=1000": 1.2,
  "workload=text-lookup-many-edit;size=1000": 1.15,
  "workload=text-lookup-many-sorted;size=1000": 1.2,
  "workload=text-lookup-many-sorted-edit;size=1000": 1.2,
  // Not yet resampled.
  "workload=paged-vlookup-many;size=1000": 1.2,
  "workload=paged-vlookup-many-edit;size=1000": 1.2,
  "workload=paged-xlookup-many;size=1000": 1.2,
  "workload=paged-xlookup-many-edit;size=1000": 1.2,
  "workload=spill-filter-resize;size=100000": 1.15,
  "workload=sumproduct-vector-edit;size=100000": 1.15,
  "workload=sumproduct-matrix-edit;size=100000": 1.15,
  "workload=criteria-multi-range-edit;size=100000": 1.15,
  "workload=sum-multi-range;size=100000": 1.15,
  "workload=sumifs-3-criteria;size=100000": 1.15,
  "workload=countif-100k;size=100000": 1.15,
  "workload=unicode-text-date-edit;size=1000": 1.15,
  "workload=percentile-covariance;size=100000": 1.15,
  "workload=let-reuse-edit;size=100000": 1.15,
  "workload=let-repeat;size=100000": 1.2,
  // Not yet resampled.
  "workload=let-many;size=10000": 1.2,
  "workload=let-many;size=100000": 1.2,
  "workload=round-many;size=10000": 1.2,
  "workload=round-many;size=100000": 1.2,
  "workload=concat-many;size=10000": 1.2,
  "workload=concat-many;size=100000": 1.2,
  "workload=offset-many;size=10000": 1.2,
  "workload=offset-many;size=100000": 1.2,
  "workload=indirect-many;size=10000": 1.2,
  "workload=indirect-many;size=100000": 1.2,
  "workload=let-calls;size=10000": 1.2,
  "workload=let-calls;size=100000": 1.2,
  "workload=name-define;size=10000": 1.2,
  "workload=name-define;size=100000": 1.2,
  "workload=name-define-unused;size=10000": 1.2,
  "workload=name-define-unused;size=100000": 1.2,
  "workload=row-insert-names;size=10000": 1.2,
  "workload=row-insert-names;size=100000": 1.2,
  "workload=table-append-row;size=10000": 1.2,
  "workload=table-append-row;size=100000": 1.2,
  "workload=sort-formula-column;size=10000": 1.2,
  "workload=sort-formula-column;size=100000": 1.2,
  "workload=cell-move-refs;size=10000": 1.2,
  "workload=cell-move-refs;size=100000": 1.2,
  "workload=parse-load-qualified;size=10000": 1.2,
  "workload=parse-load-qualified;size=100000": 1.2,
  "workload=parse-load-table;size=10000": 1.2,
  "workload=parse-load-table;size=100000": 1.2,
  "workload=memory-import;size=10000": 1.2,
  "workload=memory-import;size=100000": 1.2,
  "workload=paged-cell-reads;size=100000": 1.2,
  "workload=paged-insert-row;size=1000000": 1.2,
  "workload=paged-range-loaded;size=1000000": 1.2,
  "workload=paged-eviction;size=8192": 1.2,
  "workload=index-match-many;size=200": 1.2,
  "workload=rank-many;size=4000": 1.2,
  "workload=sort-unique-filter;size=100000": 1.2,
  "workload=subtotal-filtered;size=100000": 1.2,
  "workload=sort-mixed-blanks;size=10000": 1.2,
  "workload=sort-mixed-blanks;size=100000": 1.2,
  "workload=sort-rows-labels;size=100000": 1.2,
  "workload=sort-rows-numbers;size=4000": 1.2,
  "workload=sparse-page-write;size=100000": 1.2,
  "workload=history-diff;size=100000": 1.2,
  "workload=groupby-sum;size=100000": 1.2,
  "workload=pivotby-percentof;size=50000": 1.2,
  "workload=pivot-rebuild;size=100000": 1.2,
  "workload=getpivotdata-many;size=1000": 1.2,
  // Not yet resampled.
  "workload=getpivotdata-source-edit;size=1000": 1.2,
  "workload=analysis-calls;size=10000": 1.2,
  "workload=iterative-finance;size=1000": 1.15,
  "workload=incremental-dependency-closure-edit;size=100000": 1.15,
  "workload=spill-sequence-admission;size=100000": 1.15,
  // Not yet resampled.
  "workload=spill-filter-same-range;size=100000": 1.2,
  // Not yet resampled.
  "workload=conditional-format-window;size=10000": 1.2,
  "workload=conditional-format-window;size=100000": 1.2,
  "workload=take-sort-filter;size=100000": 1.2,
  // Resident scenario only. Not yet resampled.
  "workload=map-lambda;size=10000": 1.2,
  "workload=map-lambda;size=100000": 1.2,
  "workload=reduce-lambda;size=10000": 1.2,
  "workload=reduce-lambda;size=100000": 1.2,
  "workload=byrow-lambda;size=10000": 1.2,
  "workload=byrow-lambda;size=100000": 1.2,
  "workload=lambda-call;size=10000": 1.2,
  "workload=lambda-call;size=100000": 1.2,
  "workload=named-lambda;size=10000": 1.2,
  "workload=named-lambda;size=100000": 1.2,
  "workload=measure-pivot;size=10000": 1.2,
  "workload=measure-pivot;size=100000": 1.2,
};

export const FORMULA_RATIO_LIMITS: ReadonlyMap<string, number> = new Map(
  Object.entries(MEASURED_RATIO_LIMITS),
);
// The resident matrix holds every row of the primary one.
validateExactMatrix("formula gate ratio limits", expectedFormulaWorkloadKeys("full", "resident"), [
  ...FORMULA_RATIO_LIMITS.keys(),
]);

export interface FormulaTimingVerdict {
  key: string;
  baseMs: number;
  candidateMs: number;
  pairedRatio: number;
  ratioLimit: number;
  passed: boolean;
}

export interface FormulaByteVerdict {
  key: string;
  base: number;
  candidate: number;
  maximum: number;
  passed: boolean;
  acceptedReason?: string;
}

/** A row one side could not run, and the missing engine API that stopped it. */
export interface FormulaSkippedRow {
  key: string;
  side: keyof FormulaGatePair;
  reason: string;
}

export interface FormulaGateVerdict {
  passed: boolean;
  timings: FormulaTimingVerdict[];
  bytes: FormulaByteVerdict[];
  skipped: FormulaSkippedRow[];
}

export interface FormulaByteAcceptance {
  candidateEngineDigest: string;
  rows: { key: string; maximum: number; reason: string }[];
}

function median(samples: number[]): number {
  if (samples.some((sample) => !Number.isFinite(sample))) {
    throw new Error("Formula gate received a non-finite measurement");
  }
  return summarize(samples).median;
}

/**
 * Check that every capture covers the whole matrix and that neither engine
 * changed between captures. Returns the rows each side skipped.
 */
function validate_pairs(
  pairs: readonly FormulaGatePair[],
  scenario: FormulaMatrixScenario,
): FormulaSkippedRow[] {
  if (pairs.length < MINIMUM_PAIRS) {
    throw new Error(`Formula gate needs at least ${MINIMUM_PAIRS} pairs`);
  }
  const first = pairs[0];
  if (first === undefined) throw new Error("Formula gate has no pairs");

  const matrix = expectedFormulaWorkloadKeys("full", scenario);
  for (const [index, pair] of pairs.entries()) {
    for (const side of ["base", "candidate"] as const) {
      const capture = pair[side];
      if (!ENGINE_DIGEST.test(capture.engineDigest)) {
        throw new Error(`Formula gate ${side} capture has no engine digest`);
      }
      if (capture.engineDigest !== first[side].engineDigest) {
        throw new Error(`Formula gate ${side} engine changed during the comparison`);
      }
      validateExactMatrix(`formula gate pair ${index} ${side}`, matrix, [
        ...Object.keys(capture.timings),
        ...Object.keys(capture.skipped),
      ]);
    }
  }

  // A missing API is a property of the engine build, so the first capture of
  // each side names every row that side skips.
  return (["base", "candidate"] as const).flatMap((side) =>
    Object.entries(first[side].skipped).map(([key, reason]) => ({ key, side, reason })),
  );
}

function accepted_byte_rows(
  pairs: readonly FormulaGatePair[],
  byte_keys: ReadonlySet<string>,
  acceptance: FormulaByteAcceptance | undefined,
): Map<string, { maximum: number; reason: string }> {
  const accepted = new Map<string, { maximum: number; reason: string }>();
  if (acceptance === undefined) return accepted;

  if (
    !ENGINE_DIGEST.test(acceptance.candidateEngineDigest) ||
    pairs.some((pair) => pair.candidate.engineDigest !== acceptance.candidateEngineDigest) ||
    !Array.isArray(acceptance.rows) ||
    acceptance.rows.length === 0
  ) {
    throw new Error("Byte acceptance must name the exact candidate engine digest and list rows");
  }
  for (const row of acceptance.rows) {
    if (
      !byte_keys.has(row.key) ||
      accepted.has(row.key) ||
      !Number.isSafeInteger(row.maximum) ||
      row.maximum < 0 ||
      typeof row.reason !== "string" ||
      row.reason.trim().length === 0
    ) {
      throw new Error(`Invalid byte acceptance for ${row.key}`);
    }
    accepted.set(row.key, row);
  }
  return accepted;
}

/**
 * Compare paired medians: each pair is one base and one candidate capture run
 * back to back, so machine drift between pairs cancels in the ratio. Byte
 * counters compare the middle capture of each side and may not grow at all.
 */
export function compareFormulaPairs(
  pairs: readonly FormulaGatePair[],
  limits: ReadonlyMap<string, number> = FORMULA_RATIO_LIMITS,
  acceptance?: FormulaByteAcceptance,
  scenario: FormulaMatrixScenario = MATRIX_SCENARIO,
): FormulaGateVerdict {
  const skipped = validate_pairs(pairs, scenario);
  const skipped_keys = new Set(skipped.map((row) => row.key));
  const first = pairs[0];
  if (first === undefined) throw new Error("Formula gate has no pairs");

  const keys = Object.keys(first.base.timings)
    .filter((key) => !skipped_keys.has(key))
    .sort();
  const byte_keys = Object.keys(first.base.bytes)
    .filter((key) => !skipped_keys.has(key.split(ALLOCATION_ROW)[0] ?? key))
    .sort();
  const accepted = accepted_byte_rows(pairs, new Set(byte_keys), acceptance);

  const timings = keys.map((key): FormulaTimingVerdict => {
    const ratio_limit = limits.get(key);
    if (ratio_limit === undefined) throw new Error(`No reviewed formula ratio limit for ${key}`);
    const base = pairs.map((pair) => pair.base.timings[key] ?? NaN);
    const candidate = pairs.map((pair) => pair.candidate.timings[key] ?? NaN);
    if (base.some((duration) => duration <= 0) || candidate.some((duration) => duration < 0)) {
      throw new Error(`${key} has invalid durations`);
    }

    const paired_ratio = median(
      base.map((duration, index) => (candidate[index] ?? NaN) / duration),
    );
    return {
      key,
      baseMs: median(base),
      candidateMs: median(candidate),
      pairedRatio: paired_ratio,
      ratioLimit: ratio_limit,
      passed: paired_ratio <= ratio_limit,
    };
  });

  const bytes = byte_keys.map((key): FormulaByteVerdict => {
    // The counters are nearly deterministic, but a row can differ by a few
    // bytes between same-engine captures (topology-remove-add/10K, 105 B in
    // one of 14). Real growth appears in every capture, so the middle one
    // catches it without failing on a single odd capture. The upper middle of
    // an even count keeps the result a whole counter that a capture observed.
    const base = upperMedian(pairs.map((pair) => pair.base.bytes[key] ?? NaN));
    const candidate = upperMedian(pairs.map((pair) => pair.candidate.bytes[key] ?? NaN));
    if (
      !Number.isSafeInteger(base) ||
      base < 0 ||
      !Number.isSafeInteger(candidate) ||
      candidate < 0
    ) {
      throw new Error(`${key} has invalid byte counters`);
    }
    const acceptance = accepted.get(key);
    if (acceptance !== undefined && candidate <= base) {
      throw new Error(`${key}: byte acceptance is obsolete; candidate no longer grows`);
    }
    const maximum = acceptance?.maximum ?? base;
    return {
      key,
      base,
      candidate,
      maximum,
      passed: candidate <= maximum,
      ...(acceptance === undefined ? {} : { acceptedReason: acceptance.reason }),
    };
  });

  return {
    // The candidate is the code under review; it must run the whole matrix.
    passed:
      skipped.every((row) => row.side === "base") &&
      timings.every((row) => row.passed) &&
      bytes.every((row) => row.passed),
    timings,
    bytes,
    skipped,
  };
}

/**
 * The environment of a child that loads `checkout`'s engine for `scenario`. A split engine's Node
 * loader reads its preloaded families at import, before the harness could set them.
 */
function scenario_environment(checkout: string, scenario: EngineScenario) {
  const env: Record<string, string | undefined> = {
    ...process.env,
    SHEETWRITE_BENCH_ENGINE_ROOT: checkout,
    SHEETWRITE_BENCH_ENGINE: scenario,
    SHEETWRITE_ENGINE_FAMILIES: PRELOADED_FAMILIES[scenario],
  };
  if (env.SHEETWRITE_ENGINE_FAMILIES === undefined) delete env.SHEETWRITE_ENGINE_FAMILIES;
  return env;
}

/** Run this checkout's harness against the engine artifacts built in `checkout`. */
function capture_side(checkout: string, scenario: FormulaMatrixScenario): FormulaGateCapture {
  const child = Bun.spawnSync([process.execPath, "run", HARNESS, "--gate-capture"], {
    cwd: resolve(HARNESS_ROOT, "bench"),
    env: scenario_environment(checkout, scenario),
    stdout: "pipe",
    stderr: "inherit",
  });
  if (child.exitCode !== 0) {
    throw new Error(`Formula gate capture failed for ${checkout}: exit ${child.exitCode}`);
  }
  return JSON.parse(child.stdout.toString()) as FormulaGateCapture;
}

/** One cold-family case in a fresh process, so no family is compiled before it. */
function capture_cold_family(checkout: string, name: string): ColdFamilyResult {
  const child = Bun.spawnSync([process.execPath, "run", COLD_FAMILY_HARNESS, name], {
    cwd: resolve(HARNESS_ROOT, "bench"),
    env: scenario_environment(checkout, "cold-family"),
    stdout: "pipe",
    stderr: "inherit",
  });
  if (child.exitCode !== 0) {
    throw new Error(`Cold-family case ${name} failed for ${checkout}: exit ${child.exitCode}`);
  }
  return JSON.parse(child.stdout.toString()) as ColdFamilyResult;
}

function cold_family_report(results: readonly ColdFamilyResult[]): string {
  const lines = [
    "| Case | Families | Before | Value | Expected | ms to value | Verdict |",
    "| --- | --- | --- | --- | --- | ---: | --- |",
    ...results.map(
      (row) =>
        `| ${row.case} | ${row.families.join(", ")} | ${row.before} | ${row.value} | ${row.expected} | ${row.msToValue.toFixed(3)} | ${row.correct ? "pass" : "FAIL"} |`,
    ),
    "",
    `Cold-family gate: ${results.every((row) => row.correct) ? "passed" : "FAILED"}`,
    "",
  ];
  return lines.join("\n");
}

function report(verdict: FormulaGateVerdict): string {
  const lines = [
    "| Workload | Base ms | Candidate ms | Paired ratio | Ratio limit | Verdict |",
    "| --- | ---: | ---: | ---: | ---: | --- |",
    ...verdict.timings.map(
      (row) =>
        `| ${row.key} | ${row.baseMs.toFixed(4)} | ${row.candidateMs.toFixed(4)} | ${row.pairedRatio.toFixed(3)} | ${row.ratioLimit} | ${row.passed ? "pass" : "FAIL"} |`,
    ),
    "",
  ];
  for (const row of verdict.skipped) {
    lines.push(
      `${row.key}: ${row.side === "base" ? "SKIPPED" : "FAIL"} on ${row.side}: ${row.reason}`,
    );
  }
  for (const row of verdict.bytes) {
    if (!row.passed) {
      lines.push(
        `${row.key}: base ${row.base}, candidate ${row.candidate}, maximum ${row.maximum}: FAIL`,
      );
    } else if (row.acceptedReason !== undefined) {
      lines.push(
        `${row.key}: ACCEPTED base ${row.base}, candidate ${row.candidate}, maximum ${row.maximum}: ${row.acceptedReason}`,
      );
    }
  }
  lines.push(`Formula gate: ${verdict.passed ? "passed" : "FAILED"}`, "");
  return lines.join("\n");
}

/**
 * The gate of a rebaseline: a paired run of one engine against itself (A/A) that passes the
 * calibrated ratio limits with no byte growth. The verdict is recomputed from the pairs, not read
 * from the report, and both sides of every pair must be the engine being captured.
 */
export function validatePairedAaReport(
  gate_report: { pairs: readonly FormulaGatePair[] },
  engineDigest: string,
): void {
  for (const pair of gate_report.pairs) {
    if (pair.base.engineDigest !== engineDigest || pair.candidate.engineDigest !== engineDigest) {
      throw new Error("Rebaseline gate report is not an A/A run of the captured engine");
    }
  }
  const verdict = compareFormulaPairs(gate_report.pairs, FORMULA_RATIO_LIMITS);
  if (!verdict.passed) {
    throw new Error(`Rebaseline A/A gate failed:\n${report(verdict)}`);
  }
}

/** Every cold-family case on the candidate's engine; fails on a wrong value. */
async function run_cold_family_gate(candidate: string, output_path: string | undefined) {
  const results = Object.keys(COLD_FAMILY_CASES).map((name) =>
    capture_cold_family(candidate, name),
  );
  if (output_path !== undefined) {
    await Bun.write(
      output_path,
      `${JSON.stringify({ scenario: "cold-family", results }, null, 2)}\n`,
    );
  }
  process.stdout.write(cold_family_report(results));
  process.exitCode = results.every((row) => row.correct) ? 0 : 1;
}

async function run_paired_gate(
  args: readonly string[],
  scenario: FormulaMatrixScenario,
  candidate: string,
  output_path: string | undefined,
) {
  const base_path = optionValue(args, "--base");
  if (base_path === undefined) throw new Error("--base requires a checkout with built engines");
  const base = resolve(base_path);
  const pair_count = Number(optionValue(args, "--pairs") ?? DEFAULT_PAIRS);
  if (!Number.isInteger(pair_count) || pair_count < MINIMUM_PAIRS) {
    throw new Error(`--pairs must be at least ${MINIMUM_PAIRS}`);
  }
  const acceptance_path = optionValue(args, "--accept-bytes");
  const acceptance =
    acceptance_path === undefined
      ? undefined
      : (JSON.parse(readFileSync(acceptance_path, "utf8")) as FormulaByteAcceptance);

  const capture_pairs = (count: number): FormulaGatePair[] =>
    Array.from({ length: count }, (_, index) => {
      // Alternate AB and BA so neither side always runs first after the other.
      if (index % 2 === 0) {
        const base_capture = capture_side(base, scenario);
        return { base: base_capture, candidate: capture_side(candidate, scenario) };
      }
      const candidate_capture = capture_side(candidate, scenario);
      return { base: capture_side(base, scenario), candidate: candidate_capture };
    });

  let pairs = capture_pairs(pair_count);
  let verdict = compareFormulaPairs(pairs, FORMULA_RATIO_LIMITS, acceptance, scenario);
  // A timing failure from one noisy window rarely repeats; a real slowdown
  // does. Confirm it on twice as many pairs before reporting it.
  const confirming = verdict.timings.some((row) => !row.passed);
  if (confirming) {
    pairs = [...pairs, ...capture_pairs(pair_count)];
    verdict = compareFormulaPairs(pairs, FORMULA_RATIO_LIMITS, acceptance, scenario);
  }

  if (output_path !== undefined) {
    await Bun.write(output_path, `${JSON.stringify({ scenario, pairs, verdict }, null, 2)}\n`);
  }
  if (confirming) process.stdout.write(`Timing failures re-judged on ${pairs.length} pairs.\n`);
  process.stdout.write(report(verdict));
  process.exitCode = verdict.passed ? 0 : 1;
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const scenario = optionValue(args, "--scenario") ?? "resident";
  const gate_scenario = GATE_SCENARIOS.find((name) => name === scenario);
  if (gate_scenario === undefined) {
    throw new Error(`--scenario is one of ${GATE_SCENARIOS.join(", ")}`);
  }
  const candidate = resolve(optionValue(args, "--candidate") ?? HARNESS_ROOT);
  const output_path = optionValue(args, "--output");
  if (gate_scenario === "cold-family") await run_cold_family_gate(candidate, output_path);
  else await run_paired_gate(args, gate_scenario, candidate, output_path);
}
