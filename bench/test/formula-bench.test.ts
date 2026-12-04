import { describe, expect, it } from "bun:test";

import {
  ALLOCATION_METHOD,
  CORRECTNESS_METHOD,
  type CompleteFormulaBenchmarkResult,
  FORMULA_BENCHMARK_SCHEMA_VERSION,
  FORMULA_GATE_TOLERANCE,
  FORMULA_PROTOCOL,
  FORMULA_SOURCE_FILES,
  formulaSourceDigest,
  OUTPUT_CAPTURE_BLOCKER,
  TIMING_METHOD,
} from "../src/formula-artifact.js";
import {
  expectedFormulaMemoryKeys,
  expectedFormulaWorkloadKeys,
  validateFormulaBenchmark,
  validateFormulaCapture,
  validateFormulaRegression,
} from "../src/formula-bench.js";
import { expectedFormulaOutput } from "../src/formula-fixtures.js";
import { MATRIX_IDS, PERFORMANCE_GATE_PROTOCOL_VERSION } from "../src/gate-protocol.js";
import { summarize } from "../src/stats.js";
import { expectRejections, must } from "./gate-fixtures.js";

const COMMIT = "0".repeat(40);
const SOURCE_HASH = "a".repeat(64);
const RETAINED_BYTES = 1024;

type Fixture = CompleteFormulaBenchmarkResult;

function formula_fixture(mode: "full" | "smoke" = "smoke"): Fixture {
  const sample_count = mode === "smoke" ? 2 : 5;
  const samples = Array.from({ length: sample_count }, () => 1);
  const allocation = {
    retainedBytes: RETAINED_BYTES,
    peakTransientBytes: 0,
    transientAllocations: 0,
  };
  const files = Object.fromEntries(FORMULA_SOURCE_FILES.map((path) => [path, SOURCE_HASH]));
  const source_digest = formulaSourceDigest(COMMIT, files);
  return {
    protocolVersion: PERFORMANCE_GATE_PROTOCOL_VERSION,
    mode,
    matrixId: MATRIX_IDS.formula[mode],
    schemaVersion: FORMULA_BENCHMARK_SCHEMA_VERSION,
    meta: {
      bun: "1.3.14",
      platform: "linux",
      arch: "x64",
      commit: COMMIT,
      dirty: false,
      timestamp: "2026-07-13T00:00:00.000Z",
    },
    runner: {
      command: ["bun", "run", "src/formula-bench.ts", ...(mode === "smoke" ? ["--smoke"] : [])],
      bun: "1.3.14",
      node: "24.3.0",
      platform: "linux",
      kernel: "test-kernel",
      arch: "x64",
      cpu: "test-cpu",
      concurrency: 1,
      gc: "Bun.gc(true) before every measured sample",
    },
    source: { protocol: FORMULA_PROTOCOL, commit: COMMIT, files, digest: source_digest },
    methodology: {
      warmupSamples: 1,
      measuredSamples: sample_count,
      timing: TIMING_METHOD,
      allocation: ALLOCATION_METHOD,
      correctness: CORRECTNESS_METHOD,
    },
    workloads: expectedFormulaWorkloadKeys(mode).map((key) => {
      const [, id = "", size = ""] = must(/^workload=(.*);size=(\d+)$/u.exec(key), key);
      return {
        id,
        size: Number(size),
        samplesMs: [...samples],
        stat: summarize(samples),
        allocationSamples: samples.map(() => ({ ...allocation })),
        allocationStat: {
          retainedBytes: summarize(samples.map(() => allocation.retainedBytes)),
          peakTransientBytes: summarize(samples.map(() => allocation.peakTransientBytes)),
          transientAllocations: summarize(samples.map(() => allocation.transientAllocations)),
        },
        output: expectedFormulaOutput(id, Number(size)),
      };
    }),
    blockedWorkloads: [],
    memory: expectedFormulaMemoryKeys(mode).map((key) => ({
      formulas: Number(key.slice("memory=formulas=".length)),
      wasmDeltaBytes: RETAINED_BYTES,
    })),
    gates: {
      passed: true,
      tolerance: FORMULA_GATE_TOLERANCE,
      regression: { status: "passed", baselineCommit: COMMIT, baselineSourceDigest: source_digest },
    },
  };
}

const first_workload = (result: Fixture) => must(result.workloads[0], "workload");

/** A full capture whose first workload has `samples` as its timings. */
function with_samples(samples: number[]): Fixture {
  const result = formula_fixture("full");
  first_workload(result).samplesMs = samples;
  first_workload(result).stat = summarize(samples);
  return result;
}

describe("formula workload matrix", () => {
  it("runs the closure and pivot rows in the resident scenario only", () => {
    const resident = expectedFormulaWorkloadKeys("full", "resident");
    const primary = expectedFormulaWorkloadKeys("full", "primary");
    expect(primary.filter((key) => !resident.includes(key))).toEqual([]);
    expect(resident.filter((key) => !primary.includes(key))).toContain(
      "workload=map-lambda;size=10000",
    );
  });
});

describe("formula benchmark schema", () => {
  it("rejects drifted workload identities, raw samples, summaries and provenance", () => {
    const named = (result: Fixture) =>
      must(
        result.workloads.find(
          (entry) => entry.id === "independent-parse-load" && entry.size === 1_000,
        ),
        "named workload",
      );
    const key = "workload=independent-parse-load;size=1000";
    expectRejections(formula_fixture, (result) => validateFormulaBenchmark(result, "smoke"), [
      [
        (result) => result.workloads.splice(result.workloads.indexOf(named(result)), 1),
        `missing ${key}`,
      ],
      [(result) => result.workloads.push(structuredClone(named(result))), `duplicate ${key}`],
      [
        (result) =>
          result.workloads.push({
            ...structuredClone(first_workload(result)),
            id: "not-declared",
            size: 7,
          }),
        "unexpected workload=not-declared;size=7",
      ],
      [
        (result) => Object.defineProperty(named(result), "size", { value: "1000" }),
        "formula workload contains a malformed identity",
      ],
      [
        (result) => (first_workload(result).samplesMs = []),
        "must contain 2 post-warmup raw samples",
      ],
      [
        (result) => (first_workload(result).allocationSamples = []),
        "allocationSamples must contain 2 raw samples",
      ],
      [
        (result) => (first_workload(result).stat = { ...first_workload(result).stat, stddev: 0.1 }),
        "does not match raw samples",
      ],
      [
        (result) => {
          const stat = first_workload(result).allocationStat;
          stat.retainedBytes = { ...stat.retainedBytes, stddev: 0.1 };
        },
        "does not match raw samples",
      ],
      [(result) => (result.meta.commit = "A".repeat(40)), "lowercase Git SHA"],
      [(result) => result.runner.command.push("--invented"), "command does not match"],
      [
        (result) => (result.source.files[must(FORMULA_SOURCE_FILES[0], "source file")] = "short"),
        "must be a SHA-256 digest",
      ],
      [(result) => (result.source.digest = "b".repeat(64)), "digest does not match"],
      [
        (result) => delete result.source.files["bench/src/formula-fixtures.ts"],
        "must contain exactly",
      ],
    ]);
  });
});

describe("formula regression gate", () => {
  it("gates median and p95 from raw samples, with a 0.3 ms median floor below 1 ms", () => {
    const sub_millisecond = with_samples([0.5, 0.5, 0.5, 0.5, 0.5]);
    const millisecond = with_samples([1, 1, 1, 1, 1]);
    for (const [baseline, samples, error] of [
      [sub_millisecond, [0.5, 0.5, 0.5, 0.5, 3], null],
      [sub_millisecond, [0.75, 0.75, 0.75, 0.75, 0.75], null],
      [
        sub_millisecond,
        [0.85, 0.85, 0.85, 0.85, 0.85],
        ".median regression: baseline 0.5, candidate 0.85, limit 0.8",
      ],
      [millisecond, [1.24, 1.24, 1.24, 1.24, 1.24], null],
      [
        millisecond,
        [1.3, 1.3, 1.3, 1.3, 1.3],
        ".median regression: baseline 1, candidate 1.3, limit 1.25",
      ],
      [millisecond, [1, 1, 1, 1, 1.4], ".p95 regression"],
    ] as const) {
      const check = () => validateFormulaRegression(with_samples([...samples]), baseline);
      if (error === null) expect(check).not.toThrow();
      else expect(check).toThrow(error);
    }
  });

  it("gates attributed per-workload allocation and aggregate WASM allocation", () => {
    const baseline = formula_fixture("full");
    expectRejections(formula_fixture, (result) => validateFormulaRegression(result, baseline), [
      [
        (result) => {
          const workload = first_workload(result);
          for (const sample of workload.allocationSamples) sample.retainedBytes++;
          workload.allocationStat.retainedBytes = summarize(
            workload.allocationSamples.map((sample) => sample.retainedBytes),
          );
        },
        ".allocation.retainedBytes.median regression",
      ],
      [(result) => must(result.memory[0], "memory").wasmDeltaBytes++, "wasmDeltaBytes regression"],
    ]);
  });

  it("binds a candidate to the exact baseline source provenance", () => {
    const baseline = formula_fixture("full");
    const candidate = formula_fixture();
    Reflect.set(candidate.gates.regression, "baselineSourceDigest", "b".repeat(64));
    const unbound = "not bound to the supplied baseline provenance";
    expect(() => validateFormulaRegression(candidate, baseline)).toThrow(unbound);
    expect(() => validateFormulaCapture(candidate, baseline)).toThrow(unbound);
  });

  it("compares a smoke candidate with the compatible workloads of a legacy full baseline", () => {
    const baseline = formula_fixture("full");
    baseline.workloads = baseline.workloads.filter((workload) => workload.id !== "history-diff");
    expect(() => validateFormulaRegression(formula_fixture("smoke"), baseline)).not.toThrow();
  });
});

describe("release baseline capture", () => {
  /** A full output capture without the `left` workload, optionally of an earlier release's engine. */
  function capture(left: string, older_engine: boolean): Fixture {
    const result = formula_fixture("full");
    result.workloads = result.workloads.filter((workload) => workload.id !== left);
    result.runner.command = ["bun", "run", "src/formula-bench.ts", "--output", "formula.json"];
    result.gates = {
      passed: false,
      tolerance: FORMULA_GATE_TOLERANCE,
      regression: { status: "blocked", blocker: OUTPUT_CAPTURE_BLOCKER },
    };
    if (older_engine) {
      const runtime = [
        "loader-node.mjs",
        "loader-state.mjs",
        "pkg/sheetwrite_wasm.js",
        "pkg/sheetwrite_wasm_factory.js",
        "pkg/sheetwrite_wasm_bg.wasm",
      ];
      result.source.baselineContext = {
        label: "0.6.1 engine (WASM) under 0.7 core and harness",
        engineCommit: "1".repeat(40),
        harnessCommit: COMMIT,
        engineFiles: Object.fromEntries(
          runtime.map((path) => [`packages/wasm/${path}`, SOURCE_HASH]),
        ),
        currentWasmFiles: { "packages/wasm/pkg/sheetwrite_wasm_bg.wasm": "b".repeat(64) },
      };
    }
    const { files, baselineContext: baseline_context } = result.source;
    result.source.digest = formulaSourceDigest(COMMIT, files, baseline_context);
    return result;
  }

  it("leaves out expanded rows an earlier release's engine cannot run, never core rows", () => {
    expect(() => validateFormulaCapture(capture("history-diff", true))).not.toThrow();
    expect(() => validateFormulaCapture(capture("history-diff", false))).toThrow(
      "formula workload",
    );
    expect(() => validateFormulaCapture(capture("linear-chain", true))).toThrow();
  });
});
