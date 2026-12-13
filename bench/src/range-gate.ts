import {
  checkEvidence,
  COUNT,
  list,
  literal,
  NON_NEGATIVE,
  number,
  object,
  oneOf,
  type Shape,
  text,
} from "./evidence-schema.js";
import {
  type BenchmarkMode,
  type GateIdentity,
  MATRIX_IDS,
  PERFORMANCE_GATE_PROTOCOL_VERSION,
  STAT_SHAPE,
  validateExactMatrix,
  validateRawStat,
} from "./gate-protocol.js";
import type { Stat } from "./stats.js";
/** Protocol mirror; every real auto-fit result must report and match Grid's runtime limit. */
export const RANGE_AUTO_FIT_CHUNK_CELLS = 16_384;

export const RANGE_WORKLOADS = [
  "style merge and clear",
  "range clear",
  "sparse setRange",
  "dense setBlock",
  "clipboard bulk read",
  "datasource revision retention",
  "large exact auto-fit",
] as const;

export interface RangeStructuralResult {
  readonly rows: number;
  readonly workload: (typeof RANGE_WORKLOADS)[number];
  readonly addressedCells: number;
  readonly timingSamplesMs: readonly number[];
  readonly timing: Stat;
  readonly heapDeltaBytes: number;
  readonly wasmDeltaBytes: number;
  readonly documentOperationCount: number;
  readonly jsPatchObjectCount: number;
  readonly ffiCalls: number;
  readonly maxTransferredArrayLength: number;
  readonly retainedRevisionPointsBefore: number;
  readonly retainedRevisionRectanglesBefore: number;
  readonly retainedRevisionPointsAfter: number;
  readonly retainedRevisionRectanglesAfter: number;
  readonly maxVisibleWindowCells: number;
  readonly autoFitChunkCellLimit: number;
  readonly visibleWindowRequests: number;
  readonly scheduledChunks: number;
  readonly historyBytes: number;
  readonly outputSentinel: string;
}

export interface RangeGateArtifact extends GateIdentity {
  readonly results: readonly RangeStructuralResult[];
}

function range_result_key(result: Pick<RangeStructuralResult, "rows" | "workload">): string {
  return `${result.rows}:${result.workload}`;
}

function range_shape(mode: BenchmarkMode): Shape {
  return object({
    protocolVersion: literal(PERFORMANCE_GATE_PROTOCOL_VERSION),
    mode: literal(mode),
    matrixId: literal(MATRIX_IDS.range[mode]),
    results: list(
      object({
        rows: number({ min: 1, integer: true }),
        workload: oneOf(RANGE_WORKLOADS),
        addressedCells: COUNT,
        timingSamplesMs: list(NON_NEGATIVE),
        timing: STAT_SHAPE,
        heapDeltaBytes: COUNT,
        wasmDeltaBytes: COUNT,
        documentOperationCount: COUNT,
        jsPatchObjectCount: COUNT,
        ffiCalls: COUNT,
        maxTransferredArrayLength: COUNT,
        retainedRevisionPointsBefore: COUNT,
        retainedRevisionRectanglesBefore: COUNT,
        // A completed workload releases every revision it retained.
        retainedRevisionPointsAfter: literal(0),
        retainedRevisionRectanglesAfter: literal(0),
        maxVisibleWindowCells: COUNT,
        autoFitChunkCellLimit: COUNT,
        visibleWindowRequests: COUNT,
        scheduledChunks: COUNT,
        historyBytes: COUNT,
        outputSentinel: text({ empty: true }),
      }),
    ),
  });
}
const RANGE_SHAPES = { smoke: range_shape("smoke"), full: range_shape("full") };

export function validateRangeArtifact(
  value: unknown,
  mode: BenchmarkMode,
  file = "range output",
): RangeGateArtifact {
  checkEvidence<RangeGateArtifact>(RANGE_SHAPES[mode], value, file);
  const artifact = value;
  const row_counts = mode === "smoke" ? [10_000] : [10_000, 100_000, 1_000_000];
  const expected = row_counts.flatMap((rows) =>
    RANGE_WORKLOADS.map((workload) => `${rows}:${workload}`),
  );
  validateExactMatrix(
    "range",
    expected,
    artifact.results.map((result) => range_result_key(result)),
  );

  for (const result of artifact.results) {
    const path = `range.${range_result_key(result)}`;
    validateRawStat(result.timingSamplesMs, result.timing, `${path}.timing`);

    switch (result.workload) {
      case "style merge and clear":
        if (result.documentOperationCount !== 2 || result.jsPatchObjectCount !== 2) {
          throw new Error(`${path} must use exactly two compact range-style operations`);
        }
        if (result.maxTransferredArrayLength > 4) {
          throw new Error(`${path} transferred style arrays larger than the distinct-style bound`);
        }
        break;
      case "range clear":
        if (result.documentOperationCount !== 1 || result.jsPatchObjectCount !== 1) {
          throw new Error(`${path} must keep a dense clear to one operation object`);
        }
        if (result.maxTransferredArrayLength !== 0) {
          throw new Error(`${path} dense clear must not transfer a per-cell array`);
        }
        break;
      case "sparse setRange":
        if (result.documentOperationCount !== 1 || result.jsPatchObjectCount !== 4) {
          throw new Error(
            `${path} must allocate only one range patch plus three sparse cell patches`,
          );
        }
        break;
      case "dense setBlock":
        if (result.documentOperationCount !== 1 || result.jsPatchObjectCount !== 1) {
          throw new Error(`${path} must use one dense block operation`);
        }
        if (result.maxTransferredArrayLength !== result.addressedCells) {
          throw new Error(`${path} dense transfer length must equal its necessary block payload`);
        }
        break;
      case "clipboard bulk read": {
        const selected_cells = Math.min(result.rows, 10_000);
        if (
          result.addressedCells !== selected_cells ||
          result.documentOperationCount !== 0 ||
          result.jsPatchObjectCount !== selected_cells ||
          result.ffiCalls > 4 ||
          result.maxTransferredArrayLength < selected_cells * 2 ||
          result.maxTransferredArrayLength > selected_cells * 3 + 32 ||
          result.outputSentinel !== JSON.stringify(["first", null])
        ) {
          throw new Error(
            `${path} did not preserve bounded bulk clipboard evidence: ${JSON.stringify({
              addressedCells: result.addressedCells,
              documentOperationCount: result.documentOperationCount,
              jsPatchObjectCount: result.jsPatchObjectCount,
              ffiCalls: result.ffiCalls,
              transferredElements: result.maxTransferredArrayLength,
              outputSentinel: result.outputSentinel,
            })}`,
          );
        }
        break;
      }
      case "datasource revision retention":
        if (
          result.retainedRevisionPointsBefore !== 2 ||
          result.retainedRevisionRectanglesBefore !== 2
        ) {
          throw new Error(
            `${path} must retain two sparse points and two dense rectangles in flight`,
          );
        }
        break;
      case "large exact auto-fit":
        if (result.autoFitChunkCellLimit !== RANGE_AUTO_FIT_CHUNK_CELLS) {
          throw new Error(`${path} reported a stale auto-fit chunk-cell limit`);
        }
        if (result.maxVisibleWindowCells > result.autoFitChunkCellLimit) {
          throw new Error(`${path} exceeded the auto-fit chunk-cell limit`);
        }
        if (result.visibleWindowRequests < 2 || result.scheduledChunks < 2) {
          throw new Error(`${path} did not prove yielded chunked auto-fit work`);
        }
        break;
    }
  }
  return artifact;
}
