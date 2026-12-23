import { mkdir } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { Random } from "./engine-compare/random.js";

/**
 * Calls every export of a built engine with generated arguments, each on a
 * fresh workbook, and writes down what comes back: the result or the error's
 * text, and the workbook after it. The calls follow from the seed and the
 * type declarations, so two builds are compared by their files, and a wrapper
 * that swaps two arguments or calls its neighbour shows.
 *
 *   bun scripts/export-calls.ts <packages/wasm folder> [--calls <n>] [--from <n>] [--only <regexp>] [--out <file>]
 */
const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    calls: { type: "string", default: "200" },
    from: { type: "string", default: "0" },
    only: { type: "string", default: "" },
    seed: { type: "string", default: "1" },
    out: { type: "string", default: "test-results/export-calls/result.jsonl" },
  },
});
const [folder] = positionals;
if (folder === undefined)
  throw new Error("usage: bun scripts/export-calls.ts <packages/wasm folder>");

type Store = Record<string, (...args: unknown[]) => unknown>;
interface Engine {
  CellStore: { new (): Store } & Record<string, (...args: unknown[]) => unknown>;
  [name: string]: unknown;
}
interface Parameter {
  name: string;
  type: string;
}
interface Export {
  name: string;
  owner: "store" | "static" | "engine";
  parameters: Parameter[];
}

const NOW = Date.UTC(2026, 11, 22, 9, 30);
const LISTED = 40;
/** What a call may not do here: it frees the store, or loads another engine. */
const LEFT_OUT = new Set(["constructor", "free", "initSync"]);
const TEXTS = [
  "=A1+B2*2",
  "=SUM(A1:B4)",
  "='Two'!$B$3&Rate",
  "=SUM(Sales[Units])",
  "=LET(x,A1,LAMBDA(y,x+y)(2))",
  "=_xlfn.XLOOKUP(1,A:A,B:B)",
  "=SUM(",
  "One",
  "Two",
  "Sales",
  "Units",
  "Rate",
  "t1",
  "pen",
  "Jan 15",
  "1,5",
  "",
  "Zürich 🍎",
  "SUM",
  "Sum(Sales[Units])",
] as const;
const FORMULAS = [
  "=A1*2",
  "=SUM(A1:A6)",
  "=SEQUENCE(3)",
  "=RAND()",
  "=RANDARRAY(2)",
  "=NOW()",
  "=TODAY()",
  '=DATEVALUE("Jan 15")',
  "='Two'!A1&\"x\"",
  "=Rate*A2",
  "=SUM(Sales[Units])",
  "=1/0",
  "=VSTACK(A1:A2,B1:B2)",
  "=F20",
] as const;

let draws = 0;
Date.now = () => NOW;
// Each call sees the same numbers, however many the engine drew before it.
Math.random = () => {
  draws = (draws * 1_103_515_245 + 12_345) % 2 ** 31;
  return draws / 2 ** 31;
};
let panic = "";
console.error = (...parts: unknown[]) => {
  panic = parts.join(" ");
};

const loader = await import(pathToFileURL(resolve(folder, "loader-node.mjs")).href);
let engine: Engine = await loader.createEngine();

async function declared_exports(): Promise<Export[]> {
  const text = await Bun.file(join(folder ?? "", "pkg/sheetwrite_wasm.d.ts")).text();
  const [, body = ""] = /export class CellStore \{([\s\S]*?)\n\}/.exec(text) ?? [];
  const parameters = (list: string): Parameter[] =>
    [...list.matchAll(/(\w+)\??: ([^,]+(?:<[^>]*>)?)/g)].map(([, name = "", type = ""]) => ({
      name,
      type: type.replace(/ \| number\[\]/, "").trim(),
    }));
  const methods = [...body.matchAll(/^ {4}(static )?(\w+)\(([^)]*)\)/gm)].map(
    ([, fixed, name = "", list = ""]): Export => ({
      name,
      owner: fixed ? "static" : "store",
      parameters: parameters(list),
    }),
  );
  const functions = [...text.matchAll(/^export function (\w+)\(([^)]*)\)/gm)].map(
    ([, name = "", list = ""]): Export => ({ name, owner: "engine", parameters: parameters(list) }),
  );

  return [...methods, ...functions].filter(({ name }) => !LEFT_OUT.has(name));
}

/** Two sheets, one of them paged, with every kind of cell, a name, a table, a spill and an undo state. */
function workbook(): { store: Store; sheets: number[] } {
  const store = new engine.CellStore();
  const [one, two] = [
    store.addSheet?.(8, 40),
    store.addPagedSheet?.(6, 60, 16, 1 << 20, 1_000),
  ] as [number, number];
  store.setSheetName?.(one, "s1", "One");
  store.setSheetName?.(two, "s2", "Two");
  store.setNames?.(["Rate", "=0.25"], Int32Array.of(-1, -1, 0, 0, 0, 0));
  store.beginMutation?.();

  for (let row = 0; row < 8; row++) {
    store.setNumber?.(one, row, 0, [4, 6, 4, 8, 5, 7, -2.5, 0][row], row % 3);
    store.setString?.(one, row, 1, ["pen", "Ink", "", "pad", "5", "#N/A", "é", "PEN"][row], 0);
    store.setNumber?.(two, row, 1, row * 1.5, 0);
  }

  store.setBool?.(one, 2, 2, true, 0);
  store.setBool?.(one, 3, 2, false, 1);
  for (const [index, formula] of FORMULAS.entries()) {
    store.setFormula?.(one, 10 + index, 4 + (index % 3), formula, 0);
  }

  store.commitSources?.();
  return { store, sheets: [one, two] };
}

function number_for(random: Random, name: string, sheets: readonly number[]): number {
  if (/^(sheet|to_sheet|scope|from_sheet)$/.test(name) || name.endsWith("_sheet")) {
    return random.chance(0.9) ? random.pick(sheets) : random.pick([99, 0xffffffff, -1]);
  }
  if (name === "n_cols" || name === "row_count")
    return random.pick([1, 5, 40, 0, 16_385, 1_048_577]);
  if (name === "chunk_rows") return random.pick([16, 256, 0, 3, 100, 65_536]);
  if (/budget|limit|max|dense|cells/.test(name)) return random.pick([0, 1, 10, 1_000, 1 << 20]);
  if (/count|rows|delta|columns/.test(name)) return random.pick([1, 2, 3, 5, 0, -1, 50]);
  if (/row|r0|r1|end|start|from|to|at/.test(name))
    return random.pick([0, 1, 2, 3, 6, 10, 12, 39, 60]);
  if (/col|c0|c1/.test(name)) return random.pick([0, 1, 2, 4, 5, 7, 9]);
  return random.pick([0, 1, 2, 3, 5, 0.5, -1, 46_000, 1e300]);
}

function list<Item>(random: Random, make: () => Item): Item[] {
  return Array.from({ length: random.pick([0, 1, 1, 2, 2, 3, 4, 6]) }, make);
}

/** Bytes a store wrote itself: whole, cut anywhere, or with one byte changed. */
function saved_bytes(random: Random, store: Store): Uint8Array {
  const written = store.exportMemoryState?.() as Uint8Array | undefined;
  const bytes = Uint8Array.from(written ?? []);
  if (random.chance(0.4)) return bytes;
  if (random.chance(0.6)) return bytes.slice(0, random.between(0, bytes.length - 1));
  const at = random.between(0, bytes.length - 1);
  bytes[at] = (bytes[at] ?? 0) ^ (1 << random.between(0, 7));
  return bytes;
}

function argument_for(
  random: Random,
  { name, type }: Parameter,
  store: Store,
  sheets: readonly number[],
): unknown {
  const numbers = () => list(random, () => Math.trunc(number_for(random, name, sheets)));

  switch (type) {
    case "number":
      return number_for(random, name, sheets);
    case "boolean":
      return random.chance(0.5);
    case "bigint":
      return BigInt(random.pick([0, 1, 2, 3, 100]));
    case "string":
      return random.pick(TEXTS);
    case "string[]":
      return list(random, () => random.pick(TEXTS));
    case "Uint32Array":
      // One cell, as sheet, row and column.
      if (name === "cell")
        return Uint32Array.of(random.pick(sheets), random.between(0, 24), random.between(0, 6));
      return Uint32Array.from(numbers());
    case "Uint32Array | null":
    case "Uint32Array | null | undefined":
      return random.chance(0.3) ? null : Uint32Array.from(numbers());
    case "Int32Array":
      return Int32Array.from(numbers());
    case "Float64Array":
      if (name === "out") return new Float64Array(random.pick([0, 3, 4, 8]));
      return Float64Array.from(list(random, () => number_for(random, "value", sheets)));
    case "Uint8Array":
      if (name === "bytes") return saved_bytes(random, store);
      return Uint8Array.from(list(random, () => random.between(0, 9)));
    case "CellStore":
      return store;
    case "RangeSnapshot":
      return store.captureRange?.(sheets[0], 0, 0, random.between(1, 9), random.between(1, 4));
    default:
      if (type.startsWith("Function")) return (...given: unknown[]) => given.length;
      throw new Error(`no argument for ${name}: ${type}`);
  }
}

/**
 * Makes a formula batch of the arguments that take one: the formulas in one
 * string, the end of each, and an output list with a place for each. Returns
 * the output lists, which are part of the result. Some batches keep their
 * random arguments, which the engine must refuse.
 */
function fill_batch(random: Random, parameters: readonly Parameter[], args: unknown[]): unknown[] {
  if (!parameters.some(({ name }) => name === "joined") || random.chance(0.2)) return [];
  const formulas = list(random, () => random.pick([...FORMULAS, ...TEXTS]));
  const outputs: unknown[] = [];
  let end = 0;

  for (const [at, { name, type }] of parameters.entries()) {
    if (name === "joined") args[at] = formulas.join("");
    else if (name === "ends")
      args[at] = Uint32Array.from(formulas, ({ length }) => (end += length));
    else if (type === "Uint32Array") outputs.push((args[at] = new Uint32Array(formulas.length)));
    else if (type === "Uint8Array") outputs.push((args[at] = new Uint8Array(formulas.length)));
  }

  return outputs;
}

/** Everything a result holds; a result object is read to its end and freed. */
function shown(value: unknown): unknown {
  if (typeof value === "bigint") return `${value}n`;
  if (typeof value === "number") return Object.is(value, -0) ? "-0" : String(value);
  if (value === undefined || value === null || typeof value !== "object")
    return value ?? String(value);

  if (ArrayBuffer.isView(value)) {
    const items = [...(value as Uint32Array)].map(String);
    const start = items.slice(0, LISTED).join(" ");
    return `${value.constructor.name}(${items.length}) ${start} ${Bun.hash(items.join(" ")).toString(36)}`;
  }

  if (Array.isArray(value)) return value.map(shown);

  if (value instanceof engine.CellStore) {
    const state = state_of(value);
    value.free?.();
    return `a store: ${state}`;
  }

  const holder = value as Record<string, unknown>;
  const members = Object.getOwnPropertyDescriptors(Object.getPrototypeOf(value));
  const result: Record<string, unknown> = {};

  for (const [name, { get, value: method }] of Object.entries(members)) {
    // The generated code's own methods, such as `__destroy_into_raw`, take the result away.
    if (name === "constructor" || name === "free" || name.startsWith("__")) continue;
    if (get) result[name] = shown(holder[name]);
    else if (typeof method === "function" && method.length === 0) {
      result[name] = shown((holder[name] as () => unknown)());
    }
  }

  if (typeof holder.free === "function") holder.free();
  return result;
}

/** What the workbook holds and shows after a call. */
function state_of(store: Store): string {
  const parts: unknown[] = [];

  for (const sheet of store.sheetHandles ? (store.sheetHandles() as number[]) : [0, 1, 2]) {
    const cols = Uint32Array.from({ length: 10 }, (_, col) => col);
    parts.push(shown(store.rowCount?.(sheet)), shown(store.colCount?.(sheet)));
    parts.push(
      shown(store.persistedCellData?.(sheet)),
      shown(store.getWindow?.(sheet, 0, 60, cols)),
    );
    parts.push(shown(store.spillRanges?.(sheet)));
  }

  return Bun.hash(JSON.stringify(parts)).toString(36);
}

function failure(error: unknown): string {
  const text =
    error instanceof Error
      ? `${error.name}: ${error.message}`
      : `thrown ${JSON.stringify(shown(error))}`;
  const [message = ""] = panic.split("\n");
  panic = "";
  return message ? `${text} (${message})` : text;
}

/** An argument as text, without reading objects of an engine that has ended. */
function given_text(value: unknown): unknown {
  if (ArrayBuffer.isView(value)) return shown(value);
  if (typeof value === "bigint") return `${value}n`;
  return typeof value === "object" && !Array.isArray(value) && value !== null ? "object" : value;
}

/** Calls the export once; a trap breaks the instance, so another takes over. */
async function call(entry: Export, index: number): Promise<{ result: unknown; state: string }> {
  const random = new Random(Number(options.seed), `${entry.owner}.${entry.name}.${index}`);
  draws = index + 1;
  const { store, sheets } = workbook();
  let called: unknown;
  let args: unknown[] = [];

  try {
    args = entry.parameters.map((parameter) => argument_for(random, parameter, store, sheets));
    const outputs = fill_batch(random, entry.parameters, args);
    // In half of the calls the store has seen another edit before.
    if (random.chance(0.5)) {
      store.beginMutation?.();
      store.setNumber?.(sheets[0], random.between(0, 8), 0, random.between(1, 99), 0);
      store.commitSources?.();
    }

    const holder = { store, static: engine.CellStore, engine }[entry.owner] as Store;

    try {
      called = shown(holder[entry.name]?.(...args));
      if (outputs.length > 0) called = [called, ...outputs.map(shown)];
    } catch (error) {
      if (error instanceof WebAssembly.RuntimeError) throw error;
      called = failure(error);
    }

    // A call that was refused must leave a store that can still be edited, not only read.
    store.setNumber?.(sheets[0], 30, 7, 42, 0);
    store.commitSources?.();
    const state = state_of(store);
    store.free?.();
    return { result: called, state };
  } catch (error) {
    // A trap ends the engine, and a store it left borrowed refuses every call after it.
    const locked =
      error instanceof Error && /recursive use|while it was borrowed/.test(error.message);
    if (!locked && !(error instanceof WebAssembly.RuntimeError)) throw error;
    const given = JSON.stringify(args.map(given_text));
    const result = `the engine ended: ${called ? `${JSON.stringify(called)}, then ` : ""}${failure(error)}, called with ${given}`;
    engine = (await loader.createEngine()) as Engine;
    return { result, state: "" };
  }
}

const wanted = new RegExp(options.only);
const first = Number(options.from);
const lines: string[] = [];
let count = 0;
let failed = 0;

for (const entry of await declared_exports()) {
  if (!wanted.test(entry.name)) continue;

  for (let index = first; index < first + Number(options.calls); index++) {
    const { result, state } = await call(entry, index);
    count += 1;
    if (typeof result === "string" && result.startsWith("the engine ended")) failed += 1;
    lines.push(JSON.stringify({ call: `${entry.owner}.${entry.name}.${index}`, result, state }));
  }
}

await mkdir(dirname(options.out), { recursive: true });
await Bun.write(options.out, `${lines.join("\n")}\n`);
console.log(`${count} calls, ${failed} of them ended the engine. See ${options.out}.`);
