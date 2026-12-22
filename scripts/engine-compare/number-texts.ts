import type { Random } from "./random.js";
import type { CellInput, EngineCase, Step } from "./types.js";

const TEXTS_PER_CASE = 12;
const RESULTS_COL = 2;

const FIXED_TEXTS = [
  "inf",
  "-inf",
  "+Inf",
  "infinity",
  "nan",
  "NaN",
  "-nan",
  "1E308",
  "1.7976931348623157E308",
  "1.7976931348623158E308",
  "1.7976931348623159E308",
  "1E309",
  "-1E309",
  "9.99999999999999E307",
  "1E-307",
  "2.2250738585072014E-308",
  "2.2250738585072011E-308",
  "1E-308",
  "1E-309",
  "4.9E-324",
  "2.4E-324",
  "1E-400",
  "0E0",
  "0E400",
  "0E-400",
  "-0",
  "-0E5",
  "0.000E+999",
  "00012",
  "0x10",
  "1e",
  "1E+",
  "E5",
  "1E5E5",
  "1E+05",
  "1e5.5",
  ".5",
  "5.",
  ".",
  "-.5E-1",
  "1.e3",
  "--5",
  "+-5",
  "5-",
  "(5)",
  "(-5)",
  " 12 ",
  "1 2",
  "1\u00a02",
  "12\t",
  "1,234",
  "1,23",
  "12,34,567",
  "1,234.5E2",
  "$1,234.50",
  "-$5",
  "$-5",
  "€5",
  "50%",
  "5%%",
  "%5",
  "1E2%",
  "٣",
  "１２",
  "1_000",
  "1/2",
  "1 1/2",
  "0 3/4",
  "1:30",
  "TRUE",
  "",
] as const;

/** Digit counts at which reading, rounding to 15 digits or counting in an integer changes. */
const DIGITS = [1, 2, 9, 10, 14, 15, 16, 17, 18, 19, 20, 21, 25, 40, 309, 400] as const;
const EXPONENTS = [
  0, 1, -1, 5, 15, 16, 20, 21, 22, 23, -5, -15, -22, -23, 290, 300, 307, 308, 309, 310, -290, -300,
  -307, -308, -309, -310, -323, -324, -325, 400, -400, 99999, -99999,
] as const;

function digits(random: Random, count: number): string {
  // Halfway points and runs of nines are where a reader that rounds twice goes wrong.
  const fill = random.pick(["random", "random", "9", "0", "half"] as const);
  const lead = String(random.between(1, 9));

  if (fill === "random") {
    return lead + Array.from({ length: count - 1 }, () => random.between(0, 9)).join("");
  }

  if (fill === "half") return `${lead}${"0".repeat(Math.max(0, count - 2))}5`;
  return lead + fill.repeat(count - 1);
}

function number_text(random: Random): string {
  if (random.chance(0.3)) return random.pick(FIXED_TEXTS);
  const zeros = random.chance(0.15) ? "0".repeat(random.between(1, 20)) : "";
  const written = zeros + digits(random, random.pick(DIGITS));
  const point = random.chance(0.6) ? random.between(0, written.length) : undefined;
  const placed =
    point === undefined ? written : `${written.slice(0, point)}.${written.slice(point)}`;
  const sign = random.pick(["", "", "", "-", "+"]);
  if (random.chance(0.45)) return sign + placed;
  const exponent = random.pick(EXPONENTS);
  const mark = random.pick(["E", "E", "e"]);
  const plus = exponent >= 0 && random.chance(0.4) ? "+" : "";
  const pad = random.chance(0.15) ? "00" : "";
  return `${sign}${placed}${mark}${exponent < 0 ? "-" : plus}${pad}${Math.abs(exponent)}`;
}

/** The formulas that read the text in `cell`, as a text and, where it can be one, as a literal. */
function readings(text: string, cell: string): string[] {
  const quoted = `"${text.replaceAll('"', '""')}"`;
  const literal = /^[-+]?[\d.]+(?:[eE][-+]?\d+)?%?$/.test(text)
    ? [
        `=${text}`,
        `=(${text})&""`,
        `=SUM({${text.replace(/^\+/, "")},1})`,
        `=ROUND(${text},3)`,
        `=${text}=${cell}+0`,
        `=1/${text}`,
      ]
    : [];
  return [
    `=VALUE(${cell})`,
    `=${cell}+0`,
    `=-${quoted}`,
    `=NUMBERVALUE(${quoted})`,
    `=NUMBERVALUE(${quoted},",",".")`,
    `=SUM(${quoted},1)`,
    `=ISNUMBER(--${cell})`,
    `=COUNTIF(A1:B${TEXTS_PER_CASE},${quoted})`,
    `=COUNTIF(A1:B${TEXTS_PER_CASE},">="&${cell})`,
    `=MATCH(VALUE(${cell}),B1:B${TEXTS_PER_CASE},0)`,
    `=VALUE(${cell})&""`,
    `=TEXT(${cell},"0.0000000000000000E+00")`,
    `=TEXT(VALUE(${cell}),"General")`,
    `=FIXED(${cell},4)`,
    `=N(${cell})`,
    `=INT(${cell})`,
    `=DATEVALUE(${cell})`,
    `=TIMEVALUE(${cell})`,
    `=IMABS(${cell})`,
    `=HEX2DEC(${cell})`,
    `=DOLLAR(${cell})`,
    `=EXACT(VALUE(${cell}),${cell})`,
    ...literal,
  ];
}

/** Number texts in cells, criteria, arguments and literals, and doubles with chosen bits. */
export function numberTextCase(random: Random, id: string): EngineCase {
  const texts = Array.from({ length: TEXTS_PER_CASE }, () => number_text(random));
  const inputs = texts.map((text): CellInput[] => {
    const number = Number(text.trim() || "0");
    const stored = Number.isFinite(number)
      ? number
      : random.next() * 2 ** random.between(-1074, 1023);
    return [text, Object.is(stored, -0) ? { n: "-0" } : stored];
  });

  const setup: Step[] = [
    { op: "sheet", name: "Numbers", rows: 60, cols: 8, storage: "dense" },
    { op: "write", sheet: 0, row: 0, col: 0, how: "block", cells: inputs },
  ];

  const reads = texts.map((text, row): Step => {
    const formulas = readings(text, `A${row + 1}`);
    const cells = [...formulas, `=B${row + 1}&""`, `=TEXT(B${row + 1},"0.00E+00")`];

    return {
      op: "write",
      sheet: 0,
      row: 0,
      col: RESULTS_COL,
      how: "block",
      cells: cells.map((f) => [{ f }]),
    };
  });

  const formulas = texts.flatMap((text) => (/^[\d.]+[eE\d.+-]*$/.test(text) ? [`=${text}`] : []));
  return {
    id,
    family: "numbers",
    steps: [...setup, ...reads, { op: "text", formulas }],
    setup: setup.length,
  };
}
