import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

/**
 * The engine's release profile compiles with fat LTO and one codegen unit.
 * An incremental compilation of the same source is a different program: mbx,
 * outside CI, compiled engine crates it had seen change with private
 * incremental state, and those builds had 17 more functions and ran lookups
 * and iterative finance up to 2.5 times slower than a clean build. Every
 * release build of the engine crates therefore runs with incremental
 * compilation off in Cargo and in mbx, whatever the local configuration says
 * (the environment wins over mbx's configuration files), and fails when mbx
 * reports that it compiled anything incrementally all the same.
 */
export const NON_INCREMENTAL_ENV: Readonly<Record<string, string>> = {
  CARGO_INCREMENTAL: "0",
  MBX_INCREMENTAL: "0",
  MBX_EAGER_INCREMENTAL: "0",
  MBX_LEARNED_INCREMENTAL: "0",
  MBX_SHARED_INCREMENTAL: "0",
};

interface MbxBuildReport {
  readonly incremental_compilations?: number;
}

/**
 * Runs a release build of engine crates (`cargo build --release …` or
 * `wasm-pack build …`) with incremental compilation off, and returns its exit
 * code. Throws when the build exits 0 but mbx's build report counts an
 * incremental compilation.
 */
export async function runEngineReleaseBuild(
  command: readonly string[],
  options: { readonly cwd?: string; readonly env?: Record<string, string | undefined> } = {},
): Promise<number> {
  const report_directory = await mkdtemp(join(tmpdir(), "sheetwrite-engine-build-"));
  const report = join(report_directory, "mbx-report.json");
  try {
    const child = Bun.spawn([...command], {
      cwd: options.cwd,
      env: { ...(options.env ?? process.env), ...NON_INCREMENTAL_ENV, MBX_STATS_REPORT: report },
      stdin: "inherit",
      stdout: "inherit",
      stderr: "inherit",
    });
    const exit_code = await child.exited;
    if (exit_code !== 0 || !existsSync(report)) return exit_code;
    const { incremental_compilations = 0 } = JSON.parse(
      await readFile(report, "utf8"),
    ) as MbxBuildReport;
    if (incremental_compilations > 0) {
      throw new Error(
        `${command.join(" ")} compiled ${incremental_compilations} crate(s) incrementally; ` +
          "release engines must be built without incremental compilation",
      );
    }
    return exit_code;
  } finally {
    await rm(report_directory, { recursive: true, force: true });
  }
}
