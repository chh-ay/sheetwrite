import { afterAll, beforeAll, describe, expect, spyOn, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { relative, resolve } from "node:path";

import {
  CONTROLLED_SAMPLING_FINGERPRINT,
  compareControlledRender,
  runCheck,
} from "../src/check.js";
import {
  buildControlledBaseline,
  CONTROLLED_COMPARISON_POLICY,
  type ControlledRenderBaseline,
  parseControlledBaseline,
  stableBaselineJson,
} from "../src/controlled-baseline.js";
import { computeHarnessFingerprint, MATRIX_IDS } from "../src/gate-protocol.js";
import {
  type DeepMutable,
  expectRejections,
  makeRenderArtifact,
  must,
  mutableCopy,
  TEST_HARNESS,
  TEST_RUNNER,
} from "./gate-fixtures.js";

const REPOSITORY_ROOT = resolve(import.meta.dir, "../..");
const ROUNDS = 10;

function baseline_fixture(): ControlledRenderBaseline {
  return buildControlledBaseline(
    makeRenderArtifact({ rounds: ROUNDS }),
    TEST_HARNESS,
    TEST_RUNNER,
    "bench/results/render-results.json",
    "0".repeat(64),
  );
}

function compare(samples: (round: number) => number, overrides: { rounds?: number } = {}) {
  return compareControlledRender({
    baseline: baseline_fixture(),
    fresh: makeRenderArtifact({
      rounds: overrides.rounds ?? ROUNDS,
      samples: (round) => [samples(round), samples(round), samples(round)],
    }),
    harness: TEST_HARNESS,
    runner: TEST_RUNNER,
  });
}

describe("controlled zero-regression comparison", () => {
  test("uses every repeated sample, so one lucky round cannot mask a slowdown", () => {
    const rows = compare((round) => (round === 1 ? 1 : 20));
    expect(rows.every((row) => row.freshMedian === 20 && row.regression)).toBe(true);
  });

  test("passes equality and improvement and fails any reproducible slowdown", () => {
    const cases: [sampleMs: number, isRegression: boolean, lowerBound?: number][] = [
      [10, false, 0],
      [9, false, -1],
      [10.01, true],
    ];
    for (const [sample_ms, is_regression, lower_bound] of cases) {
      for (const row of compare(() => sample_ms)) {
        expect(row.regression).toBe(is_regression);
        if (lower_bound === undefined) expect(row.lowerConfidenceBoundMs).toBeGreaterThan(0);
        else expect(row.lowerConfidenceBoundMs).toBe(lower_bound);
      }
    }
  });

  test("fails closed on an unmatched runner or a different number of rounds", () => {
    expect(() =>
      compareControlledRender({
        baseline: baseline_fixture(),
        fresh: makeRenderArtifact({ rounds: ROUNDS }),
        harness: TEST_HARNESS,
        runner: { ...TEST_RUNNER, cpu: "different cpu" },
      }),
    ).toThrow("uncontrolled/unmatched runner");
    expect(() => compare(() => 10, { rounds: ROUNDS - 1 })).toThrow(
      "fresh rounds must match baseline",
    );
  });

  test("rejects a baseline without runner or raw samples, or with a raised threshold", () => {
    expectRejections<DeepMutable<ControlledRenderBaseline>>(
      () => mutableCopy(baseline_fixture()),
      parseControlledBaseline,
      [
        [(baseline) => Reflect.deleteProperty(baseline.runner, "cpu"), "runner.cpu is required"],
        [
          (baseline) => Reflect.deleteProperty(must(baseline.cells[0], "cell"), "samplesMs"),
          "samplesMs",
        ],
        [
          (baseline) => Reflect.set(baseline.comparison, "maximumRegressionMs", 1),
          `maximumRegressionMs must be ${CONTROLLED_COMPARISON_POLICY.maximumRegressionMs}`,
        ],
        [
          (baseline) => Reflect.set(must(baseline.cells[0], "cell"), "absoluteFloorMs", 100),
          "absoluteFloorMs is not a known field",
        ],
      ],
    );
  });
});

describe("strict benchmark check command", () => {
  let directory = "";
  let baseline_path = "";
  let raw_path = "";
  let head = "";

  beforeAll(() => {
    const candidate_root = resolve(REPOSITORY_ROOT, "bench/results/candidates");
    mkdirSync(candidate_root, { recursive: true });
    directory = mkdtempSync(resolve(candidate_root, "check-"));
    head = Bun.spawnSync(["git", "rev-parse", "HEAD"], { cwd: REPOSITORY_ROOT })
      .stdout.toString()
      .trim();
    const raw_bytes = `${JSON.stringify(makeRenderArtifact({ rounds: ROUNDS, commit: head }), null, 2)}\n`;
    raw_path = resolve(directory, "raw.json");
    writeFileSync(raw_path, raw_bytes);
    const baseline = buildControlledBaseline(
      makeRenderArtifact({ rounds: ROUNDS, commit: head }),
      computeHarnessFingerprint(MATRIX_IDS.render.full, CONTROLLED_SAMPLING_FINGERPRINT),
      TEST_RUNNER,
      relative(REPOSITORY_ROOT, raw_path),
      createHash("sha256").update(raw_bytes).digest("hex"),
    );
    baseline_path = resolve(directory, "baseline.json");
    writeFileSync(baseline_path, stableBaselineJson(baseline));
  });

  afterAll(() => rmSync(directory, { recursive: true, force: true }));

  function fresh_json(sample_ms = 10, timestamp = new Date().toISOString()): string {
    const fresh = makeRenderArtifact({
      rounds: ROUNDS,
      commit: head,
      timestamp,
      samples: () => [sample_ms, sample_ms, sample_ms],
    });
    return JSON.stringify(fresh);
  }

  async function check(fresh: string, extra_args: readonly string[] = []) {
    const fresh_path = resolve(directory, `fresh-${crypto.randomUUID()}.json`);
    writeFileSync(fresh_path, fresh);
    const stderr: string[] = [];
    const write = spyOn(process.stderr, "write").mockImplementation((chunk) => {
      stderr.push(String(chunk));
      return true;
    });
    // The comparison table goes to standard output; the verdict goes to standard error.
    const table = spyOn(console, "log").mockImplementation(() => undefined);
    try {
      const exit_code = await runCheck([
        "--baseline",
        baseline_path,
        "--fresh",
        fresh_path,
        "--power-mode",
        TEST_RUNNER.powerMode,
        "--concurrency",
        String(TEST_RUNNER.concurrency),
        ...extra_args,
      ]);
      return { exitCode: exit_code, stderr: stderr.join("") };
    } finally {
      write.mockRestore();
      table.mockRestore();
    }
  }

  test("gates matched, malformed, stale and slower results; report-only never gates", async () => {
    const passing = await check(fresh_json());
    expect(passing.exitCode, passing.stderr).toBe(0);
    expect(passing.stderr).toContain("no statistically detected regression");
    for (const [fresh, verdict] of [
      ["{broken", "performance gate invalid"],
      [fresh_json(10, "2020-01-01T00:00:00.000Z"), "stale render result timestamp"],
      [fresh_json(10.01), "statistically significant slowdown"],
    ] as const) {
      const failing = await check(fresh);
      expect(failing.exitCode).toBe(1);
      expect(failing.stderr).toContain(verdict);
    }
    const diagnostic = await check("{broken", ["--report-only"]);
    expect(diagnostic.exitCode).toBe(0);
    expect(diagnostic.stderr).toContain("REPORT ONLY — NON-GATING");
  });

  test("fails when checked-in raw provenance is missing or checksum-mismatched", async () => {
    const original = readFileSync(raw_path, "utf8");
    try {
      rmSync(raw_path);
      expect((await check(fresh_json())).exitCode).toBe(1);
      writeFileSync(raw_path, `${original} `);
      const mismatch = await check(fresh_json());
      expect(mismatch.exitCode).toBe(1);
      expect(mismatch.stderr).toContain("checksum mismatch");
    } finally {
      writeFileSync(raw_path, original);
    }
  });
});
