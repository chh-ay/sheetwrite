import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import type * as WasmEngine from "@sheetwrite/wasm";
import type * as HistoryKernel from "@sheetwrite/wasm/history";

import { type BenchmarkEnginePackage, LEGACY_FULL_ENGINE_PACKAGE } from "./gate-protocol.js";

/**
 * Which engine a capture measures, from `SHEETWRITE_BENCH_ENGINE`:
 *
 * - `resident` (the default): every row, with every function resident. A
 *   checkout whose engine is split into a primary module and families loads
 *   every family with the engine; an older checkout runs its full engine,
 *   `@sheetwrite/formulas`.
 * - `primary`: the rows of the engine a page starts with. A split checkout
 *   runs the primary module with only the `memory` family, which the
 *   allocation samples read; an older checkout runs `@sheetwrite/wasm`.
 * - `cold-family`: only for the children of `formula-gate.ts --scenario
 *   cold-family`: the primary module with no family, so each one loads on
 *   demand.
 */
export type EngineScenario = "resident" | "primary" | "cold-family";
/** The scenarios with a row matrix. */
export type FormulaMatrixScenario = Exclude<EngineScenario, "cold-family">;

const ENGINE_SCENARIOS: readonly EngineScenario[] = ["resident", "primary", "cold-family"];
const scenario_text = process.env.SHEETWRITE_BENCH_ENGINE ?? "resident";
if (!ENGINE_SCENARIOS.some((scenario) => scenario === scenario_text)) {
  throw new Error(`SHEETWRITE_BENCH_ENGINE is resident or primary, not ${scenario_text}`);
}
export const ENGINE_SCENARIO = scenario_text as EngineScenario;
/** The row matrix this process captures and checks. */
export const MATRIX_SCENARIO: FormulaMatrixScenario =
  ENGINE_SCENARIO === "resident" ? "resident" : "primary";

/**
 * The paired formula gate runs this harness once per side and points this at
 * the side's checkout. Only the engine package comes from there, so an older
 * base needs built engine artifacts, not this benchmark code. The checkout is
 * chosen at run time, so its loader can only be imported dynamically.
 */
export const ENGINE_ROOT = process.env.SHEETWRITE_BENCH_ENGINE_ROOT;
const ENGINE_CHECKOUT =
  ENGINE_ROOT === undefined
    ? fileURLToPath(new URL("../..", import.meta.url))
    : resolve(ENGINE_ROOT);
/**
 * Whether the engine checkout splits its engine into a primary module and
 * families. Detected by the family loader: a split checkout can still hold
 * untracked build output of the removed `@sheetwrite/formulas` package.
 */
export const SPLIT_ENGINE = existsSync(resolve(ENGINE_CHECKOUT, "packages/wasm/families.mjs"));
if (!SPLIT_ENGINE && ENGINE_SCENARIO === "cold-family") {
  throw new Error("The cold-family scenario needs an engine split into families");
}
export const ENGINE_PACKAGE: BenchmarkEnginePackage =
  !SPLIT_ENGINE && ENGINE_SCENARIO === "resident" ? LEGACY_FULL_ENGINE_PACKAGE : "wasm";

/** What a split engine's Node loader preloads when it loads, as `SHEETWRITE_ENGINE_FAMILIES`. */
export const PRELOADED_FAMILIES: Readonly<Record<EngineScenario, string | undefined>> = {
  resident: undefined,
  primary: "memory",
  "cold-family": "lazy",
};
// Set before the engine loads; its loader reads the list at import. Children,
// such as the memory probes, inherit it.
const preloaded = PRELOADED_FAMILIES[ENGINE_SCENARIO];
if (preloaded === undefined) delete process.env.SHEETWRITE_ENGINE_FAMILIES;
else process.env.SHEETWRITE_ENGINE_FAMILIES = preloaded;

// Imported only after the list above is set: a static import would load the engine first, with
// every family. This checkout's engine loads by package name, so core shares its instance.
export const engine: typeof WasmEngine =
  ENGINE_ROOT === undefined
    ? await import("@sheetwrite/wasm")
    : await import(
        pathToFileURL(resolve(ENGINE_CHECKOUT, `packages/${ENGINE_PACKAGE}/loader-node.mjs`)).href
      );
export const { CellStore } = engine;
export type CellStore = InstanceType<WasmEngine.EngineInstance["CellStore"]>;

/** The family loader of a split engine; older engines have none. */
export const families = SPLIT_ENGINE ? engine.families : undefined;
// A split engine's loader preloads its families when the engine loads.
if (families !== undefined) await engine.load();
const resident_families =
  families === undefined ? [] : engine.FAMILY_NAMES.filter((name) => families.isResident(name));
if (families !== undefined) {
  // From 0.9.0 on, the engine's second file, `rest`, always loads with it.
  const chosen = ["rest", ...(preloaded?.split(",") ?? [])];
  const expected =
    preloaded === undefined
      ? engine.FAMILY_NAMES
      : engine.FAMILY_NAMES.filter((name) => chosen.includes(name));
  // A module that imported the engine before this one would have preloaded every family.
  if (resident_families.join() !== expected.join()) {
    throw new Error(
      `The ${ENGINE_SCENARIO} scenario expects families [${expected.join()}] resident, found [${resident_families.join()}]`,
    );
  }
}

const ENGINE_PKG_URL = pathToFileURL(
  `${resolve(ENGINE_CHECKOUT, `packages/${ENGINE_PACKAGE}/pkg`)}/`,
);
export const WASM_PATH = new URL("sheetwrite_wasm_bg.wasm", ENGINE_PKG_URL);
export const ENGINE_GLUE_PATH = new URL("sheetwrite_wasm.js", ENGINE_PKG_URL);
/** The family modules resident at load, by their path in the engine checkout. */
export const RESIDENT_FAMILY_FILES: Readonly<Record<string, URL>> = Object.fromEntries(
  resident_families.map((name) => [
    `packages/${ENGINE_PACKAGE}/pkg/families/${name}.wasm`,
    new URL(`families/${name}.wasm`, ENGINE_PKG_URL),
  ]),
);

const HISTORY_KERNEL_PATH = resolve(ENGINE_CHECKOUT, "packages/wasm/history-node.mjs");
/**
 * The version-history diff kernel, from the same checkout as the engine.
 * Releases before 0.7.0 ship none, so a capture of their engine has no
 * history row.
 */
export const historyKernel: typeof HistoryKernel | undefined = existsSync(HISTORY_KERNEL_PATH)
  ? await import(pathToFileURL(HISTORY_KERNEL_PATH).href)
  : undefined;
await historyKernel?.loadHistoryKernel();
