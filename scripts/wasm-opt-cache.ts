import { accessSync, constants, existsSync } from "node:fs";
import { copyFile, mkdir, readdir, readFile, rename, rm, stat, utimes } from "node:fs/promises";
import { homedir } from "node:os";
import { basename, delimiter, join, resolve } from "node:path";

import { captureProcess } from "./script-io.js";
import { BINARYEN_VERSION } from "./workspace-tooling.js";

/**
 * A content-addressed cache in front of `wasm-opt`.
 *
 * wasm-pack optimizes each `.wasm` it writes by running the first `wasm-opt`
 * on `PATH` as `wasm-opt <input> -o <output> <flags from Cargo.toml>`.
 * `scripts/wasm-pack.ts` puts `scripts/bin` first on `PATH`, so that call
 * lands here. The key covers the input's bytes, the `wasm-opt --version` of
 * the binary that would run and every flag, and wasm-opt is deterministic, so
 * a restored output is the file the same command would write: an engine whose
 * code did not change skips wasm-opt entirely.
 *
 *   SHEETWRITE_WASM_OPT_CACHE           store directory, or `off` to always run wasm-opt
 *   SHEETWRITE_WASM_OPT_CACHE_MAX_MIB   store budget; the least recently used entries go first
 */
const CACHE_FORMAT = "sheetwrite-wasm-opt-v1";
const STORE_ENV = "SHEETWRITE_WASM_OPT_CACHE";
const STORE_BUDGET_ENV = "SHEETWRITE_WASM_OPT_CACHE_MAX_MIB";
const DEFAULT_STORE_BUDGET_MIB = 2048;
const BYTES_PER_MIB = 1024 * 1024;
/**
 * The cores a cache miss holds in mbx's machine-wide scheduler, and the
 * threads wasm-opt then runs (`BINARYEN_CORES`). By default wasm-opt starts a
 * thread per core in every build at once. On a loaded 20-thread Linux machine,
 * the default engine's optimization took 122 s with the default threads, 98 s
 * with 12, 92 s with 4 and 75 s with 1, all writing the same bytes: its
 * passes gain little from threads, so one core lets concurrent builds each
 * optimize at once without oversubscribing the machine.
 */
const RESERVED_CORES = "1";
const SHIM_DIRECTORY = resolve(import.meta.dir, "bin");

/**
 * Flags whose value names another file wasm-opt reads or writes. The key does
 * not cover those files, so a call with any of them runs uncached.
 */
const FILE_FLAGS: Readonly<Record<string, true>> = {
  "-o": true,
  "--output": true,
  "-ism": true,
  "--input-source-map": true,
  "-osm": true,
  "--output-source-map": true,
  "-osu": true,
  "--output-source-map-url": true,
  "--symbolmap": true,
};

export interface WasmOptCall {
  readonly input: string;
  readonly output: string;
  /** Every argument after `-o <output>`, in order. */
  readonly flags: readonly string[];
}

/**
 * The call wasm-pack makes, `<input> -o <output> <flags>`, or undefined for any
 * other shape. A flag that does not start with `-` may be a separate value,
 * such as a path, so it makes the call uncacheable too.
 */
export function parseWasmOptCall(args: readonly string[]): WasmOptCall | undefined {
  const [input, output_flag, output, ...flags] = args;
  if (input === undefined || input.startsWith("-")) return undefined;
  if (output_flag !== "-o" || output === undefined) return undefined;
  const is_cacheable = flags.every(
    (flag) => flag.startsWith("-") && FILE_FLAGS[flag.split("=", 1)[0] ?? flag] === undefined,
  );
  if (!is_cacheable) return undefined;
  return { input, output, flags };
}

export function wasmOptCacheKey(
  wasm_opt_version: string,
  flags: readonly string[],
  input_sha256: string,
): string {
  return new Bun.CryptoHasher("sha256")
    .update(JSON.stringify([CACHE_FORMAT, wasm_opt_version, flags, input_sha256]))
    .digest("hex");
}

type Environment = Readonly<Record<string, string | undefined>>;

/** The platform's per-user cache directory. */
function user_cache_directory(
  env: Environment = process.env,
  platform: NodeJS.Platform = process.platform,
): string {
  if (env.XDG_CACHE_HOME?.startsWith("/")) return env.XDG_CACHE_HOME;
  if (platform === "darwin") return join(homedir(), "Library", "Caches");
  if (platform === "win32" && env.LOCALAPPDATA !== undefined) return env.LOCALAPPDATA;
  return join(homedir(), ".cache");
}

/** Where cached outputs live, or undefined when `SHEETWRITE_WASM_OPT_CACHE=off`. */
export function wasmOptStoreDirectory(env: Environment = process.env): string | undefined {
  const configured = env[STORE_ENV];
  if (configured === "off") return undefined;
  if (configured !== undefined && configured !== "") return resolve(configured);
  return join(user_cache_directory(env), "sheetwrite", "wasm-opt");
}

function store_budget_bytes(env: Environment = process.env): number {
  const configured = env[STORE_BUDGET_ENV];
  if (configured === undefined || configured === "") {
    return DEFAULT_STORE_BUDGET_MIB * BYTES_PER_MIB;
  }
  const mib = Number(configured);
  if (!Number.isFinite(mib) || mib < 0) {
    throw new Error(`${STORE_BUDGET_ENV} must be a number of MiB, received ${configured}`);
  }
  return mib * BYTES_PER_MIB;
}

/** Where `bun scripts/install-tools.ts wasm-opt` unpacks the pinned binaryen release. */
export function pinnedBinaryenDirectory(env: Environment = process.env): string {
  return join(user_cache_directory(env), "sheetwrite", `binaryen-${BINARYEN_VERSION}`);
}

/** The first executable `name` on `path`, skipping `skip_directory`. */
function find_executable(name: string, path: string, skip_directory: string): string | undefined {
  for (const directory of path.split(delimiter)) {
    if (directory === "" || resolve(directory) === skip_directory) continue;
    const candidate = join(directory, name);
    try {
      accessSync(candidate, constants.X_OK);
      return candidate;
    } catch (error) {
      const code = (error as NodeJS.ErrnoException | undefined)?.code;
      if (code !== "ENOENT" && code !== "EACCES" && code !== "ENOTDIR") throw error;
    }
  }
  return undefined;
}

/**
 * The wasm-opt wasm-pack would run without this cache: the first one on
 * `PATH`, otherwise the pinned binaryen release, installed on first use the
 * way wasm-pack would download it, but checked against its reviewed digest.
 */
async function resolve_wasm_opt(): Promise<string> {
  const on_path = find_executable("wasm-opt", process.env.PATH ?? "", SHIM_DIRECTORY);
  if (on_path !== undefined) return on_path;
  const pinned = join(pinnedBinaryenDirectory(), "bin", "wasm-opt");
  if (!existsSync(pinned)) {
    // Loaded only on first use: install-tools.ts imports this module and
    // loads Playwright, which every cached wasm-opt call would otherwise pay for.
    const install_tools = await import("./install-tools.js");
    await install_tools.installBinaryen();
  }
  return pinned;
}

/**
 * Runs wasm-opt with this process's output streams and returns its exit code.
 * With mbx on `PATH`, the run waits for cores in mbx's machine-wide pool, so
 * concurrent builds share one budget with their compilers.
 */
async function run_wasm_opt(wasm_opt: string, args: readonly string[]): Promise<number> {
  const mbx = process.env.MBX_DISABLE
    ? undefined
    : find_executable("mbx", process.env.PATH ?? "", SHIM_DIRECTORY);
  const command =
    mbx === undefined
      ? [wasm_opt, ...args]
      : [mbx, "reserve", "--cpus", RESERVED_CORES, "--", wasm_opt, ...args];
  const env = mbx === undefined ? process.env : { ...process.env, BINARYEN_CORES: RESERVED_CORES };
  const child = Bun.spawn(command, { env, stdin: "ignore", stdout: "inherit", stderr: "inherit" });
  return child.exited;
}

/** Copies `source` to `destination` through a temporary name, so readers never see a partial file. */
async function copy_atomically(source: string, destination: string): Promise<void> {
  const partial = `${destination}.${process.pid}.partial`;
  await copyFile(source, partial);
  await rename(partial, destination);
}

/** Removes the least recently used entries until the store fits `budget_bytes`. */
export async function pruneWasmOptStore(directory: string, budget_bytes: number): Promise<void> {
  const names = await readdir(directory);
  const entries = await Promise.all(
    names
      .filter((name) => name.endsWith(".wasm"))
      .map(async (name) => {
        const path = join(directory, name);
        const info = await stat(path);
        return { path, bytes: info.size, used_ms: info.mtimeMs };
      }),
  );
  let total_bytes = entries.reduce((sum, entry) => sum + entry.bytes, 0);
  for (const entry of entries.sort((left, right) => left.used_ms - right.used_ms)) {
    if (total_bytes <= budget_bytes) return;
    await rm(entry.path, { force: true });
    total_bytes -= entry.bytes;
  }
}

async function main(args: readonly string[]): Promise<number> {
  const wasm_opt = await resolve_wasm_opt();
  const call = parseWasmOptCall(args);
  const store = wasmOptStoreDirectory();
  if (call === undefined || store === undefined) return run_wasm_opt(wasm_opt, args);

  const version = await captureProcess([wasm_opt, "--version"], {
    failure: ({ stderr }) => `${wasm_opt} --version failed: ${stderr}`,
  });
  const input_sha256 = new Bun.CryptoHasher("sha256")
    .update(await readFile(call.input))
    .digest("hex");
  const key = wasmOptCacheKey(version.trim(), call.flags, input_sha256);
  const entries = join(store, "v1");
  const entry = join(entries, `${key}.wasm`);

  if (existsSync(entry)) {
    await copy_atomically(entry, call.output);
    const now = new Date();
    await utimes(entry, now, now);
    process.stderr.write(`wasm-opt: restored ${basename(call.input)} from ${entry}\n`);
    return 0;
  }

  const exit_code = await run_wasm_opt(wasm_opt, args);
  if (exit_code !== 0) return exit_code;
  await mkdir(entries, { recursive: true });
  await copy_atomically(call.output, entry);
  await pruneWasmOptStore(entries, store_budget_bytes());
  return 0;
}

if (import.meta.main) {
  main(process.argv.slice(2)).then(
    (exit_code) => {
      process.exitCode = exit_code;
    },
    (error: unknown) => {
      console.error(error instanceof Error ? error.message : String(error));
      process.exitCode = 1;
    },
  );
}
