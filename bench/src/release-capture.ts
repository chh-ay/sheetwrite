import { existsSync } from "node:fs";
import { resolve } from "node:path";

import { optionValue } from "./cli-options.js";
import { commandOutput } from "./harness.js";
import { RELEASE_SUITES, XLSX_BASELINE_ROOT_TOKEN } from "./suites.js";

const BENCH_ROOT = new URL("..", import.meta.url).pathname;
const REPOSITORY_ROOT = resolve(BENCH_ROOT, "..");
const SCRATCH_DIRECTORY = "results/smoke";
/** The codec checkout the XLSX capture compares against; see `bench:xlsx`. */
const XLSX_BASELINE_COMMIT = "87fadb72397947ea8c6ba576682925c7879579b8";

interface ArtifactStamp {
  readonly file: string;
  readonly commit: string;
  readonly dirty: boolean | undefined;
  readonly timestamp: string | undefined;
}

function run_step(
  name: string,
  command: readonly string[],
  env: Readonly<Record<string, string>> = {},
): void {
  const environment = Object.entries(env).map(([key, value]) => `${key}=${value} `);
  process.stderr.write(`\n=== ${name}: ${environment.join("")}bun run ${command.join(" ")}\n`);
  const child = Bun.spawnSync(["bun", "run", ...command], {
    cwd: BENCH_ROOT,
    env: { ...process.env, ...env },
    stdout: "inherit",
    stderr: "inherit",
  });
  if (child.exitCode !== 0) {
    throw new Error(`${name} capture failed with exit code ${child.exitCode}`);
  }
}

/**
 * Read an artifact's capture stamp. Every protocol states it as `meta` or
 * `metadata`; the promoted regression baseline states the commit under
 * `source` and carries no dirty flag of its own.
 */
async function artifact_stamp(path: string): Promise<ArtifactStamp | undefined> {
  const file = Bun.file(path);
  if (!(await file.exists())) return undefined;
  const value = (await file.json()) as {
    meta?: { commit?: unknown; dirty?: unknown; timestamp?: unknown };
    metadata?: { commit?: unknown; dirty?: unknown; timestamp?: unknown };
    source?: { commit?: unknown };
  };
  const stamp = value.meta ?? value.metadata ?? value.source;
  if (stamp === undefined) return undefined;
  const { commit } = stamp;
  if (typeof commit !== "string") return undefined;
  const dirty = "dirty" in stamp ? stamp.dirty : undefined;
  const timestamp = "timestamp" in stamp ? stamp.timestamp : undefined;
  return {
    file: path,
    commit,
    dirty: typeof dirty === "boolean" ? dirty : undefined,
    timestamp: typeof timestamp === "string" ? timestamp : undefined,
  };
}

/**
 * The XLSX capture compares the current tree against the pre-0.5.0 codec, so it
 * needs a prepared checkout of that commit before the run starts: failing here
 * costs seconds, failing after the browser capture costs the whole run.
 */
function require_xlsx_baseline_root(argument: string | undefined): string {
  if (argument === undefined) {
    throw new Error(
      `the release capture needs --xlsx-baseline-root: a checkout of ${XLSX_BASELINE_COMMIT} with its packages built, for example\n` +
        `  git worktree add ../sheetwrite-xlsx-baseline ${XLSX_BASELINE_COMMIT}\n` +
        `  (cd ../sheetwrite-xlsx-baseline && bun install --frozen-lockfile && bun run build:packages)`,
    );
  }
  if (!existsSync(resolve(argument))) {
    throw new Error(`--xlsx-baseline-root does not exist: ${argument}`);
  }
  return resolve(argument);
}

async function main(): Promise<void> {
  const args = process.argv.slice(2).filter((argument) => argument !== "--");
  const smoke = args.includes("--smoke");
  const xlsx_baseline_root = smoke
    ? ""
    : require_xlsx_baseline_root(optionValue(args, "--xlsx-baseline-root"));
  const commit = commandOutput(["git", "rev-parse", "HEAD"], REPOSITORY_ROOT);
  const dirty_tree =
    commandOutput(["git", "status", "--porcelain", "--untracked-files=no"], REPOSITORY_ROOT)
      .length > 0;
  if (dirty_tree) {
    throw new Error(
      "the working tree has uncommitted changes; every published artifact must stamp a clean commit",
    );
  }
  const results_dir = resolve(BENCH_ROOT, smoke ? SCRATCH_DIRECTORY : "results");
  process.stderr.write(
    [
      `release capture at ${commit.slice(0, 12)}${smoke ? " (smoke rehearsal)" : ""}`,
      smoke
        ? `writing rehearsals to ${results_dir}; tracked evidence is not touched`
        : `writing evidence to ${results_dir}`,
      smoke
        ? "the engine captures and the regression baseline have no smoke matrix and are skipped; run without --smoke for the release set"
        : "run on an otherwise idle machine, with no concurrent builds or timing captures; release comparison evidence needs each suite captured on its own through src/capture-scope.ts with BENCH_MEMORY_MAX=8G (non-formula suites on one reserved CPU, formula suites on the full CPU mask under exclusive quiet-machine isolation), as bench/README.md describes",
      "",
    ].join("\n"),
  );

  const captured: ArtifactStamp[] = [];
  for (const suite of RELEASE_SUITES) {
    const commands = smoke ? suite.smoke : suite.capture;
    if (commands === undefined) {
      process.stderr.write(`\n=== ${suite.name}: skipped (no smoke matrix)\n`);
      continue;
    }
    for (const command of commands) {
      run_step(
        suite.name,
        command.map((part) => (part === XLSX_BASELINE_ROOT_TOKEN ? xlsx_baseline_root : part)),
        suite.env,
      );
    }
    for (const artifact of suite.artifacts) {
      const stamp = await artifact_stamp(resolve(results_dir, artifact));
      if (stamp === undefined) {
        throw new Error(`${suite.name} did not write ${artifact} with a capture stamp`);
      }
      if (!smoke && (stamp.commit !== commit || stamp.dirty === true)) {
        throw new Error(`${artifact} does not stamp this clean commit ${commit}`);
      }
      captured.push(stamp);
    }
  }

  process.stderr.write(
    [
      "",
      smoke ? "smoke rehearsal complete:" : "release capture complete:",
      ...captured.map(
        (stamp) =>
          `  ${stamp.file}  ${stamp.commit.slice(0, 12)}${stamp.dirty === true ? " (dirty)" : ""}  ${stamp.timestamp ?? "no timestamp"}`,
      ),
      "",
      smoke
        ? "Nothing was published. Run without --smoke for the release evidence."
        : "Next: commit these artifacts, then `bun run docs:generate` regenerates the Performance pages in docs/src/content/docs/performance/ from them.",
      "",
    ].join("\n"),
  );
}

if (import.meta.main) await main();
