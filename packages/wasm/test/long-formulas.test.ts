import { describe, expect, it } from "bun:test";

/** The most characters Excel allows in a formula. */
const FORMULA_LENGTH = 8_192;
const PROBE = `${import.meta.dir}/long-formula-probe.mjs`;

/** `head`, then as many `part`s as a formula has room for, then `tail`. */
function longest(head: string, part: string, tail = ""): string {
  const room = FORMULA_LENGTH - head.length - tail.length;
  return head + part.repeat(Math.floor(room / part.length)) + tail;
}

// A stack overflow ends the engine for good, so each formula has a process of its own.
describe.each([
  ["empty calls", longest("=LAMBDA(x,x)", "()"), "#VALUE!"],
  ["calls", longest("=LAMBDA(x,x)", "(1)"), "#VALUE!"],
  [
    "calls of a function that returns itself",
    longest("=LET(f,LAMBDA(g,g),f", "(f)", ")"),
    "#VALUE!",
  ],
  ["calls in an argument", longest("=LAMBDA(x,x)(LAMBDA(x,x)", "()", ")"), "#VALUE!"],
  ["calls after a reference operator", longest("=A1:LAMBDA(x,x)", "(A1)"), "#VALUE!"],
  ["percent signs", longest("=1", "%"), "0"],
  ["signs", longest("=", "--", "1"), "1"],
  ["implicit intersections", longest("=", "@", "A1"), "7"],
  ["ranges", longest("=SUM(A1", ":B2", ")"), "7"],
  ["intersections", longest("=SUM(A1:B2", " A1:B2", ")"), "7"],
  ["unions", longest("=SUM((A1", ",A1", "))"), "19096"],
  ["spill references", longest("=A1", "#"), "#VALUE!"],
  ["brackets", longest("=", "(", "1"), "#VALUE!"],
])("a formula as long as Excel allows, with %s", (_, formula, expected) => {
  it.each(["cell", "name"])("leaves the workbook readable in a %s", (place) => {
    const run = Bun.spawnSync(["node", "--stack-size=984", PROBE, place, formula]);
    const [shown, first] = run.stdout.toString().trim().split("\n");
    expect(first).toBe("A1 7");
    if (place === "cell") expect(shown).toBe(expected);
  });
});

/** `open` 60 times, `middle`, then the brackets closed: Excel allows 64 nested functions. */
const nested = (open: string, middle: string) => open.repeat(60) + middle + ")".repeat(60);
const stacks = (middle: string) => `SUM(${nested("VSTACK(", middle)})`;
/** Each call goes through eight arrays that a LET names. */
const NAMED_ARRAYS = `LAMBDA(self,n,IF(n=0,0,1+SUM(${"LET(p,VSTACK(".repeat(8)}self(self,n-1)${"),q,p,q)".repeat(8)})))`;

it.each([
  ["a LAMBDA with a deeply nested body", `=LAMBDA(x,${nested("IF(x>9,1,1+", "x")})(1)`, "61"],
  [
    "a LAMBDA with a deeply nested argument",
    `=LAMBDA(x,x)(${nested("ABS(1+2*", "1")})`,
    String(2 ** 61),
  ],
  ["deeply nested arrays", `=${stacks("{1,2}")}`, "3"],
  ["a LAMBDA with deeply nested arrays", `=LAMBDA(x,${stacks("x+{1,2}")})(1)`, "5"],
  [
    "a recursion through arrays that LET names",
    `=LET(deep,${NAMED_ARRAYS},deep(deep,5000))`,
    "#NUM!",
  ],
])("calculates %s", (_, formula, expected) => {
  const run = Bun.spawnSync(["node", "--stack-size=984", PROBE, "cell", formula]);
  expect(run.stdout.toString().trim().split("\n")).toEqual([expected, "A1 7"]);
});
