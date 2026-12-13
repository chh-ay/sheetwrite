import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import { chmod, mkdtemp, readdir, readFile, rm, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";

import {
  parseWasmOptCall,
  pruneWasmOptStore,
  wasmOptCacheKey,
  wasmOptStoreDirectory,
} from "./wasm-opt-cache.js";

const SHIM = resolve(import.meta.dir, "bin/wasm-opt");

describe("parseWasmOptCall", () => {
  it("reads the call wasm-pack makes", () => {
    expect(parseWasmOptCall(["in.wasm", "-o", "out.wasm", "--no-inline=*_family", "-O3"])).toEqual({
      input: "in.wasm",
      output: "out.wasm",
      flags: ["--no-inline=*_family", "-O3"],
    });
  });

  it("leaves calls that read or write other files uncached", () => {
    for (const args of [
      ["in.wasm", "-o", "out.wasm", "-O3", "-osm", "out.map"],
      ["in.wasm", "-o", "out.wasm", "--input-source-map=in.map"],
      ["in.wasm", "-o", "out.wasm", "--pass-arg", "some@value"],
      ["in.wasm", "-O3"],
      ["-O3", "in.wasm", "-o", "out.wasm"],
    ]) {
      expect(parseWasmOptCall(args)).toBeUndefined();
    }
  });
});

describe("wasmOptCacheKey", () => {
  it("changes with the wasm-opt version, each flag and their order, and the input", () => {
    const keys = [
      wasmOptCacheKey("wasm-opt version 117", ["-O3", "-g"], "a"),
      wasmOptCacheKey("wasm-opt version 118", ["-O3", "-g"], "a"),
      wasmOptCacheKey("wasm-opt version 117", ["-g", "-O3"], "a"),
      wasmOptCacheKey("wasm-opt version 117", ["-O3"], "a"),
      wasmOptCacheKey("wasm-opt version 117", ["-O3", "-g"], "b"),
    ];
    expect(new Set(keys).size).toBe(keys.length);
    expect(wasmOptCacheKey("wasm-opt version 117", ["-O3", "-g"], "a")).toBe(keys[0] ?? "");
  });
});

describe("wasmOptStoreDirectory", () => {
  it("is off, configured or under the user cache directory", () => {
    expect(wasmOptStoreDirectory({ SHEETWRITE_WASM_OPT_CACHE: "off" })).toBeUndefined();
    expect(wasmOptStoreDirectory({ SHEETWRITE_WASM_OPT_CACHE: "store" })).toBe(resolve("store"));
    expect(wasmOptStoreDirectory({ XDG_CACHE_HOME: "/cache" })).toBe("/cache/sheetwrite/wasm-opt");
  });
});

describe("the wasm-opt shim", () => {
  let root = "";
  beforeEach(async () => {
    root = await mkdtemp(join(tmpdir(), "sheetwrite-wasm-opt-cache-"));
    // Stands in for wasm-opt: records each optimization and writes the input plus its flags.
    await writeFile(
      join(root, "wasm-opt"),
      [
        "#!/bin/sh",
        'if [ "$1" = --version ]; then echo "wasm-opt version 0 (test)"; exit 0; fi',
        'echo run >>"$WASM_OPT_RUNS"',
        'input=$1 output=$3; shift 3; { cat "$input"; echo "$*"; } >"$output"',
        "",
      ].join("\n"),
    );
    await chmod(join(root, "wasm-opt"), 0o755);
    await writeFile(join(root, "in.wasm"), "engine v1\n");
  });
  afterEach(async () => {
    await rm(root, { recursive: true, force: true });
  });

  async function optimize(...flags: string[]): Promise<{ output: string; runs: number }> {
    const child = Bun.spawn([SHIM, join(root, "in.wasm"), "-o", join(root, "out.wasm"), ...flags], {
      env: {
        PATH: [dirname(SHIM), root, dirname(process.execPath), "/usr/bin", "/bin"].join(delimiter),
        HOME: root,
        SHEETWRITE_WASM_OPT_CACHE: join(root, "store"),
        WASM_OPT_RUNS: join(root, "runs"),
      },
      stdout: "inherit",
      stderr: "inherit",
    });
    expect(await child.exited).toBe(0);
    const runs = await readFile(join(root, "runs"), "utf8");
    return {
      output: await readFile(join(root, "out.wasm"), "utf8"),
      runs: runs.split("\n").filter(Boolean).length,
    };
  }

  it("runs wasm-opt once per input and flags, then restores its output", async () => {
    const first = await optimize("-O3", "-g");
    expect(first).toEqual({ output: "engine v1\n-O3 -g\n", runs: 1 });
    await rm(join(root, "out.wasm"));
    expect(await optimize("-O3", "-g")).toEqual(first);

    expect(await optimize("-Os")).toEqual({ output: "engine v1\n-Os\n", runs: 2 });
    await writeFile(join(root, "in.wasm"), "engine v2\n");
    expect(await optimize("-O3", "-g")).toEqual({ output: "engine v2\n-O3 -g\n", runs: 3 });
  });
});

describe("pruneWasmOptStore", () => {
  it("removes the least recently used entries until the store fits", async () => {
    const store = await mkdtemp(join(tmpdir(), "sheetwrite-wasm-opt-store-"));
    try {
      const entry_bytes = 10;
      for (const [index, name] of ["old", "middle", "new"].entries()) {
        const path = join(store, `${name}.wasm`);
        await writeFile(path, "x".repeat(entry_bytes));
        const used = new Date(Date.UTC(2026, 0, index + 1));
        await utimes(path, used, used);
      }
      await pruneWasmOptStore(store, 2 * entry_bytes);
      expect((await readdir(store)).sort()).toEqual(["middle.wasm", "new.wasm"]);
    } finally {
      await rm(store, { recursive: true, force: true });
    }
  });
});
