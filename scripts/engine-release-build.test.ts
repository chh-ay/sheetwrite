import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { NON_INCREMENTAL_ENV, runEngineReleaseBuild } from "./engine-release-build.js";

describe("runEngineReleaseBuild", () => {
  let root = "";
  let build = "";
  beforeEach(async () => {
    root = await mkdtemp(join(tmpdir(), "sheetwrite-engine-build-test-"));
    build = join(root, "build");
    // Stands in for a Cargo build through mbx: records the incremental settings
    // it ran with and writes mbx's build report with the requested count.
    await writeFile(
      build,
      [
        "#!/bin/sh",
        'env | grep -E "^(CARGO|MBX)_[A-Z_]*INCREMENTAL=" | sort >"$SEEN"',
        'if [ "$INCREMENTAL_COUNT" != none ]; then',
        '  printf \'{"version":5,"incremental_compilations":%s}\' "$INCREMENTAL_COUNT" >"$MBX_STATS_REPORT"',
        "fi",
        'exit "$EXIT_CODE"',
        "",
      ].join("\n"),
    );
    await chmod(build, 0o755);
  });
  afterEach(async () => {
    await rm(root, { recursive: true, force: true });
  });

  const run = (incremental_count: string, exit_code = "0"): Promise<number> =>
    runEngineReleaseBuild([build], {
      env: {
        PATH: process.env.PATH,
        SEEN: join(root, "seen"),
        INCREMENTAL_COUNT: incremental_count,
        EXIT_CODE: exit_code,
        MBX_LEARNED_INCREMENTAL: "1",
        CARGO_INCREMENTAL: "1",
      },
    });

  it("turns incremental compilation off over the caller's settings", async () => {
    expect(await run("0")).toBe(0);
    const seen = await readFile(join(root, "seen"), "utf8");
    expect(seen.trim().split("\n")).toEqual(
      Object.entries(NON_INCREMENTAL_ENV)
        .map(([name, value]) => `${name}=${value}`)
        .sort(),
    );
  });

  it("fails when mbx reports an incremental compilation", async () => {
    await expect(run("1")).rejects.toThrow("compiled 1 crate(s) incrementally");
  });

  it("returns the build's exit code, with or without an mbx report", async () => {
    expect(await run("none")).toBe(0);
    expect(await run("none", "3")).toBe(3);
  });
});
