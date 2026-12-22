/**
 * One engine family loading cold, in a fresh process: from the call that first
 * needs the family to the right value once the family has loaded on demand.
 * `formula-gate.ts --scenario cold-family` runs one process per case and fails
 * on a wrong value.
 *
 *   SHEETWRITE_BENCH_ENGINE=cold-family bun run src/formula-cold-family.ts <case>
 *
 * A formula records the families it needs while they are missing, shows
 * `#GETTING_DATA`, and recalculates once `families.loadPending()` brings them. An
 * engine call outside a formula (pivots, XLSX conversion, memory state) is
 * refused instead, and its caller loads the family, as core does.
 */
import type { EngineFamily } from "@sheetwrite/wasm";

import { CellStore, engine, ENGINE_SCENARIO } from "./formula-engine.js";
import { assert, createFormulaFixture, expectedFormulaOutput } from "./formula-fixtures.js";
import { now } from "./stats.js";

/** A value written to the sheet before the formula, at a zero-based position. */
interface SeedCell {
  readonly row: number;
  readonly column: number;
  readonly value: string | number;
}

interface FormulaCase {
  readonly kind: "formula";
  readonly formula: string;
  readonly expected: number;
  /** The families the formula loads, with the ones they require. */
  readonly families: readonly EngineFamily[];
  /** Inputs the formula reads, which sit left of {@link FORMULA_CELL}. */
  readonly cells?: readonly SeedCell[];
}

/** Where a formula case's formula goes: E1, clear of the seeded inputs in A:D. */
const FORMULA_CELL = { row: 0, column: 4 } as const;
/** The sheet's size: columns A to E, rows 1 to 3. */
const SHEET_COLUMNS = 5;
const SHEET_ROWS = 3;

interface CallCase {
  readonly kind: "pivot" | "xlsx" | "memory";
  readonly families: readonly EngineFamily[];
}

type ColdFamilyCase = FormulaCase | CallCase;

/**
 * One case per family, plus the functions whose code moved into a family
 * through a shared entry point: trigonometry and numerals, the array path of
 * IF and TRANSPOSE, GROUPBY with its LAMBDA. Every formula rounds, so the
 * expected value holds on every platform.
 */
export const COLD_FAMILY_CASES: Readonly<Record<string, ColdFamilyCase>> = {
  stats: {
    kind: "formula",
    formula: "=ROUND(NORM.DIST(1,0,1,TRUE),9)",
    expected: 0.841344746,
    families: ["stats"],
  },
  "stats-gamma": {
    kind: "formula",
    formula: "=ROUND(GAMMA(-0.5),9)",
    expected: -3.544907702,
    families: ["stats"],
  },
  forecast: {
    kind: "formula",
    formula:
      "=ROUND(FORECAST.ETS(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}),9)",
    expected: 13.799388542,
    families: ["stats", "forecast"],
  },
  finance: {
    kind: "formula",
    formula: "=ROUND(NPER(0.05,-100,1000),9)",
    expected: 14.206699083,
    families: ["finance"],
  },
  engineering: {
    kind: "formula",
    formula: '=ROUND(CONVERT(1,"m","ft"),9)',
    expected: 3.280839895,
    families: ["engineering"],
  },
  "engineering-complex": {
    kind: "formula",
    formula: '=ROUND(IMREAL(IMSIN("1+i"))+BESSELJ(1.5,1),9)',
    expected: 1.856394089,
    families: ["engineering"],
  },
  math: { kind: "formula", formula: "=FACT(5)", expected: 120, families: ["math"] },
  "math-trig-numerals": {
    kind: "formula",
    formula: "=ROUND(SIN(1),6)+LEN(ROMAN(4))",
    expected: 2.841471,
    families: ["math"],
  },
  lambda: {
    kind: "formula",
    formula: "=MAP(SEQUENCE(1),LAMBDA(x,x+1))",
    expected: 2,
    families: ["lambda"],
  },
  array: {
    kind: "formula",
    formula: "=ROWS(VSTACK(1,2,3))",
    expected: 3,
    families: ["array", "lambda"],
  },
  "array-branches": {
    kind: "formula",
    formula: "=SUM(TRANSPOSE({1,2,3}))+ROWS(CHOOSEROWS({1;2;3},1,2))+SUM(IF({1,0,1}=1,2,0))",
    expected: 12,
    families: ["array", "lambda"],
  },
  "array-groupby": {
    kind: "formula",
    formula: '=INDEX(GROUPBY({"a";"a";"b"},{1;2;3},LAMBDA(v,SUM(v))),1,2)',
    expected: 3,
    families: ["array", "lambda"],
  },
  text: {
    kind: "formula",
    formula: '=LEN(TEXTBEFORE("abc-def","-"))',
    expected: 3,
    families: ["text"],
  },
  dates: {
    kind: "formula",
    formula: "=NETWORKDAYS.INTL(45000,45010)",
    expected: 8,
    families: ["dates"],
  },
  database: {
    kind: "formula",
    // Excel refuses an array constant as the database, so the inputs are cells.
    formula: "=DCOUNTA(A1:A3,1,C1:C2)",
    expected: 1,
    families: ["database"],
    cells: [
      { row: 0, column: 0, value: "x" },
      { row: 1, column: 0, value: 1 },
      { row: 2, column: 0, value: 2 },
      { row: 0, column: 2, value: "x" },
      { row: 1, column: 2, value: 1 },
    ],
  },
  pivot: { kind: "pivot", families: ["pivot", "lambda"] },
  xlsx: { kind: "xlsx", families: ["xlsx"] },
  memory: { kind: "memory", families: ["memory"] },
};

/** One case's result, as the gate reads it from the child's standard output. */
export interface ColdFamilyResult {
  readonly case: string;
  /** The families that arrived, in the engine's order. */
  readonly families: readonly string[];
  /** What the cell showed, or the error the call raised, before the family arrived. */
  readonly before: string;
  readonly value: string;
  readonly expected: string;
  readonly correct: boolean;
  /** From the call that first needs the family to the right value. */
  readonly msToValue: number;
}

/** A small pivot-rebuild fixture: the family's load, not the pivot's size, is measured. */
const PIVOT_ROWS = 1_000;
const MEMORY_VALUE = 42;
const XLSX_FORMULA = "_xlfn.NORM.DIST(1,0,1,TRUE)";
const XLSX_EXPECTED = "NORM.DIST(1,0,1,TRUE)";

/** A cold case before its family arrives, and how to read its value after. */
interface ColdStart {
  readonly started: number;
  readonly before: string;
  readonly loaded: Promise<number>;
  readonly finish: () => { value: string; expected: string };
}

function refusal(call: () => unknown): string {
  try {
    call();
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
  throw new Error("The engine ran a call whose family is not loaded");
}

function cell_text(store: CellStore, sheet: number, row = 0, column = 0): string {
  const cell = store.getCell(sheet, row, column);
  const value = cell.string ?? cell.num;
  cell.free();
  return String(value);
}

function start_formula(cold: FormulaCase): ColdStart {
  const store = new CellStore();
  const sheet = store.addSheet(SHEET_COLUMNS, SHEET_ROWS);
  for (const { row, column, value } of cold.cells ?? []) {
    if (typeof value === "number") store.setNumber(sheet, row, column, value, 0);
    else store.setString(sheet, row, column, value, 0);
  }
  const { row, column } = FORMULA_CELL;
  const stop = engine.families.onResident((mask) => store.recalculateFamilies(mask));
  const started = now();
  store.setFormula(sheet, row, column, cold.formula, 0);
  store.recompute(sheet);
  return {
    started,
    before: cell_text(store, sheet, row, column),
    loaded: engine.families.loadPending(),
    finish: () => {
      const value = cell_text(store, sheet, row, column);
      stop();
      store.free();
      return { value, expected: String(cold.expected) };
    },
  };
}

/** A call outside a formula is refused while its family is missing; its caller loads the family. */
function start_call(cold: CallCase): ColdStart {
  const refused = (call: () => unknown, finish: ColdStart["finish"]): ColdStart => {
    const started = now();
    const before = refusal(call);
    return { started, before, loaded: engine.families.load(cold.families), finish };
  };
  if (cold.kind === "pivot") {
    const fixture = createFormulaFixture("pivot-rebuild", PIVOT_ROWS);
    return refused(
      () => fixture.run(),
      () => {
        fixture.run();
        const value = String(fixture.check());
        fixture.dispose();
        return { value, expected: String(expectedFormulaOutput("pivot-rebuild", PIVOT_ROWS)) };
      },
    );
  }
  if (cold.kind === "xlsx") {
    const convert = () =>
      engine.convertXlsxFormulas(
        XLSX_FORMULA,
        new Uint32Array([XLSX_FORMULA.length]),
        false,
        false,
        [],
        "",
        new Uint32Array(1),
      );
    return refused(convert, () => ({ value: convert().join(), expected: XLSX_EXPECTED }));
  }
  const store = new CellStore();
  const sheet = store.addSheet(1, 1);
  store.setNumber(sheet, 0, 0, MEMORY_VALUE, 0);
  return refused(
    () => store.exportMemoryState(),
    () => {
      const moved = CellStore.importMemoryState(store.exportMemoryState());
      const value = cell_text(moved, sheet);
      moved.free();
      store.free();
      return { value, expected: String(MEMORY_VALUE) };
    },
  );
}

if (import.meta.main) {
  const name = process.argv[2];
  const cold = name === undefined ? undefined : COLD_FAMILY_CASES[name];
  if (name === undefined || cold === undefined) {
    throw new Error(`Name one case: ${Object.keys(COLD_FAMILY_CASES).join(", ")}`);
  }
  assert(ENGINE_SCENARIO === "cold-family", "run with SHEETWRITE_BENCH_ENGINE=cold-family");
  await engine.load();
  const start = cold.kind === "formula" ? start_formula(cold) : start_call(cold);
  const mask = await start.loaded;
  const { value, expected } = start.finish();
  const elapsed = now() - start.started;
  const arrived = engine.FAMILY_NAMES.filter(
    (family) => (mask & (1 << engine.FAMILY_BITS[family])) !== 0,
  );
  const wanted = engine.FAMILY_NAMES.filter((family) => cold.families.includes(family));
  assert(
    arrived.join() === wanted.join(),
    `${name} loaded [${arrived.join()}], expected [${wanted.join()}]`,
  );
  const result: ColdFamilyResult = {
    case: name,
    families: arrived,
    before: start.before,
    value,
    expected,
    correct: value === expected,
    msToValue: elapsed,
  };
  process.stdout.write(`${JSON.stringify(result)}\n`);
}
