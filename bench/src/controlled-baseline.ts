import { readFileSync } from "node:fs";
import { isAbsolute, normalize, resolve } from "node:path";

import {
  checkEvidence,
  dict,
  evidenceError,
  list,
  literal,
  NON_NEGATIVE,
  number,
  object,
  refine,
  SHA256,
  text,
} from "./evidence-schema.js";
import type { ControlledRunnerFingerprint, HarnessFingerprint } from "./gate-protocol.js";
import { fingerprintMismatches, MATRIX_IDS, validateExactMatrix } from "./gate-protocol.js";
import { sha256 } from "./harness.js";
import { validateRenderGateArtifact } from "./render-gate.js";
import {
  RENDER_PROTOCOL_VERSION,
  RENDER_SCENARIOS,
  type RenderBenchmarkArtifact,
  type SuccessfulScenario,
} from "./render-protocol.js";
import { summarizeFinite } from "./stats.js";

const CONTROLLED_BASELINE_SCHEMA_VERSION = 2 as const;
export const CONTROLLED_BASELINE_MINIMUM_ROUNDS = 10;
export const CONTROLLED_COMPARISON_POLICY = {
  method: "independent-bootstrap-median-delta",
  familywiseConfidenceLevel: 0.99,
  resamples: 20_000,
  maximumRegressionMs: 0,
} as const;

interface ControlledBaselineCell {
  readonly key: string;
  readonly samplesMs: readonly number[];
  readonly medianMs: number;
  readonly p95Ms: number;
  readonly observedMadMs: number;
}

export interface ControlledRenderBaseline {
  readonly schemaVersion: typeof CONTROLLED_BASELINE_SCHEMA_VERSION;
  readonly renderProtocolVersion: typeof RENDER_PROTOCOL_VERSION;
  readonly matrixId: typeof MATRIX_IDS.render.full;
  readonly comparison: typeof CONTROLLED_COMPARISON_POLICY;
  readonly source: {
    readonly commit: string;
    readonly rawArtifact: string;
    readonly rawSha256: string;
    readonly rounds: number;
  };
  readonly harness: HarnessFingerprint;
  readonly runner: ControlledRunnerFingerprint;
  readonly cells: readonly ControlledBaselineCell[];
}

function controlled_cell_key(
  value: Pick<SuccessfulScenario, "engine" | "rows" | "scenarioId">,
): string {
  return `engine=${value.engine};rows=${value.rows};scenario=${value.scenarioId}`;
}

function expected_controlled_cell_keys(): string[] {
  const keys: string[] = [];
  for (const engine of ["sheetwrite", "handsontable"] as const) {
    for (const scenario of RENDER_SCENARIOS) {
      keys.push(controlled_cell_key({ engine, rows: 100_000, scenarioId: scenario.id }));
    }
  }
  return keys;
}

export function samplesByControlledCell(
  artifact: RenderBenchmarkArtifact,
): ReadonlyMap<string, readonly number[]> {
  const samples = new Map<string, number[]>();
  for (const result of artifact.results) {
    if (result.status !== "success") {
      throw new Error(`controlled comparison contains failed cell ${controlled_cell_key(result)}`);
    }
    const key = controlled_cell_key(result);
    const values = samples.get(key) ?? [];
    values.push(...result.rawSamples.map((sample) => sample.perOperationMs));
    samples.set(key, values);
  }
  validateExactMatrix("controlled render", expected_controlled_cell_keys(), [...samples.keys()]);
  const expected_samples = artifact.metadata.rounds * artifact.metadata.measuredSamples;
  for (const [key, values] of samples) {
    if (values.length !== expected_samples) {
      throw new Error(`${key} must contain ${expected_samples} post-warmup raw samples`);
    }
    summarizeFinite(values);
  }
  return samples;
}

export function buildControlledBaseline(
  value: unknown,
  harness: HarnessFingerprint,
  runner: ControlledRunnerFingerprint,
  rawArtifact: string,
  rawSha256: string,
): ControlledRenderBaseline {
  const parsed = value as Partial<RenderBenchmarkArtifact>;
  const rounds = parsed.metadata?.rounds;
  if (!Number.isInteger(rounds) || (rounds ?? 0) < CONTROLLED_BASELINE_MINIMUM_ROUNDS) {
    throw new Error(
      `controlled baseline requires at least ${CONTROLLED_BASELINE_MINIMUM_ROUNDS} complete rounds`,
    );
  }
  const artifact = validateRenderGateArtifact(value, "full", { rounds });
  const samples = samplesByControlledCell(artifact);
  const cells = [...samples]
    .map(([key, values]): ControlledBaselineCell => {
      const summary = summarizeFinite(values);
      return {
        key,
        samplesMs: values,
        medianMs: summary.median,
        p95Ms: summary.p95,
        observedMadMs: summary.mad,
      };
    })
    .sort((left, right) => left.key.localeCompare(right.key));
  return {
    schemaVersion: CONTROLLED_BASELINE_SCHEMA_VERSION,
    renderProtocolVersion: RENDER_PROTOCOL_VERSION,
    matrixId: MATRIX_IDS.render.full,
    comparison: CONTROLLED_COMPARISON_POLICY,
    source: {
      commit: artifact.metadata.commit,
      rawArtifact,
      rawSha256,
      rounds: artifact.metadata.rounds,
    },
    harness,
    runner,
    cells,
  };
}

const CONTROLLED_BASELINE_FILE = "bench/results/render-baseline.json";
const REPOSITORY_PATH = refine(
  text(),
  (path) =>
    typeof path === "string" &&
    !isAbsolute(path) &&
    normalize(path) === path &&
    !path.includes("\\") &&
    path !== ".." &&
    !path.startsWith("../"),
  "must be a normalized repository-relative path",
);
const CONTROLLED_BASELINE = object({
  schemaVersion: literal(CONTROLLED_BASELINE_SCHEMA_VERSION),
  renderProtocolVersion: literal(RENDER_PROTOCOL_VERSION),
  matrixId: literal(MATRIX_IDS.render.full),
  comparison: object(
    Object.fromEntries(
      Object.entries(CONTROLLED_COMPARISON_POLICY).map(([key, expected]) => [
        key,
        literal(expected),
      ]),
    ),
  ),
  source: object({
    commit: text(),
    rawArtifact: REPOSITORY_PATH,
    rawSha256: SHA256,
    rounds: number({ min: CONTROLLED_BASELINE_MINIMUM_ROUNDS, integer: true }),
  }),
  harness: object({
    digest: text(),
    protocol: text(),
    matrix: text(),
    dataset: text(),
    sampling: text(),
    schema: text(),
    sources: refine(
      dict(text()),
      (sources) => Object.keys(sources as object).length > 0,
      "must not be empty",
    ),
  }),
  runner: object({
    os: text(),
    arch: text(),
    cpu: text(),
    bun: text(),
    node: text(),
    browser: text(),
    powerMode: text(),
    concurrency: number({ min: 1, integer: true }),
  }),
  cells: list(
    object({
      key: text(),
      samplesMs: list(NON_NEGATIVE),
      medianMs: NON_NEGATIVE,
      p95Ms: NON_NEGATIVE,
      observedMadMs: NON_NEGATIVE,
    }),
  ),
});

export function parseControlledBaseline(
  value: unknown,
  file = CONTROLLED_BASELINE_FILE,
): ControlledRenderBaseline {
  checkEvidence<ControlledRenderBaseline>(CONTROLLED_BASELINE, value, file);
  const expected_samples = value.source.rounds * 3;
  for (const [index, cell] of value.cells.entries()) {
    if (cell.samplesMs.length !== expected_samples) {
      throw evidenceError(
        file,
        `cells[${index}].samplesMs`,
        `must contain ${expected_samples} raw samples`,
      );
    }
    const summary = summarizeFinite(cell.samplesMs);
    if (
      cell.medianMs !== summary.median ||
      cell.p95Ms !== summary.p95 ||
      cell.observedMadMs !== summary.mad
    ) {
      throw evidenceError(file, `cells[${index}]`, "statistics do not match raw samples");
    }
  }
  validateExactMatrix(
    `${file}: cells`,
    expected_controlled_cell_keys(),
    value.cells.map((cell) => cell.key),
  );
  return value;
}

export function validateControlledBaselineProvenance(
  value: ControlledRenderBaseline,
  repositoryRoot: string,
): RenderBenchmarkArtifact {
  const baseline = parseControlledBaseline(value);
  const raw_path = resolve(repositoryRoot, baseline.source.rawArtifact);
  const raw_bytes = readFileSync(raw_path);
  const digest = sha256(raw_bytes);
  if (digest !== baseline.source.rawSha256) {
    throw new Error(
      `baseline raw artifact checksum mismatch: expected ${baseline.source.rawSha256}, observed ${digest}`,
    );
  }
  const artifact = validateRenderGateArtifact(
    JSON.parse(raw_bytes.toString("utf8")) as unknown,
    "full",
    { file: baseline.source.rawArtifact, rounds: baseline.source.rounds },
  );
  if (artifact.metadata.commit !== baseline.source.commit) {
    throw new Error(
      `baseline raw artifact commit mismatch: expected ${baseline.source.commit}, observed ${artifact.metadata.commit}`,
    );
  }
  const artifact_runner = {
    os: artifact.metadata.os,
    arch: artifact.metadata.arch,
    cpu: artifact.metadata.cpu,
    bun: artifact.metadata.bunVersion,
    node: artifact.metadata.nodeVersion,
    browser: artifact.metadata.browserVersion,
  };
  const baseline_runner = {
    os: baseline.runner.os,
    arch: baseline.runner.arch,
    cpu: baseline.runner.cpu,
    bun: baseline.runner.bun,
    node: baseline.runner.node,
    browser: baseline.runner.browser,
  };
  const runner_mismatches = fingerprintMismatches(
    baseline_runner,
    artifact_runner,
    "baseline raw runner",
  );
  if (runner_mismatches.length > 0) {
    throw new Error(`baseline raw artifact runner mismatch:\n${runner_mismatches.join("\n")}`);
  }
  const raw_samples = samplesByControlledCell(artifact);
  for (const cell of baseline.cells) {
    const samples = raw_samples.get(cell.key);
    if (!samples || JSON.stringify(samples) !== JSON.stringify(cell.samplesMs)) {
      throw new Error(`baseline ${cell.key} samples do not match checked-in raw artifact`);
    }
  }
  return artifact;
}

export function stableBaselineJson(value: ControlledRenderBaseline): string {
  return `${JSON.stringify(value, null, 2)}\n`;
}
