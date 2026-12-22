import type { Random } from "./random.js";
import type { CellInput, EngineCase, Step } from "./types.js";

const VALUES_PER_CASE = 10;
const READ_COL = 3;
/** Rows below the list, so a range can end in blanks. */
const ROWS_BELOW = 6;

const TEXTS = ["a", "B", "b", "ba", "c", "K", "z", "", "5", "é", "~", "a*"] as const;
const ERRORS = [0, 1, 5] as const;

type Kind = "number" | "text" | "logical" | "blank" | "error";
/** How often each kind of value is in a list; most lists hold one kind, with a few others between. */
const MIXES: readonly (readonly [Kind, number][])[] = [
  [["number", 1]],
  [["text", 1]],
  [
    ["number", 0.8],
    ["blank", 0.2],
  ],
  [
    ["number", 0.7],
    ["text", 0.3],
  ],
  [
    ["number", 0.6],
    ["text", 0.15],
    ["blank", 0.15],
    ["logical", 0.1],
  ],
  [
    ["number", 0.75],
    ["error", 0.1],
    ["blank", 0.15],
  ],
  [
    ["text", 0.7],
    ["blank", 0.2],
    ["number", 0.1],
  ],
  [
    ["logical", 0.5],
    ["number", 0.3],
    ["blank", 0.2],
  ],
];

function value_of(random: Random, kind: Kind): CellInput {
  switch (kind) {
    case "number":
      // Few different numbers, so that lists hold runs of equal ones.
      return random.chance(0.2) ? random.between(-30, 60) / 10 : random.between(-2, 9);
    case "text":
      return random.pick(TEXTS);
    case "logical":
      return random.chance(0.5);
    case "blank":
      return null;
    case "error":
      return { e: random.pick(ERRORS) };
  }
}

function kind_from(random: Random, mix: readonly (readonly [Kind, number])[]): Kind {
  let left = random.next();

  for (const [kind, share] of mix) {
    left -= share;
    if (left < 0) return kind;
  }

  return mix[0]?.[0] ?? "number";
}

/** Excel's order: numbers, texts, logicals; blanks and errors stay where they are. */
function rank(input: CellInput): number {
  if (typeof input === "number") return 0;
  if (typeof input === "string") return 1;
  return typeof input === "boolean" ? 2 : 3;
}

function compared(left: CellInput, right: CellInput): number {
  if (rank(left) !== rank(right)) return rank(left) - rank(right);
  if (typeof left === "string") return left.localeCompare(String(right), "en");
  return Number(left) - Number(right);
}

/** Sorts what can be compared and leaves the blanks and errors between, or only nearly sorts. */
function arranged(random: Random, list: CellInput[]): CellInput[] {
  const order = random.pick(["up", "up", "up", "down", "nearly", "none"] as const);
  if (order === "none") return list;
  const sorted = list.filter((input) => rank(input) < 3).sort(compared);
  if (order === "down") sorted.reverse();
  let next = 0;
  const placed = list.map((input) => (rank(input) < 3 ? (sorted[next++] ?? null) : input));

  if (order === "nearly" && placed.length > 1) {
    const [a, b] = [random.between(0, placed.length - 1), random.between(0, placed.length - 1)];
    [placed[a], placed[b]] = [placed[b] ?? null, placed[a] ?? null];
  }

  return placed;
}

/** Every search of the value in D1 through the list, and through ranges that go past it. */
function searches(random: Random, rows: number): string[] {
  const first = random.chance(0.3) ? random.between(1, rows) : 1;
  const last = random.chance(0.4) ? rows + random.between(1, ROWS_BELOW) : rows;
  const list = `A${first}:A${last}`;
  const results = `B${first}:B${last}`;
  const table = `A${first}:B${last}`;

  return [
    `=MATCH(D1,${list})`,
    `=MATCH(D1,${list},)`,
    `=MATCH(D1,${list},1)`,
    `=MATCH(D1,${list},0)`,
    `=MATCH(D1,${list},-1)`,
    `=MATCH(D1,${list},E1)`,
    `=MATCH(D1,A:A)`,
    `=MATCH(D1,TRANSPOSE(${list}),1)`,
    `=MATCH(D1,TRANSPOSE(${list}),-1)`,
    `=LOOKUP(D1,${list})`,
    `=LOOKUP(D1,${list},${results})`,
    `=LOOKUP(D1,${table})`,
    `=VLOOKUP(D1,${table},2)`,
    `=VLOOKUP(D1,${table},2,)`,
    `=VLOOKUP(D1,${table},2,FALSE)`,
    `=VLOOKUP(D1,A:B,2,TRUE)`,
    `=HLOOKUP(D1,TRANSPOSE(${table}),2)`,
    `=XMATCH(D1,${list})`,
    `=XMATCH(D1,${list},-1)`,
    `=XMATCH(D1,${list},1)`,
    `=XMATCH(D1,${list},-1,-1)`,
    `=XMATCH(D1,${list},0,2)`,
    `=XMATCH(D1,${list},-1,2)`,
    `=XMATCH(D1,${list},1,2)`,
    `=XMATCH(D1,${list},0,-2)`,
    `=XMATCH(D1,${list},-1,-2)`,
    `=XLOOKUP(D1,${list},${results},"none",-1)`,
    `=XLOOKUP(D1,${list},${results},"none",1)`,
    `=XLOOKUP(D1,${list},${results},"none",1,-1)`,
    `=XLOOKUP(D1,${list},${results},"none",0,2)`,
    `=INDEX(${results},MATCH(D1,${list}))`,
  ];
}

/** Exact, approximate and binary searches through lists that are sorted, nearly sorted or not. */
export function lookupSearchCase(random: Random, id: string): EngineCase {
  const rows = random.pick([1, 2, 3, 5, 7, 8, 9, 10, 12, 16, 17, 24, 33]);
  const mix = random.pick(MIXES);
  const unordered = Array.from({ length: rows }, () => value_of(random, kind_from(random, mix)));
  const list = arranged(random, unordered);
  const setup: Step[] = [
    { op: "sheet", name: "Lists", rows: 80, cols: 8, storage: random.pick(["dense", "paged"]) },
    {
      op: "write",
      sheet: 0,
      row: 0,
      col: 0,
      how: "block",
      cells: list.map((input, row) => [input, (row + 1) * 10]),
    },
  ];

  const reads = Array.from({ length: VALUES_PER_CASE }, (): Step => {
    const near = random.pick(list);
    const wanted =
      random.chance(0.6) && near !== null
        ? near
        : value_of(random, kind_from(random, random.pick(MIXES)));
    const formulas = searches(random, rows);

    return {
      op: "write",
      sheet: 0,
      row: 0,
      col: READ_COL,
      how: "block",
      cells: [[wanted], ...formulas.map((f) => [{ f }])],
    };
  });

  return { id, family: "searches", steps: [...setup, ...reads], setup: setup.length };
}
