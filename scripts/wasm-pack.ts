import { delimiter, resolve } from "node:path";

import { runEngineReleaseBuild } from "./engine-release-build.js";

/**
 * Runs `wasm-pack` with its arguments and `scripts/bin` first on `PATH`.
 * wasm-pack optimizes with the first `wasm-opt` on `PATH`, and
 * `scripts/bin/wasm-opt` is the output cache in `wasm-opt-cache.ts`, so an
 * engine whose code did not change skips wasm-opt. On Windows, where that
 * POSIX shell script cannot run, wasm-pack finds its own wasm-opt as before.
 * Its Cargo build compiles without incremental state (`engine-release-build.ts`).
 */
const shim_directory = resolve(import.meta.dir, "bin");
const path =
  process.platform === "win32"
    ? process.env.PATH
    : [shim_directory, process.env.PATH].filter(Boolean).join(delimiter);
process.exitCode = await runEngineReleaseBuild(["wasm-pack", ...process.argv.slice(2)], {
  env: { ...process.env, PATH: path },
});
