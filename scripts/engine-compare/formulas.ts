import type { ConformanceCase } from "../conformance/types.js";
import { type FormulaNode, formulaNodes, parseFormula, splice } from "./formula-tree.js";
import { cellAddress } from "./observe.js";
import type { Random } from "./random.js";
import type { CellInput, EngineCase, Step } from "./types.js";

/** One valid call of a function, with the cells it reads on a sheet of its own. */
export interface Seed {
  call: string;
  args: string[];
  cells: CellInput[][];
}

/** The calls the compatibility test set makes, by function. */
export type SeedCalls = ReadonlyMap<string, readonly Seed[]>;

const SEED_ROWS = 24;
const SEED_COLS = 14;
const FORMULA_ROWS = 40;
const FORMULA_COLS = 16;
/** Where a formula under test goes: with room to spill, and with cells above and to its left. */
const TARGET = { row: 4, col: 3 };
const FORMULAS_PER_CASE = 40;
const ARGUMENTS_VARIED = 6;
const NESTING_LIMIT = 4;
const LOCAL_REFERENCE =
  /(?<![\p{L}\p{N}_.!'$:"\]])(\$?[A-Z]{1,2}\$?\d{1,3}(?::\$?[A-Z]{1,2}\$?\d{1,3})?|\$?[A-Z]{1,2}:\$?[A-Z]{1,2})(?![\p{L}\p{N}_.(!:[])/giu;

/** The sheet every generated formula can read: each kind of cell, a spill, a table and names. */
const DATA_SHEET: CellInput[][] = [
  [3, "apple", 1, 45000, true, { e: 0 }, null, { f: "=SEQUENCE(4,2)" }, null, { f: "=A1*2" }],
  [1.5, "Banana", "a", 45031, false, 2, null, null, null, { f: "=B1&1" }],
  [-2, "cherry", true, 45060, true, "x", null, null, null, { f: "=A3>0" }],
  [7, "", { e: 5 }, 45091.5, false, null, null, null, null, { f: "=1/0" }],
  [null, "12", null, 45121, true, 4, null, null, null, { f: '=""' }],
  [10, "abc", "5", 45152, false, 5, null, null, null, { r: [1, 0, 0] }],
  [0, "2024-01-31", false, 45183, true, 6, null, null, null, { f: "=A8" }],
  [4, "x y", 2.5, 45213, false, 7, null, null, null, { f: "=SUM(A1:A8)" }],
];
const TABLE_ROW = 12;
const TABLE_SHEET: CellInput[][] = [
  ["Item", "Units", "Price"],
  ["Pen", 4, 1.5],
  ["Ink", null, 12],
  ["pen", 7, 1.25],
  ["Pad", 0, 3],
];

/** `text` with its references to its own sheet written as references to `sheet`. */
export function qualified(text: string, sheet: string): string {
  // Quoted text can look like a reference, so only the parts outside quotes change.
  return text
    .split(/("(?:[^"]|"")*")/)
    .map((part) => (part.startsWith('"') ? part : part.replace(LOCAL_REFERENCE, `${sheet}!$1`)))
    .join("");
}

/** The first call of each case's function, for every case of the test set that has one. */
export function seedCalls(cases: readonly ConformanceCase[]): SeedCalls {
  const seeds = new Map<string, Seed[]>();
  for (const { formula, subject, inputs = [] } of cases) {
    if (formula === undefined || subject?.kind !== "function") continue;
    const tree = parseFormula(formula);
    const call =
      tree && [...formulaNodes(tree)].find(({ kind, name }) => kind === "call" && name === subject.name);
    if (!call) continue;
    const cells = Array.from({ length: SEED_ROWS }, (): CellInput[] =>
      new Array(SEED_COLS).fill(null),
    );
    let fits = true;
    for (const { cell, value } of inputs) {
      const [row, col] = cellAddress(cell);
      const cells_row = cells[row];
      if (cells_row && col < SEED_COLS) cells_row[col] = value;
      else fits = false;
    }
    if (!fits) continue;
    const seed = {
      call: formula.slice(call.start, call.end),
      args: call.children.map(({ start, end }) => formula.slice(start, end).trim()),
      cells,
    };
    seeds.set(subject.name, [...(seeds.get(subject.name) ?? []), seed]);
  }
  return seeds;
}

/** The argument forms each argument of each function is tried with; `given` is the seed's own. */
const ARGUMENT_FORMS: readonly ((given: string) => string)[] = [
  () => "",
  () => "0",
  () => "-1",
  () => "2.5",
  () => "1E+300",
  () => '""',
  () => '"abc"',
  () => '"12"',
  () => '"Jan 5, 2024"',
  () => '"1,5"',
  () => 'REPT("ab",200)',
  () => "TRUE",
  () => "#N/A",
  () => "Data!G9",
  () => "Data!A1",
  () => "Data!B1",
  () => "Data!C4",
  () => "Data!A1:A8",
  () => "Data!A1:D1",
  () => "Data!B1:C8",
  () => "Data!A:A",
  () => "Data!1:1",
  () => "Main:Data!A1",
  () => "Data!H1#",
  () => "{1,2;3,4}",
  () => '{"a",TRUE,#N/A,"3"}',
  () => "{5}",
  () => "SEQUENCE(3)",
  () => "FILTER(Data!A1:A8,Data!A1:A8>2)",
  () => "OFFSET(Data!A1,0,0,3,2)",
  () => 'INDIRECT("Data!A1:A3")',
  () => "Nums",
  () => "Later",
  () => "Missing",
  () => "Sales[Units]",
  () => "Sales",
  () => "(Data!A1:A2,Data!C1)",
  () => "LAMBDA(x,x+1)",
  () => "Twice",
  (given) => `LET(v,${given || 1},v)`,
  (given) => `IF({TRUE;TRUE},${given || 1})`,
  (given) => `IF(SEQUENCE(1,2)>0,${given || 1})`,
  (given) => `CHOOSE(1,${given || 1})`,
  (given) => `@${given || 1}`,
  (given) => `(${given || 1})&""`,
];

/** The sheets, names and table every generated formula can use, then one sheet for each seed. */
function formula_workbook(seeds: readonly Seed[]): Step[] {
  const grid = (cells: readonly CellInput[][]): CellInput[][] => cells.map((row) => [...row]);
  return [
    { op: "sheet", name: "Main", rows: FORMULA_ROWS, cols: FORMULA_COLS, storage: "dense" },
    { op: "sheet", name: "Data", rows: FORMULA_ROWS, cols: FORMULA_COLS, storage: "dense" },
    ...seeds.map(
      (_, index): Step => ({
        op: "sheet",
        name: `S${index}`,
        rows: SEED_ROWS,
        cols: SEED_COLS,
        storage: "dense",
      }),
    ),
    { op: "write", sheet: 1, row: 0, col: 0, how: "block", cells: grid(DATA_SHEET) },
    { op: "write", sheet: 1, row: TABLE_ROW, col: 0, how: "block", cells: grid(TABLE_SHEET) },
    {
      op: "table",
      id: "t1",
      name: "Sales",
      sheet: 1,
      rect: { row: TABLE_ROW, col: 0, rows: TABLE_SHEET.length, cols: 3 },
      header: true,
      totals: false,
      columns: ["Item", "Units", "Price"],
    },
    {
      op: "name",
      name: "Nums",
      scope: null,
      target: { sheet: 1, rect: { row: 0, col: 0, rows: 4, cols: 1 } },
    },
    { op: "name", name: "Later", scope: null, target: { formula: "=OFFSET(Data!$A$1,0,0,3,1)" } },
    { op: "name", name: "Twice", scope: null, target: { formula: "=LAMBDA(x,x*2)" } },
    ...seeds.map(
      ({ cells }, index): Step => ({
        op: "write",
        sheet: index + 2,
        row: 0,
        col: 0,
        how: "block",
        cells: grid(cells),
      }),
    ),
  ];
}

function enter(formula: string): Step {
  return { op: "write", sheet: 0, ...TARGET, how: "cells", cells: [[{ f: formula }]] };
}

/** A case that enters `formulas` one after another in one cell of the same workbook. */
function formula_case(
  id: string,
  family: EngineCase["family"],
  seeds: readonly Seed[],
  formulas: readonly string[],
): EngineCase {
  const setup = formula_workbook(seeds);
  const text = formulas.map((formula): Step => ({ op: "text", formulas: [formula] }));
  return { id, family, setup: setup.length, steps: [...setup, ...formulas.map(enter), ...text] };
}

/** Every argument of one seed's call in every argument form, and the call cut after each argument. */
export function functionCases(name: string, seed: Seed, id: string): EngineCase[] {
  const args = seed.args.map((arg) => qualified(arg, "S0"));
  const call = (list: readonly string[]): string => `=${name}(${list.join(",")})`;
  const formulas = new Set([call(args)]);
  for (let kept = 0; kept < args.length; kept++) formulas.add(call(args.slice(0, kept)));
  formulas.add(call([...args, "1"]));
  formulas.add(call([...args, ""]));
  for (let index = 0; index < Math.min(args.length, ARGUMENTS_VARIED); index++) {
    for (const form of ARGUMENT_FORMS) {
      formulas.add(call(args.with(index, form(args[index] ?? ""))));
    }
  }
  const list = [...formulas];
  return Array.from({ length: Math.ceil(list.length / FORMULAS_PER_CASE) }, (_, part) =>
    formula_case(
      `${id}.${part + 1}`,
      "function",
      [seed],
      list.slice(part * FORMULAS_PER_CASE, (part + 1) * FORMULAS_PER_CASE),
    ),
  );
}

/** Calls with several arguments in other forms at once. */
export function mixedCase(
  name: string,
  seeds: readonly Seed[],
  random: Random,
  id: string,
): EngineCase {
  const seed = random.pick(seeds);
  const formulas = Array.from({ length: FORMULAS_PER_CASE }, () => {
    const args = seed.args.map((arg) => {
      const given = qualified(arg, "S0");
      return random.chance(0.4) ? random.pick(ARGUMENT_FORMS)(given) : given;
    });
    return `=${name}(${args.join(",")})`;
  });
  return formula_case(id, "function", [seed], [...new Set(formulas)]);
}

/** Calls whose arguments are calls, picked from the whole library and from array functions. */
export function nestedCase(
  seeds: SeedCalls,
  arrays: readonly string[],
  random: Random,
  id: string,
): EngineCase {
  const names = [...seeds.keys()];
  const used: Seed[] = [];
  const build = (name: string, depth: number): string => {
    const seed = random.pick(seeds.get(name) ?? []);
    let slot = used.indexOf(seed);
    if (slot === -1) slot = used.push(seed) - 1;
    const args = seed.args.map((arg) => qualified(arg, `S${slot}`));
    const nested = args.length === 0 ? -1 : random.between(0, Math.min(args.length, 3) - 1);
    return `${name}(${args
      .map((arg, index) => {
        if (/^LAMBDA\(/i.test(arg)) return arg;
        if (depth < NESTING_LIMIT && (index === nested || random.chance(0.15))) {
          return build(random.chance(0.75) ? random.pick(arrays) : random.pick(names), depth + 1);
        }
        return random.chance(0.1) ? random.pick(ARGUMENT_FORMS)(arg) : arg;
      })
      .join(",")})`;
  };
  const formulas: string[] = [];
  // A few seeds serve all formulas of the case, so it keeps few sheets.
  for (let tries = 0; tries < 12 && used.length < 24; tries++) {
    const array = random.chance(0.6);
    formulas.push(`=${build(array ? random.pick(arrays) : random.pick(names), 1)}`);
  }
  return formula_case(id, "nested", used, formulas);
}

const BINARY = ["+", "-", "*", "/", "^", "&", "=", "<>", "<", ">="];
const OPERANDS = ["1", "2.5", "Data!A1", "Data!A2", '"3"', "TRUE", "Data!B1", "Nums", "Data!A1:A3", "-4%"];

function repeated(count: number, separator: string, item: (index: number) => string): string {
  return Array.from({ length: count }, (_, index) => item(index)).join(separator);
}

/** Long and deep expressions, with sizes on both sides of the engine's limits. */
export function longCase(random: Random, id: string): EngineCase {
  const operand = () => random.pick(OPERANDS);
  const count = random.pick([20, 63, 64, 65, 120, 253, 256, 400, 900, 2_000]);
  const width = random.pick([100, 254, 255, 256]);
  const depth = random.pick([10, 60, 64, 65, 120, 250, 255, 257, 400]);
  const formulas = [
    `=${repeated(count, "+", operand)}`,
    `=${operand()}${repeated(count, "", () => random.pick(BINARY) + operand())}`,
    `=${repeated(count, "&", (index) => `"${index % 10}"`)}`,
    `=${"(".repeat(depth)}1${")".repeat(depth)}`,
    `=${"-".repeat(depth)}1`,
    `=1${"%".repeat(depth)}`,
    `=${"ABS(".repeat(depth)}-1${")".repeat(depth)}`,
    `=${repeated(depth, "", (index) => `IF(Data!A1=${index},${index},`)}0${")".repeat(depth)}`,
    `=SUM(${repeated(width, ",", operand)})`,
    `=LET(${repeated(Math.min(count, 126), ",", (index) => `v${index}_,${index === 0 ? 1 : `v${index - 1}_+1`}`)},v0_)`,
    `=LET(f,LAMBDA(me,n,IF(n<1,0,1+me(me,n-1))),f(f,${depth}))`,
    `=REDUCE(0,SEQUENCE(${count}),LAMBDA(a,b,a+b))`,
    `=${"SORT(".repeat(Math.min(depth, 60))}Data!A1:A4${")".repeat(Math.min(depth, 60))}`,
    `=SUM(${"IF(Data!A1:A4>0,".repeat(Math.min(depth, 60))}1${")".repeat(Math.min(depth, 60))})`,
    `=LEN("${"x".repeat(width)}")`,
    `={${repeated(width, ",", String)}}`,
  ];
  return formula_case(id, "long", [], formulas);
}

/** The functions in a formula, by the calls in its tree. */
export function calledFunctions(tree: FormulaNode): string[] {
  return [...formulaNodes(tree)].filter(({ name }) => name !== "").map(({ name }) => name);
}

/** `formula` with one argument of one of its calls replaced by a random form. */
export function varied(formula: string, random: Random): string {
  const tree = parseFormula(formula);
  if (!tree) return formula;
  const args = [...formulaNodes(tree)].flatMap(({ kind, children }) =>
    kind === "call" ? children : [],
  );
  if (args.length === 0) return formula;
  const { start, end } = random.pick(args);
  return splice(formula, start, end, random.pick(ARGUMENT_FORMS)(formula.slice(start, end)));
}
