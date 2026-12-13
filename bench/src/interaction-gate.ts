import { SEMVER_VERSION } from "./engine-versions.js";
import {
  boolean,
  checkEvidence,
  evidenceError,
  ISO_TIMESTAMP,
  list,
  literal,
  NON_NEGATIVE,
  nullable,
  object,
  oneOf,
  type Shape,
  text,
} from "./evidence-schema.js";
import type { BenchmarkMode } from "./gate-protocol.js";
import { STAT_SHAPE, validateRawStat, validateStat } from "./gate-protocol.js";
import type { ProtocolCaptureMeta } from "./protocol-meta.js";
import type { Stat } from "./stats.js";

/**
 * Schema of the performance showcase's interaction evidence.
 *
 * Version 1 recorded a before/after pair from a one-off comparison capture and
 * gated the improvement ratios of that pair. A ratio gate cannot be refreshed
 * by a release: re-measuring the "before" build is a separate protocol, and a
 * copied forward old sample would be a fabricated input. Version 2 therefore
 * records the current values of the four published metrics with their raw
 * samples and provenance, and gates them on absolute release ceilings.
 */
export const INTERACTION_PROTOCOL_VERSION = 2 as const;
export const INTERACTION_MATRIX_ID = "interaction-current-v2" as const;
export const INTERACTION_ROWS = 1_000_000;
export const INTERACTION_LOOKUPS_PER_RUN = 524_288;
/** Raw samples per matrix: the published matrix asks for five, a rehearsal two. */
export const INTERACTION_SAMPLE_COUNTS: Readonly<Record<BenchmarkMode, number>> = {
  full: 5,
  smoke: 2,
};

export const INTERACTION_SAMPLE_KEYS = [
  "lookupMedianNs",
  "lookupP95Ns",
  "inverseIndexBytes",
  "dirty100Bytes",
  "ownedColdLongTaskMs",
  "unattributedColdLongTaskMs",
  "usableMs",
] as const;
export type InteractionMetric = (typeof INTERACTION_SAMPLE_KEYS)[number];
/** Metrics the release refuses to exceed; the rest are reported, never gated. */
export const INTERACTION_CEILING_KEYS = [
  "lookupP95Ns",
  "inverseIndexBytes",
  "dirty100Bytes",
  "ownedColdLongTaskMs",
] as const;
export type InteractionCeilingMetric = (typeof INTERACTION_CEILING_KEYS)[number];

export type InteractionSamples = { readonly [K in InteractionMetric]: readonly number[] };
export type InteractionValues = { readonly [K in InteractionMetric]: Stat };

/**
 * Absolute release ceilings, not comparisons against another build. The lookup
 * ceiling applies to the median of the sample p95s, because one batch of a
 * sub-microsecond measurement can always be disturbed; the byte and long-task
 * ceilings apply to every sample.
 *
 * - `lookupP95Ns`: a packed inverse-index lookup at one million rows must stay
 *   under one microsecond at its 95th percentile.
 * - `inverseIndexBytes`: the packed inverse index may use at most four bytes
 *   per data row, the Uint32 view-row-per-data-row bound the view-index
 *   protocol asserts.
 * - `dirty100Bytes`: a hundred distant edits must stay inside the one mebibyte
 *   sparse overlay budget the paged protocol asserts for `dirty-100`.
 * - `ownedColdLongTaskMs`: no long task owned by Sheetwrite on the cold route
 *   may reach the 50 ms long-task threshold, the freeze budget the version 1
 *   capture stated.
 */
export const INTERACTION_CEILINGS: Readonly<Record<InteractionCeilingMetric, number>> = {
  lookupP95Ns: 1_000,
  inverseIndexBytes: INTERACTION_ROWS * 4,
  dirty100Bytes: 1024 * 1024,
  ownedColdLongTaskMs: 50,
};

/** Ceilings every raw sample must meet, as opposed to a summary of the samples. */
export const INTERACTION_SAMPLE_CEILING_KEYS = [
  "inverseIndexBytes",
  "dirty100Bytes",
  "ownedColdLongTaskMs",
] as const satisfies readonly InteractionCeilingMetric[];

/** Runner identity of a capture: enough to judge whether a number is comparable. */
interface InteractionRunner {
  readonly runtime: string;
  readonly browser: string;
  readonly cpu: string;
}

/**
 * How each metric was produced. Cold-route attribution is reconstructed rather
 * than inherited: the version 1 capture shipped its numbers without a producer,
 * so this record states exactly what the current numbers mean.
 */
interface InteractionMethod {
  readonly lookup: string;
  readonly dirty: string;
  readonly coldRoute: string;
  readonly attribution: string;
  readonly previous: string;
}

/** The capture this artifact was written over, when one existed at its path. */
export interface InteractionPreviousCapture {
  readonly matrixId: typeof INTERACTION_MATRIX_ID;
  readonly mode: BenchmarkMode;
  readonly commit: string;
  readonly timestamp: string;
  readonly values: InteractionValues;
}

export interface InteractionPerformanceArtifact {
  readonly protocolVersion: typeof INTERACTION_PROTOCOL_VERSION;
  readonly matrixId: typeof INTERACTION_MATRIX_ID;
  readonly mode: BenchmarkMode;
  readonly metadata: ProtocolCaptureMeta & {
    readonly engineVersions: Readonly<Record<"sheetwrite", string>>;
  };
  readonly runner: InteractionRunner;
  readonly method: InteractionMethod;
  readonly rows: typeof INTERACTION_ROWS;
  readonly lookupsPerRun: typeof INTERACTION_LOOKUPS_PER_RUN;
  readonly samples: InteractionSamples;
  readonly values: InteractionValues;
  readonly previous: InteractionPreviousCapture | null;
  readonly ceilings: Readonly<Record<InteractionCeilingMetric, number>>;
}

export const INTERACTION_METRIC_LABELS: Readonly<Record<InteractionMetric, string>> = {
  lookupMedianNs: "packed inverse-index lookup, median (ns)",
  lookupP95Ns: "packed inverse-index lookup, p95 (ns)",
  inverseIndexBytes: "packed inverse-index backing store (bytes)",
  dirty100Bytes: "retained bytes after 100 distant edits",
  ownedColdLongTaskMs: "owned cold-route long task (ms)",
  unattributedColdLongTaskMs: "reported unattributed cold-route long task (ms)",
  usableMs: "cold route to first resolved feed cell (ms)",
};

const INTERACTION_FILE = "bench/results/interaction-results.json";
const MODE = oneOf(["full", "smoke"]);
const per_metric = (shape: Shape): Shape =>
  object(Object.fromEntries(INTERACTION_SAMPLE_KEYS.map((key) => [key, shape])));
const INTERACTION_ARTIFACT = object({
  protocolVersion: literal(INTERACTION_PROTOCOL_VERSION),
  matrixId: literal(INTERACTION_MATRIX_ID),
  mode: MODE,
  metadata: object({
    commit: text(),
    dirty: boolean(),
    timestamp: ISO_TIMESTAMP,
    engineVersions: object({ sheetwrite: SEMVER_VERSION }),
  }),
  runner: object({ runtime: text(), browser: text(), cpu: text() }),
  method: object({
    lookup: text(),
    dirty: text(),
    coldRoute: text(),
    attribution: text(),
    previous: text(),
  }),
  rows: literal(INTERACTION_ROWS),
  lookupsPerRun: literal(INTERACTION_LOOKUPS_PER_RUN),
  samples: per_metric(list(NON_NEGATIVE)),
  values: per_metric(STAT_SHAPE),
  previous: nullable(
    object({
      matrixId: literal(INTERACTION_MATRIX_ID),
      mode: MODE,
      commit: text(),
      timestamp: ISO_TIMESTAMP,
      values: per_metric(STAT_SHAPE),
    }),
  ),
  ceilings: object(
    Object.fromEntries(
      INTERACTION_CEILING_KEYS.map((key) => [key, literal(INTERACTION_CEILINGS[key])]),
    ),
  ),
});

/**
 * Validate a published interaction artifact and return its typed value.
 * Rejects a stale schema, incomplete provenance, a weakened matrix, a value
 * that is not derived from its samples, or a sample above a release ceiling.
 */
export function validateInteractionArtifact(
  value: unknown,
  file = INTERACTION_FILE,
): InteractionPerformanceArtifact {
  checkEvidence<InteractionPerformanceArtifact>(INTERACTION_ARTIFACT, value, file);
  const { samples, values, previous } = value;
  const expected = INTERACTION_SAMPLE_COUNTS[value.mode];
  for (const key of INTERACTION_SAMPLE_KEYS) {
    if (samples[key].length !== expected) {
      throw evidenceError(file, `samples.${key}`, `must contain ${expected} raw samples`);
    }
    validateRawStat(samples[key], values[key], `${file}: values.${key}`);
    // The predecessor's raw samples are not in this artifact, so its summary
    // can only be re-checked for internal consistency, not re-derived.
    if (previous !== null) validateStat(previous.values[key], `${file}: previous.values.${key}`);
  }
  if (values.lookupP95Ns.median > INTERACTION_CEILINGS.lookupP95Ns) {
    throw evidenceError(
      file,
      "values.lookupP95Ns",
      `median ${values.lookupP95Ns.median} exceeds the release ceiling ${INTERACTION_CEILINGS.lookupP95Ns}`,
    );
  }
  for (const key of INTERACTION_SAMPLE_CEILING_KEYS) {
    const breached = samples[key].find((sample) => sample > INTERACTION_CEILINGS[key]);
    if (breached !== undefined) {
      throw evidenceError(
        file,
        `samples.${key}`,
        `sample ${breached} exceeds the release ceiling ${INTERACTION_CEILINGS[key]}`,
      );
    }
  }
  return value;
}
