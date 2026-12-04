import { delimiter, resolve } from "node:path";

/**
 * Runs `wasm-pack` with its arguments and `scripts/bin` first on `PATH`.
 * wasm-pack optimizes with the first `wasm-opt` on `PATH`, and
 * `scripts/bin/wasm-opt` is the output cache in `wasm-opt-cache.ts`, so an
 * engine whose code did not change skips wasm-opt. On Windows, where that
 * POSIX shell script cannot run, wasm-pack finds its own wasm-opt as before.
 */
const shim_directory = resolve(import.meta.dir, "bin");
const path =
  process.platform === "win32"
    ? process.env.PATH
    : [shim_directory, process.env.PATH].filter(Boolean).join(delimiter);
const child = Bun.spawn(["wasm-pack", ...process.argv.slice(2)], {
  env: { ...process.env, PATH: path },
  stdin: "inherit",
  stdout: "inherit",
  stderr: "inherit",
});
process.exitCode = await child.exited;
