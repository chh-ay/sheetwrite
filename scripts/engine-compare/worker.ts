import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { decodePackedWindow } from "../../packages/core/src/store/window-reader.js";
import type * as Engine from "../../packages/wasm/loader.js";
import type { CellStore, EngineInstance } from "../../packages/wasm/loader.js";
import { CaseRunner, readAreas } from "./run-case.js";
import {
  type CaseRun,
  type CheckName,
  PROTOCOL,
  type ReadArea,
  type Step,
  type Surface,
} from "./types.js";

/**
 * One build of the engine in its own process: `bun worker.ts <packages/wasm>`.
 * The parent ends the process when a case hangs, because nothing else stops a
 * loop inside WebAssembly.
 */

export interface CaseRequest {
  steps: Step[];
  /** The steps whose full observation the reply holds. */
  details: number[];
  window: boolean;
  /** The checks of the build against itself to make. */
  checks: CheckName[];
  /** Reads these areas and nothing else, without observations or checks. */
  areas?: ReadArea[];
}

export type WorkerReply = { surface: Surface } | { run: CaseRun };

/** The clock and the random seed every case sees, so a run repeats. */
const NOW = Date.UTC(2026, 11, 22, 9, 30);
const RANDOM_SEED = 0.5;

// An engine reads the clock with `Date.now()` or with `new Date()`, which also
// tells it the time zone.
process.env.TZ = "UTC";
globalThis.Date = new Proxy(Date, {
  construct: (date, values) => Reflect.construct(date, values.length === 0 ? [NOW] : values),
});
Date.now = () => NOW;
Math.random = () => RANDOM_SEED;
// The engine writes a panic's message to the console before it traps.
let panic = "";
console.error = (...parts: unknown[]) => {
  panic = parts.join(" ");
};

const directory = process.argv[2];
if (directory === undefined) throw new Error("usage: bun worker.ts <packages/wasm directory>");
const module: typeof Engine = await import(pathToFileURL(join(directory, "loader-node.mjs")).href);
const first = await module.createEngine();
const compiled = first.getModule();
const called = new Set<string>();
let newly_called: string[] = [];

function function_names(holder: object): string[] {
  return Object.getOwnPropertyNames(holder).filter((name) => {
    const { value } = Object.getOwnPropertyDescriptor(holder, name) ?? {};
    return typeof value === "function" && name !== "constructor";
  });
}

/** Notes the first call of each function of `holder`, for the coverage report. */
function note_calls(holder: Record<string, unknown>, prefix: string): void {
  for (const name of function_names(holder)) {
    const label = prefix + name;
    const original = holder[name] as (...args: unknown[]) => unknown;
    // A class is called with `new`, which a plain function in its place would refuse.
    if (called.has(label) || /^class\b/.test(String(original))) continue;
    holder[name] = function (this: unknown, ...args: unknown[]) {
      holder[name] = original;
      if (!called.has(label)) {
        called.add(label);
        newly_called.push(label);
      }

      return original.apply(this, args);
    };
  }
}

/** Whether core's window reader knows the layout this build packs a window in. */
function reads_window(store: CellStore): boolean {
  const packed = store.getWindow(0, 0, 1, Uint32Array.of(0)).takePacked();
  try {
    decodePackedWindow(packed);
    return true;
  } catch (error) {
    if (error instanceof Error && error.message.includes("packed window")) return false;
    throw error;
  }
}

function surface(): Surface {
  const store = new first.CellStore();
  store.addSheet(1, 1);
  const window = reads_window(store);
  store.free();

  return {
    protocol: PROTOCOL,
    exports: [
      ...function_names(first),
      ...function_names(first.CellStore.prototype).map((name) => `CellStore.${name}`),
    ].sort(),
    formulas: first.functionNames().sort(),
    window,
  };
}

async function run(request: CaseRequest): Promise<CaseRun> {
  panic = "";
  newly_called = [];
  // A trap or a leaked state in one case must not reach the next.
  const engine: EngineInstance = await module.createEngine(compiled);
  note_calls(engine as unknown as Record<string, unknown>, "");
  note_calls(engine.CellStore.prototype as unknown as Record<string, unknown>, "CellStore.");
  const { steps, details, checks, window, areas } = request;
  const wishes = { details: new Set(details), checks: new Set(checks), window };
  const result = areas
    ? readAreas(module, engine, steps, areas)
    : new CaseRunner(module, engine, steps, wishes).runAll();
  if (result.failure && panic !== "") result.failure.message += ` (${panic.split("\n")[0]})`;
  result.called = newly_called;
  engine.retire();
  return result;
}

function reply(message: WorkerReply): void {
  process.send?.(message);
}

process.on("message", async (request: CaseRequest) => reply({ run: await run(request) }));
process.on("disconnect", () => process.exit(0));
reply({ surface: surface() });
