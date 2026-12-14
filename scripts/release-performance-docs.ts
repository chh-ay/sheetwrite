import { captureReleaseProblem, parseEngineBaselineLabel } from "../bench/src/gate-protocol.js";
import {
  excelFunctionNames,
  formatBytes,
  formatCaptureTime,
  formatCount,
  formatMs,
  formatRatio,
  formatRatioNumber,
  html,
  provenanceList,
  readableId,
  shortHash,
} from "./evidence-format.js";
import {
  captureNote,
  FASTEST_TO_P95,
  fastestToP95,
  type MachineEvidence,
  machineGroups,
  perfFigure,
} from "./perf-figures.js";

interface CaptureMeta {
  commit: string;
  dirty: boolean;
  timestamp: string;
  cpu?: string;
  machine?: string;
  memoryMax?: string;
  bun?: string;
  node?: string;
  npm?: string;
  kernel?: string;
}

/**
 * Release-specific methodology notes. They live in the capture metadata next to
 * the evidence they explain, so this renderer stays the same between releases.
 */
interface ReleaseCaptureNotes {
  /** `sheetwrite-<release>-capture-metadata-v1`, naming the release that was captured. */
  protocol: string;
  captureCommit: string;
  /**
   * Present when the capture measured a commit whose packages do not carry the
   * captured release yet (`SHEETWRITE_BENCH_RELEASE`): the release, and the core
   * version at `captureCommit`.
   */
  releaseOverride?: { release: string; coreVersion: string };
  publicationNotes: Array<{ title: string; paragraphs: string[] }>;
}

interface ReleaseComparisonMeta extends CaptureMeta {
  effectiveCpuAffinityBySuite: Record<string, string>;
}

interface Timing {
  median: number;
  p95: number;
  min: number;
  max: number;
  mean: number;
  stddev: number;
  iters: number;
}

interface ChartTrackingEvidence {
  schemaVersion: 1;
  protocol: "sheetwrite-chart-tracking-v2";
  mode: "full";
  meta: CaptureMeta;
  samples: number;
  warmups: number;
  baseline: Timing;
  rows: Array<{
    chartCount: number;
    source: "literal" | "formula";
    scenario: "outside" | "inside" | "literal-dependency-edit";
    commitMs: Timing;
    baselineMs: Timing;
    eventMs: Timing | null;
    /** Absent in captures made before resolution was timed. */
    resolveMs?: Timing | null;
    expectedEvents: number;
    expectedCharts: number;
    /** Minimum charts whose source value changed; absent in older captures. */
    requiredCharts?: number;
    resolutionsPerCommit: number;
    /** Untimed commits before the samples; absent in older captures. */
    warmupCommits?: number;
  }>;
  /** Absent in captures made before cold rows were measured. */
  coldSamples?: number;
  coldRows?: Array<{
    chartCount: number;
    source: "literal" | "formula";
    scenario: "outside" | "inside";
    firstMs: Timing;
  }>;
}

interface PivotEvidence {
  schemaVersion: 1;
  protocol: "sheetwrite-pivot-v1";
  mode: "full";
  meta: CaptureMeta;
  sourceRows: number;
  rowFields: number;
  columnFields: number;
  valueFields: number;
  buildMs: Timing;
  editMs: Timing;
  donorKeyEditMs: Timing;
  maxBuildMs: Timing;
  maxExtremeEditMs: Timing;
  retainedBytesBeforePivot: number;
  retainedBytesWithPivot: number;
  retainedBytesPerPivot: number;
  status: number[];
}

function nonnegative(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

function timing(value: unknown): value is Timing {
  if (value === null || typeof value !== "object") return false;

  const stat = value as Timing;

  return (
    [stat.median, stat.p95, stat.min, stat.max, stat.mean, stat.stddev].every(nonnegative) &&
    Number.isInteger(stat.iters) &&
    stat.iters > 0 &&
    stat.min <= stat.median &&
    stat.median <= stat.p95 &&
    stat.p95 <= stat.max
  );
}

export function validateChartTrackingArtifact(
  value: Record<string, unknown>,
): ChartTrackingEvidence | string {
  const artifact = value as unknown as ChartTrackingEvidence;

  if (
    artifact.schemaVersion !== 1 ||
    artifact.protocol !== "sheetwrite-chart-tracking-v2" ||
    artifact.mode !== "full"
  ) {
    return "artifact is not a full-mode chart-tracking v2 capture";
  }

  if (
    !Number.isInteger(artifact.samples) ||
    artifact.samples <= 0 ||
    !Number.isInteger(artifact.warmups) ||
    artifact.warmups < 0 ||
    !timing(artifact.baseline) ||
    !Array.isArray(artifact.rows) ||
    artifact.rows.length === 0
  ) {
    return "chart-tracking capture has no complete timing sample";
  }

  const keys = new Set<string>();

  for (const row of artifact.rows) {
    const key = `${row.chartCount}/${row.source}/${row.scenario}`;

    if (
      keys.has(key) ||
      !Number.isInteger(row.chartCount) ||
      row.chartCount < 0 ||
      !["literal", "formula"].includes(row.source) ||
      !["outside", "inside", "literal-dependency-edit"].includes(row.scenario) ||
      !timing(row.commitMs) ||
      !timing(row.baselineMs) ||
      row.commitMs.iters !== artifact.samples ||
      (row.eventMs !== null && !timing(row.eventMs)) ||
      (row.resolveMs !== undefined && row.resolveMs !== null && !timing(row.resolveMs)) ||
      ![row.expectedEvents, row.expectedCharts, row.resolutionsPerCommit].every(nonnegative) ||
      (row.requiredCharts !== undefined &&
        (!nonnegative(row.requiredCharts) || row.requiredCharts > row.expectedCharts)) ||
      (row.warmupCommits !== undefined && !nonnegative(row.warmupCommits))
    ) {
      return "chart-tracking capture contains invalid or duplicate measurements";
    }

    keys.add(key);
  }

  const cold_keys = new Set<string>();
  for (const row of artifact.coldRows ?? []) {
    const key = `${row.chartCount}/${row.source}/${row.scenario}`;
    if (
      cold_keys.has(key) ||
      !Number.isInteger(row.chartCount) ||
      row.chartCount < 0 ||
      !["literal", "formula"].includes(row.source) ||
      !["outside", "inside"].includes(row.scenario) ||
      !timing(row.firstMs) ||
      row.firstMs.iters !== artifact.coldSamples
    ) {
      return "chart-tracking capture contains invalid or duplicate cold measurements";
    }
    cold_keys.add(key);
  }

  return artifact;
}

export function validatePivotArtifact(value: Record<string, unknown>): PivotEvidence | string {
  const artifact = value as unknown as PivotEvidence;

  if (
    artifact.schemaVersion !== 1 ||
    artifact.protocol !== "sheetwrite-pivot-v1" ||
    artifact.mode !== "full"
  ) {
    return "artifact is not a full-mode pivot capture";
  }

  if (
    ![artifact.sourceRows, artifact.rowFields, artifact.columnFields, artifact.valueFields].every(
      (value) => Number.isInteger(value) && value > 0,
    ) ||
    ![
      artifact.buildMs,
      artifact.editMs,
      artifact.donorKeyEditMs,
      artifact.maxBuildMs,
      artifact.maxExtremeEditMs,
    ].every(timing) ||
    ![
      artifact.retainedBytesBeforePivot,
      artifact.retainedBytesWithPivot,
      artifact.retainedBytesPerPivot,
    ].every(nonnegative) ||
    !Array.isArray(artifact.status) ||
    artifact.status[0] !== 0
  ) {
    return "pivot capture has invalid measurements or a failed pivot status";
  }

  return artifact;
}

/** A systemd `MemoryMax` such as `8G` in binary units: "8 GiB". */
function memory_cap(memory_max: string): string {
  const sized = /^(\d+)([KMGT])$/u.exec(memory_max);
  return sized === null ? memory_max : `${sized[1]} ${sized[2]}iB`;
}

function provenance(meta: CaptureMeta, source: string, time_label = "Captured"): string[] {
  return provenanceList([
    [time_label, `${formatCaptureTime(meta.timestamp)} UTC`],
    ["Commit", `${shortHash(meta.commit)} clean worktree`],
    ...(meta.cpu === undefined ? [] : [["CPU", html(meta.cpu)] as [string, string]]),
    ...(meta.machine === undefined ? [] : [["Machine", html(meta.machine)] as [string, string]]),
    ...(meta.memoryMax === undefined
      ? []
      : [["Capture memory cap", html(memory_cap(meta.memoryMax))] as [string, string]]),
    ...(meta.bun === undefined ? [] : [["Bun", html(meta.bun)] as [string, string]]),
    ...(meta.node === undefined ? [] : [["Node executable", html(meta.node)] as [string, string]]),
    ...(meta.npm === undefined ? [] : [["npm", html(meta.npm)] as [string, string]]),
    ...(meta.kernel === undefined ? [] : [["Kernel", html(meta.kernel)] as [string, string]]),
    ["Raw artifact", `<code>${html(source)}</code>`],
  ]);
}

export function renderChartTrackingSection(
  evidence: ChartTrackingEvidence,
  source: string,
  machines: readonly MachineEvidence<ChartTrackingEvidence>[],
): string[] {
  const outside = evidence.rows.find(
    (row) => row.chartCount === 2_000 && row.source === "literal" && row.scenario === "outside",
  );
  const largest = evidence.rows.find(
    (row) => row.chartCount === 20_000 && row.source === "literal" && row.scenario === "outside",
  );

  if (outside === undefined || largest === undefined) {
    throw new Error("Full chart evidence needs the 2,000 and 20,000 chart outside-edit cases");
  }

  return [
    "## Chart source tracking",
    "",
    `On the Linux release machine, with 2,000 literal-source charts, an outside-source edit takes ${(outside.commitMs.median * 1_000).toFixed(2)} µs median / ${(outside.commitMs.p95 * 1_000).toFixed(2)} µs p95, versus ${(outside.baselineMs.median * 1_000).toFixed(2)} / ${(outside.baselineMs.p95 * 1_000).toFixed(2)} µs with no charts. No chart is reported or resolved. Median cost does not rise proportionally across 200, 2,000 and 20,000 charts in this capture. This is not an asymptotic guarantee: the 20,000-chart p95 is ${(largest.commitMs.p95 * 1_000).toFixed(2)} µs versus ${(largest.baselineMs.p95 * 1_000).toFixed(2)} µs without charts.`,
    "",
    "These are transaction-tracking costs, not SVG drawing or browser frame times. The no-chart control belongs to the same 0.6 capture, not an older release. Formula-backed sources refresh conservatively on value commits; their full costs and event counts remain visible below.",
    "",
    ...provenance(evidence.meta, source),
    perfFigure({
      id: "chart-tracking",
      title: "Median commit time with tracked charts",
      unit: "ms",
      scale: "log",
      rowHeader: "Charts, source and edit",
      series: { base: "No charts", measured: "Commit with charts" },
      spreadLabel: FASTEST_TO_P95,
      groups: machineGroups(
        machines,
        (capture) =>
          capture.rows.map((row) => ({
            label: `${formatCount(row.chartCount)} charts · ${row.source} source · edit ${row.scenario}`,
            bars: [
              {
                label: "No charts",
                role: "base",
                stat: fastestToP95(row.baselineMs),
              },
              {
                label: "With charts",
                role: "measured",
                stat: fastestToP95(row.commitMs),
              },
            ],
          })),
        (capture) => captureNote(capture.meta),
      ),
      caption:
        "Each row compares a commit with that many tracked charts against the same edit with no charts, measured in the same run. The event time, when an event is expected, is in the raw artifact.",
    }),
    "",
    "### Tracking checkpoints",
    "",
    "Event timings are omitted when no event is expected. Counts below are checked for every commit. Chart views are resolved only after the timer stops.",
    "",
    "| Charts | Source | Edit | Expected events | Expected charts | Resolutions / commit |",
    "| ---: | --- | --- | ---: | ---: | ---: |",
    ...evidence.rows.map(
      (row) =>
        `| ${row.chartCount} | ${row.source} | ${row.scenario} | ${row.expectedEvents} | ${row.expectedCharts} | ${row.resolutionsPerCommit} |`,
    ),
    "",
    `Each commit series contains ${evidence.samples} measured samples after ${evidence.warmups} warmups.`,
    "",
    "Each chart reads two cells on its own row in one contiguous source region. Owners hold at most 100 charts per sheet. Inside edits change the second cell of chart 0's source and must report exactly that chart for literal sources. For formula sources, the row named literal-dependency-edit changes the literal second cell that chart 0's formula reads. The formula stays in place, so the index is not rebuilt. The conservative policy still reports every computed chart. A formula-replacement edit, which rebuilds the index, is not measured in 0.6. After each commit, an untimed check confirms the dependent formula value changed and the expected charts were reported. Outside edits occur after the source region. They must trigger no event or view resolution for literal sources. Both formula cases report every computed chart, so their cost can grow with chart count. View resolution and value checks run after the timer stops. Event latency ends on entry to the callback. Setup is untimed. Outside edits still query source-index blocks; a silent event stream is not a constant-cost guarantee.",
    "",
    "Reproduce with:",
    "",
    '```sh verify title="Chart source-tracking evidence"',
    "bun run --filter @sheetwrite/bench bench:charts",
    "```",
    "",
  ];
}

export function renderPivotSection(
  evidence: PivotEvidence,
  source: string,
  machines: readonly MachineEvidence<PivotEvidence>[],
): string[] {
  return [
    "## Incremental pivot engine",
    "",
    `On the Linux release machine, over ${formatCount(evidence.sourceRows)} source rows, the SUM/AVERAGE build takes ${evidence.buildMs.median.toFixed(3)} ms median (${evidence.buildMs.p95.toFixed(3)} ms p95), versus ${evidence.editMs.median.toFixed(4)} ms median (${evidence.editMs.p95.toFixed(4)} ms p95) for an incremental value edit. The matrix has ${evidence.rowFields} row fields, ${evidence.columnFields} column field, and ${evidence.valueFields} value fields. Build and incremental edit timings describe different operations on the same engine, not a 0.5-versus-0.6 speedup.`,
    "",
    ...provenance(evidence.meta, source),
    perfFigure({
      id: "pivot",
      title: "Median pivot operation time",
      unit: "ms",
      scale: "log",
      rowHeader: "Operation",
      spreadLabel: FASTEST_TO_P95,
      groups: machineGroups(
        machines,
        (capture) =>
          (
            [
              ["SUM / AVERAGE build", capture.buildMs],
              ["Value edit", capture.editMs],
              ["Donor-key edit", capture.donorKeyEditMs],
              ["MAX build", capture.maxBuildMs],
              ["MAX extreme-value edit", capture.maxExtremeEditMs],
            ] satisfies Array<[string, Timing]>
          ).map(([label, stat]) => ({
            label,
            bars: [{ label: "", role: "measured", stat: fastestToP95(stat) }],
          })),
        (capture) => captureNote(capture.meta),
      ),
    }),
    "",
    "### Retained pivot memory",
    "",
    "| Measurement | Bytes |",
    "| --- | ---: |",
    `| Before pivot | ${formatBytes(evidence.retainedBytesBeforePivot)} |`,
    `| With pivot | ${formatBytes(evidence.retainedBytesWithPivot)} |`,
    `| Pivot increment | ${formatBytes(evidence.retainedBytesPerPivot)} |`,
    "",
    "Retained engine allocation is not process peak RSS. Each edit sample is normalized per edit by the capture harness. The harness checks pivot status and edited aggregates before accepting its measurements.",
    "",
    "Reproduce with:",
    "",
    '```sh verify title="Incremental pivot evidence"',
    "bun run --filter @sheetwrite/bench bench:pivot -- --output results/pivot-results.json",
    "```",
    "",
  ];
}

/** The two releases a comparison measures, as its artifact names them. */
interface ReleasePair {
  /** The baseline release, e.g. `0.6.2`. */
  base: string;
  /** The captured release, e.g. `0.7.0`. */
  candidate: string;
  /** The candidate's release line, which both sides' core and harness belong to, e.g. `0.7`. */
  candidateLine: string;
}

interface ReleaseComparisonEvidence {
  schemaVersion: 1;
  protocol: "sheetwrite-release-comparison-v1";
  meta: ReleaseComparisonMeta;
  captureMetadata: ReleaseCaptureNotes;
  base: { ref: string; commit: string };
  candidate: { commit: string; dirty: boolean; captureRecords?: unknown[] };
  /** Derived by `validateReleaseComparisonArtifact`, not stored in the artifact. */
  releases: ReleasePair;
  suites: Array<{
    artifact: string;
    status: "compared" | "new-only" | "missing-candidate";
    comparisonLabel: string;
    base: { commit: string; timestamp: string | null } | null;
    candidate: {
      commit: string;
      dirty: boolean | null;
      timestamp: string | null;
    } | null;
    baselineCapture: { timestamp: string } | null;
    candidateCapture: { timestamp: string };
    threshold: { kind: string; source: string; description: string };
    metrics: Array<{
      key: string;
      unit: "ms" | "ns" | "bytes" | "count" | "ratio";
      rounds: { base: number; candidate: number };
      base: { median: number; p95: number } | null;
      candidate: { median: number; p95: number } | null;
      medianRatio: number | null;
      p95Ratio: number | null;
      verdict: string;
      ceilingPassed?: boolean;
      note?: string;
    }>;
  }>;
}

const CAPTURE_METADATA_PROTOCOL = /^sheetwrite-((\d+\.\d+)\.\d+)-capture-metadata-v1$/u;
const RELEASE_VERSION = /^\d+\.\d+\.\d+$/u;

/**
 * The release pair, read from the artifact: the capture metadata names the
 * captured release, and every suite's comparison label names the baseline,
 * either alone or as `<baseline> engine (WASM) under <line> core and harness`.
 * All of them must agree, so the page cannot name a pair the evidence does not.
 */
function release_pair_of(protocol: unknown, labels: readonly string[]): ReleasePair | undefined {
  const captured = typeof protocol === "string" ? CAPTURE_METADATA_PROTOCOL.exec(protocol) : null;
  const candidate = captured?.[1];
  const candidate_line = captured?.[2];
  if (candidate === undefined || candidate_line === undefined) return undefined;

  const bases = new Set<string>();
  for (const label of labels) {
    const engine = parseEngineBaselineLabel(label);
    if (engine !== undefined && engine.harnessVersion !== candidate_line) return undefined;
    bases.add(engine?.engineVersion ?? label);
  }
  const [base] = bases;
  if (bases.size !== 1 || base === undefined || !RELEASE_VERSION.test(base)) return undefined;

  return { base, candidate, candidateLine: candidate_line };
}

export function validateReleaseComparisonArtifact(
  value: Record<string, unknown>,
): ReleaseComparisonEvidence | string {
  const artifact = value as unknown as ReleaseComparisonEvidence;

  if (
    artifact.schemaVersion !== 1 ||
    artifact.protocol !== "sheetwrite-release-comparison-v1" ||
    artifact.candidate?.dirty !== false ||
    artifact.candidate.commit !== artifact.meta?.commit ||
    artifact.captureMetadata?.captureCommit !== artifact.candidate.commit ||
    !Array.isArray(artifact.captureMetadata.publicationNotes) ||
    artifact.captureMetadata.publicationNotes.some(
      (note) =>
        typeof note?.title !== "string" ||
        !Array.isArray(note.paragraphs) ||
        note.paragraphs.some((paragraph) => typeof paragraph !== "string"),
    ) ||
    artifact.meta.effectiveCpuAffinityBySuite === null ||
    typeof artifact.meta.effectiveCpuAffinityBySuite !== "object" ||
    typeof artifact.base?.ref !== "string" ||
    typeof artifact.base.commit !== "string" ||
    !Array.isArray(artifact.suites) ||
    artifact.suites.length === 0
  ) {
    return "artifact is not a clean-tree release comparison";
  }

  for (const suite of artifact.suites) {
    if (
      typeof suite.artifact !== "string" ||
      typeof suite.comparisonLabel !== "string" ||
      !["compared", "new-only", "missing-candidate"].includes(suite.status) ||
      typeof suite.threshold?.description !== "string" ||
      typeof suite.threshold.source !== "string" ||
      !Array.isArray(suite.metrics) ||
      suite.candidate?.dirty === true
    ) {
      return "release comparison contains an invalid suite";
    }

    for (const metric of suite.metrics) {
      const measurements = [metric.base, metric.candidate].filter((stat) => stat !== null);

      if (
        typeof metric.key !== "string" ||
        typeof metric.verdict !== "string" ||
        (metric.note !== undefined && typeof metric.note !== "string") ||
        !["ms", "ns", "bytes", "count", "ratio"].includes(metric.unit) ||
        measurements.some((stat) => !nonnegative(stat.median) || !nonnegative(stat.p95)) ||
        [metric.medianRatio, metric.p95Ratio].some((ratio) => ratio !== null && !nonnegative(ratio))
      ) {
        return "release comparison contains invalid measurements";
      }
    }
  }

  const releases = release_pair_of(
    artifact.captureMetadata.protocol,
    artifact.suites.map((suite) => suite.comparisonLabel),
  );
  if (releases === undefined) return "release comparison does not name one release pair";
  const release_problem = captureReleaseProblem(
    releases.candidate,
    artifact.captureMetadata.releaseOverride,
    artifact.candidate.captureRecords ?? [],
  );
  if (release_problem !== undefined) return `release comparison: ${release_problem}`;

  return { ...artifact, releases };
}

function comparison_cell(value: string): string {
  return html(value).replaceAll("|", "&#124;").replaceAll("\n", " ");
}

type ComparisonMetric = ReleaseComparisonEvidence["suites"][number]["metrics"][number];

/** Key segments that only name a container, not what is measured. */
const CONTAINER_SEGMENTS = new Set([
  "analysis",
  "cells",
  "engines",
  "queries",
  "scenarios",
  "shared",
  "stat",
  "summaries",
  "timing",
  "values",
  "workloads",
]);

/**
 * A metric key as words: `workloads[id=countif-100k;size=100000].allocationStat.retainedBytes`
 * reads "Countif 100k · 100,000 · allocation stat · retained bytes". The raw key stays in the title.
 */
function metric_label(key: string): string {
  const parts: string[] = [];
  for (const segment of key.split(/\.(?![^[]*\])/u)) {
    const selector = /^\w+\[(.*)\]$/u.exec(segment);
    if (selector === null) {
      if (CONTAINER_SEGMENTS.has(segment)) continue;
      parts.push(/^\d+$/u.test(segment) ? formatCount(Number(segment)) : segment);
      continue;
    }
    for (const pair of (selector[1] ?? "").split(";")) {
      // A value may itself contain "=" (`key=engine=handsontable`), so split at the first one.
      const split = pair.indexOf("=");
      const name = split === -1 ? "" : pair.slice(0, split);
      const value = split === -1 ? pair : pair.slice(split + 1);
      if (!/^\d+$/u.test(value)) parts.push(value.slice(value.lastIndexOf("=") + 1));
      else
        parts.push(
          name === "rows" ? `${formatCount(Number(value))} rows` : formatCount(Number(value)),
        );
    }
  }
  const label = readableId(parts.join("."));
  return key.includes("workloads[id=") ? excelFunctionNames(label) : label;
}

/** A value in the unit a reader expects: µs/ms/s, ns, MiB, whole counts. */
function metric_value(value: number, unit: ComparisonMetric["unit"]): string {
  if (unit === "ms") return formatMs(value);
  if (unit === "ns")
    return value < 1000 ? `${value.toFixed(value < 10 ? 2 : 1)} ns` : formatMs(value / 1e6);
  if (unit === "bytes") return formatBytes(Math.round(value));
  if (unit === "count") return formatCount(Math.round(value));
  return value.toFixed(3);
}

function metric_stat(stat: ComparisonMetric["base"], unit: ComparisonMetric["unit"]): string {
  if (stat === null) return "—";
  const median = metric_value(stat.median, unit);
  const p95 = metric_value(stat.p95, unit);
  return median === p95 ? median : `${median} / ${p95}`;
}

const VERDICT_LABELS: Readonly<Record<string, string>> = {
  regression: "**Flagged**",
  improvement: "Faster beyond noise",
  "within-noise": "Within budget",
  faster: "Faster",
  slower: "Slower",
  unchanged: "Unchanged",
  removed: "Removed",
};

/**
 * The verdict a reader can check against the shown values: an unbudgeted faster or
 * slower row whose median ratio rounds to 1.00× reads unchanged.
 */
function shown_verdict(metric: ComparisonMetric): string {
  if (metric.verdict !== "faster" && metric.verdict !== "slower") return metric.verdict;
  const same =
    metric.medianRatio === null
      ? metric_stat(metric.base, metric.unit) === metric_stat(metric.candidate, metric.unit)
      : formatRatio(metric.medianRatio) === formatRatio(1);
  return same ? "unchanged" : metric.verdict;
}

function metric_row(
  metric: ComparisonMetric,
  releases: ReleasePair,
  leading: string[] = [],
): string {
  const label = `<span title="${html(metric.key)}">${comparison_cell(metric_label(metric.key))}</span>`;
  // A row can be flagged on its p95 alone, so show that ratio when it tells a different story.
  const p95 =
    metric.p95Ratio !== null &&
    metric.medianRatio !== null &&
    Math.abs(metric.p95Ratio - metric.medianRatio) >= 0.05
      ? ` (p95 ${formatRatio(metric.p95Ratio)})`
      : "";
  const change = metric.medianRatio === null ? "—" : `${formatRatio(metric.medianRatio)}${p95}`;
  // Bytes and counts get smaller or larger, not faster or slower.
  const sized = metric.unit === "bytes" || metric.unit === "count";
  const shown = shown_verdict(metric);
  const verdict_label =
    sized && shown === "faster"
      ? "Smaller"
      : sized && shown === "slower"
        ? "Larger"
        : shown === "new-only"
          ? `New in ${releases.candidateLine}`
          : (VERDICT_LABELS[shown] ?? comparison_cell(shown));
  const verdict = [
    verdict_label,
    ...(metric.note === undefined ? [] : [comparison_cell(metric.note)]),
    ...(metric.ceilingPassed === false ? ["ceiling failed"] : []),
  ].join(" · ");
  return `| ${[...leading, label, metric_stat(metric.base, metric.unit), metric_stat(metric.candidate, metric.unit), change, verdict].join(" | ")} |`;
}

/** A suite's artifact as a name: "formula-default-results.json" reads "Formula default". */
function suite_name(artifact: string): string {
  return readableId(artifact.replace(/(-results)?\.json$/u, ""));
}

/**
 * Rows that do not measure a Sheetwrite change of their own: Handsontable control
 * runs, and full-engine rows that repeat the formula tables' workloads.
 */
function is_control_or_repeat(key: string): boolean {
  return /engine=handsontable/u.test(key) || /\.shared\.workloads\[/u.test(key);
}

export function renderReleaseComparisonSection(
  evidence: ReleaseComparisonEvidence,
  source: string,
): string[] {
  // A text stamp may lack its own timestamp (the promoted render baseline); then
  // the receipt's scope start is the closest bound time, and is labeled as such.
  const capture_label = (
    stamp: { commit: string; timestamp: string | null } | null,
    scope: { timestamp: string } | null,
  ): string => {
    if (stamp === null) return "not available";
    const timestamp = stamp.timestamp ?? scope?.timestamp;
    if (timestamp === undefined) throw new Error("Missing bound capture timestamp");
    const origin = stamp.timestamp === null ? " · scope start" : "";
    return `${shortHash(stamp.commit)} · ${formatCaptureTime(timestamp)} UTC${origin}`;
  };
  const count = (suite: ReleaseComparisonEvidence["suites"][number], ...verdicts: string[]) =>
    suite.metrics.filter(
      (metric) => !is_control_or_repeat(metric.key) && verdicts.includes(shown_verdict(metric)),
    ).length;
  const others = (suite: ReleaseComparisonEvidence["suites"][number]) =>
    suite.metrics.filter((metric) => is_control_or_repeat(metric.key)).length;
  const flags = evidence.suites.flatMap((suite) =>
    suite.metrics
      .filter((metric) => metric.verdict === "regression")
      .map((metric) => ({ suite, metric })),
  );
  const affinities = Object.entries(evidence.meta.effectiveCpuAffinityBySuite).sort(
    ([left], [right]) => left.localeCompare(right),
  );
  const { base, candidate, candidateLine: candidate_line } = evidence.releases;
  const header = `| Measurement | ${base} median / p95 | ${candidate} median / p95 | Change | Result |`;
  // Each suite's spread of time changes: the lowest and highest median ratio
  // among Sheetwrite's own timed rows, the same Change values its table lists.
  const time_lanes = evidence.suites.flatMap((suite) => {
    const ratios = suite.metrics
      .filter(
        (metric) =>
          (metric.unit === "ms" || metric.unit === "ns") &&
          metric.medianRatio !== null &&
          !is_control_or_repeat(metric.key),
      )
      .map((metric) => formatRatioNumber(metric.medianRatio ?? Number.NaN));
    if (ratios.length === 0) return [];
    const sorted = [...new Set(ratios)].sort((left, right) => Number(left) - Number(right));
    const low = sorted[0];
    const high = sorted.at(-1);
    const words = low === high ? `${low} of the time` : `${low}–${high} of the time`;
    return [`${suite_name(suite.artifact)} · ${ratios.length} timed rows | Linux: ${words}`];
  });

  return [
    "## Release comparison",
    "",
    `### Sheetwrite ${candidate} compared with a fresh ${base} capture`,
    "",
    `Each suite ran once on ${base} and once on ${candidate}, on the same machine. Change is ${candidate} / ${base} for the median, with the p95 ratio in brackets when it differs: below 1.00× the new release takes less time or is smaller, above 1.00× it takes more or is larger. A suite with a documented budget marks rows beyond it as flagged; rows without a budget are only marked faster, slower, smaller or larger.`,
    "",
    `The summary counts Sheetwrite's own measurements. **Lower** and **higher** cover time, memory and counts alike; **same** is unchanged or within budget; **new** has no ${base} counterpart. **Apart** counts Handsontable control runs and full-engine rows that repeat the formula tables, so a change is not counted twice or credited to Sheetwrite.`,
    "",
    "| Suite | Rows | Lower | Higher | Same | New | Flagged | Apart |",
    "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ...evidence.suites.map(
      (suite) =>
        `| ${suite_name(suite.artifact)} | ${suite.metrics.length} | ${count(suite, "faster", "improvement")} | ${count(suite, "slower")} | ${count(suite, "unchanged", "within-noise")} | ${count(suite, "new-only")} | ${count(suite, "regression")} | ${others(suite)} |`,
    ),
    "",
    ...(time_lanes.length === 0
      ? []
      : [
          `Each suite's timed rows changed by the range below: the lowest and the highest median ratio of ${candidate} to ${base}, as its table lists them.`,
          "",
          `\`\`\`perf-lanes diagram title="Median time of ${candidate} against ${base}, lowest to highest row per suite" base="${base}"`,
          ...time_lanes,
          "```",
          "",
        ]),
    "### Flagged rows",
    "",
    `${flags.length} rows exceed their suite's budget or noise test. They stay listed here, not removed or adjusted against a control. A flag compares one capture of each release; it is not a controlled gate verdict.`,
    "",
    `| Suite | Measurement | ${base} median / p95 | ${candidate} median / p95 | Change | Result |`,
    "| --- | --- | ---: | ---: | ---: | --- |",
    ...flags.map(({ suite, metric }) =>
      metric_row(metric, evidence.releases, [
        `${suite_name(suite.artifact)}${is_control_or_repeat(metric.key) ? (/engine=handsontable/u.test(metric.key) ? " · Handsontable control" : " · repeat of formula table") : ""}`,
      ]),
    ),
    "",
    ...evidence.captureMetadata.publicationNotes.flatMap((note) => [
      `### ${html(note.title)}`,
      "",
      ...note.paragraphs.flatMap((paragraph) => [html(paragraph), ""]),
    ]),
    "### Capture conditions",
    "",
    `Both releases were captured on the same machine and toolchain, one suite at a time, each in its own scope with ${evidence.meta.memoryMax === undefined ? "a recorded memory cap" : `a memory cap of ${html(memory_cap(evidence.meta.memoryMax))}`}. The parent slice's memory-high counter must stay unchanged during a suite. Each suite uses the same effective CPU mask on both sides; the comparison refuses a mismatch.`,
    "",
    "| Suite | Effective CPU mask |",
    "| --- | --- |",
    ...affinities.map(([suite, mask]) => `| ${suite_name(suite)} | ${html(mask)} |`),
    "",
    "For data captures, a full garbage collection runs between samples, untimed. Each ingest sample also gets a fresh happy-dom document after the prior sample has released its store or grid. Both versions use data protocol v2. Mixed protocol versions are rejected.",
    "",
    `Formula tables compare the ${base} engine (WASM) under the ${candidate_line} core and harness with the ${candidate_line} engine under that same core and harness. They isolate the engine difference only. The source records both commits and the hashes of the loaded binaries. Grid constant edits and Node initialization time current-core paths, so those measurements are ${candidate_line}-only and have no version ratio.`,
    "",
    ...provenance(evidence.meta, source, "Comparison generated"),
    `Comparison base: <code>${html(evidence.base.ref)}</code> at ${shortHash(evidence.base.commit)}. Candidate: ${shortHash(evidence.candidate.commit)}.`,
    "",
    "### Every measurement",
    "",
    "Each suite's full table, closed. Hover a measurement for its key in the raw artifact.",
    "",
    ...evidence.suites.flatMap((suite) => {
      const flagged = count(suite, "regression");
      return [
        `<details class="bench-all"><summary>${html(suite_name(suite.artifact))} · ${suite.metrics.length} measurements${flagged === 0 ? "" : ` · ${flagged} flagged`}</summary>`,
        "",
        `Artifact <code>bench/results/${html(suite.artifact)}</code>. Baseline: ${html(suite.comparisonLabel)}, ${capture_label(suite.base, suite.baselineCapture)}. Candidate: ${capture_label(suite.candidate, suite.candidateCapture)}.`,
        "",
        `Threshold: **${html(suite.threshold.kind)}**. ${html(suite.threshold.description)} Source: <code>${html(suite.threshold.source)}</code>.`,
        "",
        header,
        "| --- | ---: | ---: | ---: | --- |",
        ...suite.metrics.map((metric) => metric_row(metric, evidence.releases)),
        "",
        "</details>",
        "",
      ];
    }),
    "Generate from captured artifacts without running benchmarks:",
    "",
    '```sh verify title="Release comparison artifact"',
    "cd bench",
    `bun src/release-comparison.ts --base-ref ${evidence.base.ref} --baseline-results-dir results/releases/${base} --output results/release-comparison.json`,
    "```",
    "",
  ];
}
