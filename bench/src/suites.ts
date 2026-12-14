/**
 * Every benchmark suite the release capture, the machine capture, `bench:verify`
 * and the Performance pages run, declared once.
 */
import { CONTROLLED_BASELINE_MINIMUM_ROUNDS } from "./controlled-baseline.js";

/** `bun run` arguments from `bench/`: a package script or a source file, then its options. */
type BenchCommand = readonly string[];

/** Replaced with `--xlsx-baseline-root` at run time. */
export const XLSX_BASELINE_ROOT_TOKEN = "{xlsx-baseline-root}";
const SMOKE_DIRECTORY = "results/smoke";

export interface BenchSuite {
  readonly name: string;
  /** Artifact file names under the results directory that the Performance pages read. */
  readonly artifacts?: readonly string[];
  /** Release capture commands, in order. */
  readonly capture?: readonly BenchCommand[];
  /** Release capture rehearsal; absent when the suite has no smoke matrix. */
  readonly smoke?: readonly BenchCommand[];
  /** Another machine's command when it differs from `capture`; null keeps the suite on the release machine. */
  readonly machine?: BenchCommand | null;
  /** Script `bench:verify` runs with `--smoke`; the suite name is its gate family. */
  readonly verify?: string;
  /** Environment of every capture, rehearsal and machine command of the suite. */
  readonly env?: Readonly<Record<string, string>>;
}

function smoke(script: string, artifact: string, ...options: string[]): BenchCommand[] {
  return [[script, "--smoke", "--output", `${SMOKE_DIRECTORY}/${artifact}`, ...options]];
}

/**
 * In release capture order: the browser capture is the longest run, so it
 * starts first, and the regression baseline is recorded last, on the frozen
 * harness, after every evidence artifact of this commit exists.
 */
export const BENCH_SUITES: readonly BenchSuite[] = [
  {
    name: "render-scale",
    artifacts: ["render-scale.json"],
    capture: [["bench:render:scale"]],
    smoke: smoke(
      "src/render-driver.ts",
      "render-scale.json",
      "--markdown-output",
      `${SMOKE_DIRECTORY}/render-scale.md`,
    ),
  },
  {
    name: "interaction",
    artifacts: ["interaction-results.json"],
    capture: [["bench:interaction"]],
    smoke: smoke("src/interaction-bench.ts", "interaction-results.json"),
    verify: "src/interaction-bench.ts",
  },
  {
    name: "paged",
    artifacts: ["paged-results.json"],
    capture: [["bench:paged"]],
    smoke: smoke("src/paged-bench.ts", "paged-results.json"),
    verify: "src/paged-bench.ts",
  },
  {
    name: "data",
    artifacts: ["data-results.json"],
    capture: [["bench:data"]],
    smoke: smoke("src/data-bench.ts", "data-results.json"),
    verify: "src/data-bench.ts",
  },
  {
    name: "core-paths",
    artifacts: ["core-paths-results.json"],
    capture: [["bench:core-paths"]],
    smoke: smoke("src/core-paths-bench.ts", "core-paths-results.json"),
  },
  {
    name: "chart-tracking",
    artifacts: ["chart-tracking-results.json"],
    capture: [["bench:charts"]],
    smoke: smoke("src/chart-tracking-bench.ts", "chart-tracking-results.json"),
  },
  { name: "pivot", artifacts: ["pivot-results.json"], capture: [["bench:pivot"]] },
  {
    name: "formula",
    artifacts: ["formula-results.json"],
    capture: [["bench:formula"]],
    smoke: smoke("src/formula-bench.ts", "formula-results.json"),
    // Output mode: `bench:formula` gates against the release machine's committed
    // capture, which another machine's timings cannot be held to.
    machine: ["src/formula-bench.ts", "--output", "results/formula-results.json"],
    verify: "src/formula-bench.ts",
  },
  {
    // The rows of the 0.7 default engine on the primary module alone; `formula`
    // measures every row with every family resident. Output mode, because a
    // gated capture writes over the gate baseline, `formula-results.json`.
    name: "formula-primary",
    artifacts: ["formula-primary-results.json"],
    capture: [["src/formula-bench.ts", "--output", "results/formula-primary-results.json"]],
    env: { SHEETWRITE_BENCH_ENGINE: "primary" },
  },
  {
    name: "xlsx",
    artifacts: ["xlsx-results.json"],
    capture: [["bench:xlsx", "--baseline-root", XLSX_BASELINE_ROOT_TOKEN]],
    smoke: smoke("src/xlsx-bench.ts", "xlsx-results.json"),
    verify: "src/xlsx-bench.ts",
  },
  { name: "range", verify: "src/range-bench.ts" },
  { name: "resource", verify: "src/resource-bench.ts" },
  { name: "datasource-prefetch", verify: "src/datasource-prefetch-bench.ts" },
  { name: "view-index", verify: "src/view-index-bench.ts" },
  {
    // A harness, protocol, or runner change invalidates the committed
    // fingerprint, so the release capture re-records the baseline from the
    // frozen harness: ten controlled rounds, then the promotion of that raw
    // artifact as a standalone, reviewable baseline diff. It pins the release
    // machine for local gates, so other machines do not capture it.
    name: "regression-baseline",
    artifacts: ["render-baseline-raw.json", "render-baseline.json"],
    capture: [
      [
        "src/render-driver.ts",
        "--rounds",
        String(CONTROLLED_BASELINE_MINIMUM_ROUNDS),
        "--output",
        "results/render-baseline-raw.json",
        "--markdown-output",
        "results/render-baseline-raw.md",
      ],
      [
        "src/generate-baseline.ts",
        "--input",
        "results/render-baseline-raw.json",
        "--power-mode",
        "balanced",
        "--concurrency",
        "1",
        "--write-baseline",
      ],
    ],
    machine: null,
  },
];

/** The suites the release capture runs, in its order. */
export const RELEASE_SUITES = BENCH_SUITES.filter(
  (suite): suite is BenchSuite & Required<Pick<BenchSuite, "artifacts" | "capture">> =>
    suite.capture !== undefined && suite.artifacts !== undefined,
);

/** Every artifact the evidence page publishes, in capture order. */
export const RELEASE_ARTIFACTS: readonly string[] = RELEASE_SUITES.flatMap(
  (suite) => suite.artifacts,
);

/** Shared coverage contract for per-suite scope receipts and comparison. */
export const RELEASE_SUITE_ARTIFACTS: ReadonlyMap<string, readonly string[]> = new Map(
  RELEASE_SUITES.map((suite) => [suite.name, suite.artifacts] as const),
);

/** Rehearsal commands that write artifacts, for the scratch-directory contract. */
export const RELEASE_SMOKE_COMMANDS: readonly BenchCommand[] = RELEASE_SUITES.flatMap(
  (suite) => suite.smoke ?? [],
);

/** The suites another machine captures, each with its one command. */
export const MACHINE_CAPTURE_SUITES = RELEASE_SUITES.flatMap((suite) => {
  const command = suite.machine === undefined ? suite.capture[0] : suite.machine;
  return command === null || command === undefined ? [] : [{ ...suite, command }];
});

/** The suite that writes `artifact`. */
export function suiteOfArtifact(artifact: string): BenchSuite | undefined {
  return BENCH_SUITES.find((suite) => suite.artifacts?.includes(artifact));
}

/** How to reproduce `artifact` from the repository root, as the Performance pages show it. */
export function reproductionCommand(artifact: string): string {
  const suite = suiteOfArtifact(artifact);
  const [script = "", ...options] = suite?.capture?.[0] ?? [];
  const shown = options.map((option) =>
    option === XLSX_BASELINE_ROOT_TOKEN ? "<checkout of the baseline commit>" : option,
  );
  const environment = Object.entries(suite?.env ?? {}).map(([name, value]) => `${name}=${value} `);
  return `${environment.join("")}bun run --filter @sheetwrite/bench ${[script, ...(shown.length > 0 ? ["--", ...shown] : [])].join(" ")}`;
}
