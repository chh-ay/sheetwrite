import type { Random } from "./random.js";
import type { CellInput, EngineCase, Step } from "./types.js";

const TEXTS = 12;
const PATTERNS_PER_CASE = 12;
const PATTERN_COL = 2;
const LAST_ROW = TEXTS + 1;
/** The longest text a criterion may be compared with in Excel, and the lengths around it. */
const LONG_LENGTHS = [254, 255, 256, 300] as const;

const FIXED_TEXTS = [
  "",
  " ",
  "app",
  "apple",
  "Apple",
  "APPLE",
  "apples",
  "ap*le",
  "ap?le",
  "ap~le",
  "~",
  "*",
  "?",
  "**",
  "~*",
  "a\nb",
  "caf\u00e9",
  "CAF\u00c9",
  "cafe\u0301",
  "stra\u00dfe",
  "STRASSE",
  "\u0130stanbul",
  "istanbul",
  "\u03a3\u03af\u03c3\u03c5\u03c6\u03bf\u03c2",
  "\u03c3\u03af\u03c3\u03c5\u03c6\u03bf\u03c3",
  "\ud83c\udf4e",
  "a\ud83c\udf4eb",
  "\uff21\uff42",
  "12",
  "1.5",
  "TRUE",
  "#N/A",
  "=app",
  ">app",
] as const;
const ALPHABET = [
  "a",
  "b",
  "A",
  "B",
  "\u00e9",
  "\u00c9",
  "\ud83c\udf4e",
  "~",
  "*",
  "?",
  " ",
] as const;
const OPERATORS = ["=", "<>", ">", "<", ">=", "<="] as const;

function made_text(random: Random): string {
  if (random.chance(0.6)) return random.pick(FIXED_TEXTS);
  if (random.chance(0.1)) return "a".repeat(random.pick(LONG_LENGTHS));
  return Array.from({ length: random.between(1, 8) }, () => random.pick(ALPHABET)).join("");
}

/** A pattern that matches `text` or only just doesn't. */
function pattern_of(random: Random, text: string): string {
  const letters = [...text];
  const at = random.between(0, letters.length);
  const [head, tail] = [letters.slice(0, at).join(""), letters.slice(at).join("")];
  const escaped = text.replace(/[~*?]/g, "~$&");

  return random.pick([
    () => text,
    () => escaped,
    () => `${text}?`,
    () => `?${text}`,
    () => `${text}*`,
    () => `*${text}`,
    () => `${head}?${letters.slice(at + 1).join("")}`,
    () => `${head}?${tail}`,
    () => `${head}*${tail}`,
    () => `${head}*`,
    () => `*${tail}`,
    () => `*${letters.slice(at, at + 2).join("")}*`,
    () => `${head}~${tail}`,
    () => `${text}~`,
    () => "?".repeat(text.length),
    () => "?".repeat(letters.length),
    () => `${"?".repeat(letters.length)}*`,
    () => "*a".repeat(random.between(2, 8)) + random.pick(["", "b", "?"]),
    () => text.toUpperCase(),
    () => `${head.toLowerCase()}*${tail.toUpperCase()}`,
  ])();
}

/** The formulas that match the pattern in C2 against the texts, or `quoted`, the same as a literal. */
function readings(quoted: string): string[] {
  const [words, numbers] = [`A2:A${LAST_ROW}`, `B2:B${LAST_ROW}`];
  const table = `A1:B${LAST_ROW}`;

  return [
    `=COUNTIF(${words},C2)`,
    `=COUNTIF(${words},${quoted})`,
    `=COUNTIFS(${words},C2,${numbers},">3")`,
    `=SUMIF(${words},C2,${numbers})`,
    `=SUMIFS(${numbers},${words},C2)`,
    `=AVERAGEIF(${words},C2,${numbers})`,
    `=AVERAGEIFS(${numbers},${words},C2)`,
    `=MAXIFS(${numbers},${words},C2)`,
    `=MINIFS(${numbers},${words},C2)`,
    `=MATCH(C2,${words},0)`,
    `=MATCH(${quoted},${words},0)`,
    `=XMATCH(C2,${words},2)`,
    `=XMATCH(C2,${words},2,-1)`,
    `=XMATCH(C2,${words})`,
    `=XLOOKUP(C2,${words},${numbers},"none",2)`,
    `=VLOOKUP(C2,A2:B${LAST_ROW},2,FALSE)`,
    `=HLOOKUP(C2,TRANSPOSE(A2:B${LAST_ROW}),2,FALSE)`,
    `=DCOUNTA(${table},1,C1:C2)`,
    `=DSUM(${table},2,C1:C2)`,
    `=TEXTJOIN(",",FALSE,IFERROR(SEARCH(C2,${words}),0))`,
    `=TEXTJOIN(",",FALSE,IFERROR(SEARCH(C2,${words},2),0))`,
    `=TEXTJOIN(",",FALSE,IFERROR(SEARCHB(C2,${words}),0))`,
    `=TEXTJOIN(",",FALSE,IFERROR(FIND(C2,${words}),0))`,
    `=TEXTJOIN(",",FALSE,COUNTIF(${words},${words}))`,
    `=SUMPRODUCT(--(${words}=C2))`,
  ];
}

/** Texts, and patterns close to them, in every function that matches patterns. */
export function textPatternCase(random: Random, id: string): EngineCase {
  const texts = Array.from({ length: TEXTS }, () => made_text(random));
  const words = texts.map((text, index): CellInput[] => [
    random.chance(0.08) ? random.pick([12, 1.5, true, null, { e: 0 }] as const) : text,
    index + 1,
  ]);
  const setup: Step[] = [
    { op: "sheet", name: "Words", rows: 60, cols: 8, storage: "dense" },
    { op: "write", sheet: 0, row: 0, col: 0, how: "block", cells: [["word", "n"], ...words] },
  ];

  const reads = Array.from({ length: PATTERNS_PER_CASE }, (): Step => {
    const plain = pattern_of(random, random.pick(texts));
    const pattern = random.chance(0.2) ? random.pick(OPERATORS) + plain : plain;
    const formulas = readings(`"${pattern.replaceAll('"', '""')}"`);

    return {
      op: "write",
      sheet: 0,
      row: 0,
      col: PATTERN_COL,
      how: "block",
      cells: [["word"], [pattern], ...formulas.map((f) => [{ f }])],
    };
  });

  return { id, family: "patterns", steps: [...setup, ...reads], setup: setup.length };
}
