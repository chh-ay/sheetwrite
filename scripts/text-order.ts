/**
 * Generates the engine's table of Excel's text order.
 *
 *   bun scripts/text-order.ts          write the table
 *   bun scripts/text-order.ts --check  fail when the table is stale
 *
 * Source: scripts/text-order/excel-order.txt, one line per letter in the order
 * Excel sorted them. Codes are hexadecimal. In `[letters]`, characters on one
 * line are the same letter; `accent.form:` in front of a group says how it
 * differs, and a kana adds four digits: large, hiragana, wide, and the vowel
 * (1 to 5) that a length mark after it repeats. `first-last` is a run of
 * letters. `[several]` lists characters that read as several letters, `[marks]`
 * the accent weight of each combining mark, `[last]` the characters that only
 * decide between texts that are equal otherwise, and `[ignored]` those that
 * never count.
 *
 * Output, in crates/base/src/text/text_order: `order.bin`, which `table.rs` reads,
 * and `ascii.rs`, the first weights of the ASCII characters.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "..");
const SOURCE_PATH = resolve(ROOT, "scripts/text-order/excel-order.txt");
const TABLE_PATH = resolve(ROOT, "crates/base/src/text/text_order/order.bin");
const ASCII_PATH = resolve(ROOT, "crates/base/src/text/text_order/ascii.rs");
const ASCII_COUNT = 128;
/** 0 marks an ASCII character that counts last, 1 is below every letter. */
const FIRST_ASCII_WEIGHT = 2;
/** Between two ASCII weights lies one for all other letters between them. */
const ASCII_WEIGHT_STEP = 2;
/** Marks a kana in the byte that otherwise holds the form. */
const KANA_FLAG = 0x80;
const CHANGES = { letter: 0, equal: 1, variant: 2, letter_variant: 3 } as const;
const CHANGE_COUNT = Object.keys(CHANGES).length;

interface Variant {
  readonly accent: number;
  readonly form: number;
}

interface Listed extends Variant {
  readonly code: number;
  readonly letter: number;
}

const PLAIN: Variant = { accent: 0, form: 0 };

class Bytes {
  readonly written: number[] = [];

  number(value: number): void {
    let rest = value;
    while (rest > 0x7f) {
      this.written.push((rest & 0x7f) | 0x80);
      rest >>>= 7;
    }
    this.written.push(rest);
  }

  /** A step up or down, small either way. */
  step(value: number): void {
    this.number(value >= 0 ? value * 2 : -value * 2 - 1);
  }
}

function sections_of(source: string): Map<string, string[]> {
  const sections = new Map<string, string[]>();
  let lines: string[] = [];
  for (const line of source.split("\n")) {
    const name = /^\[(\w+)\]$/.exec(line)?.[1];
    if (name !== undefined) {
      lines = [];
      sections.set(name, lines);
    } else if (line !== "") lines.push(line);
  }
  return sections;
}

function section(sections: ReadonlyMap<string, string[]>, name: string): string[] {
  const lines = sections.get(name);
  if (lines === undefined) throw new Error(`no [${name}] section`);
  return lines;
}

function codes_of(written: string): number[] {
  return written.split(",").map((code) => Number.parseInt(code, 16));
}

/** Splits `12.0:00C1,00E1` into its label and the rest. */
function labelled(written: string): [Variant, string] {
  const colon = written.indexOf(":");
  if (colon === -1) return [PLAIN, written];
  const [accent, form, kana] = written.slice(0, colon).split(".");
  let packed = Number(form);
  if (kana !== undefined) {
    const [large, hiragana, wide, vowel] = [...kana].map(Number);
    packed =
      KANA_FLAG | ((vowel ?? 0) << 3) | ((large ?? 0) << 2) | ((hiragana ?? 0) << 1) | (wide ?? 0);
  }
  return [{ accent: Number(accent), form: packed }, written.slice(colon + 1)];
}

function listed_letters(lines: readonly string[]): Listed[] {
  const listed: Listed[] = [];
  let letter = 0;
  for (const line of lines) {
    const run = /^([0-9A-F]+)-([0-9A-F]+)$/.exec(line);
    if (run !== null) {
      const last = Number.parseInt(run[2] ?? "", 16);
      for (let code = Number.parseInt(run[1] ?? "", 16); code <= last; code += 1) {
        letter += 1;
        listed.push({ code, letter, ...PLAIN });
      }
      continue;
    }
    letter += 1;
    for (const group of line.split(" ")) {
      const [variant, codes] = labelled(group);
      for (const code of codes_of(codes)) listed.push({ code, letter, ...variant });
    }
  }
  return listed;
}

/** Capitals that weigh what their small letter weighs; the engine adds them again. */
function without_capitals(listed: readonly Listed[]): Listed[] {
  const by_code = new Map(listed.map((entry) => [entry.code, entry]));
  return listed.filter((entry) => {
    const character = String.fromCodePoint(entry.code);
    const small = character.toLowerCase();
    if (entry.code < ASCII_COUNT || small === character || small.toUpperCase() !== character)
      return true;
    const twin = by_code.get(small.codePointAt(0) ?? 0);
    return (
      twin === undefined ||
      [...small].length !== 1 ||
      twin.letter !== entry.letter ||
      twin.accent !== entry.accent ||
      twin.form !== entry.form
    );
  });
}

function change_between(previous: Listed | undefined, entry: Listed): number {
  const is_plain = entry.accent === 0 && entry.form === 0;
  if (previous?.letter !== entry.letter) return is_plain ? CHANGES.letter : CHANGES.letter_variant;
  const is_equal = previous.accent === entry.accent && previous.form === entry.form;
  return is_equal ? CHANGES.equal : CHANGES.variant;
}

/** Letters as runs of the same code step and the same kind of change; like bytes lie together. */
function encoded_letters(listed: readonly Listed[]): Bytes[] {
  const [runs, steps, variants] = [new Bytes(), new Bytes(), new Bytes()];
  let run: { step: number; change: number; length: number } | undefined;
  let previous: Listed | undefined;
  const finish = (): void => {
    if (run === undefined) return;
    runs.number((run.length - 1) * CHANGE_COUNT + run.change);
    steps.step(run.step);
  };
  for (const entry of listed) {
    const step = entry.code - (previous?.code ?? 0);
    const change = change_between(previous, entry);
    if (run !== undefined && run.step === step && run.change === change) run.length += 1;
    else {
      finish();
      run = { step, change, length: 1 };
    }
    if (change === CHANGES.variant || change === CHANGES.letter_variant) {
      variants.number(entry.accent);
      variants.number(entry.form);
    }
    previous = entry;
  }
  finish();
  return [runs, steps, variants];
}

function encoded_several(lines: readonly string[]): Bytes {
  const bytes = new Bytes();
  let previous_code = 0;
  let previous_letter = 0;
  for (const line of lines) {
    const [variant, rest] = labelled(line);
    const [character, letters] = rest.split("=");
    if (character === undefined || letters === undefined) throw new Error(`not a reading: ${line}`);
    const code = Number.parseInt(character, 16);
    const read = codes_of(letters);
    bytes.step(code - previous_code);
    bytes.number(variant.accent);
    bytes.number(variant.form);
    bytes.number(read.length);
    for (const letter of read) {
      bytes.step(letter - previous_letter);
      previous_letter = letter;
    }
    previous_code = code;
  }
  return bytes;
}

/** Codes with a weight each, by code. */
function encoded_weights(weighted: readonly (readonly [code: number, weight: number])[]): Bytes {
  const bytes = new Bytes();
  let previous: readonly [number, number] = [0, 0];
  for (const entry of weighted.toSorted(([left], [right]) => left - right)) {
    bytes.step(entry[0] - previous[0]);
    bytes.step(entry[1] - previous[1]);
    previous = entry;
  }
  return bytes;
}

function weighted_marks(lines: readonly string[]): [number, number][] {
  return lines.flatMap((line) => {
    const [weight, codes = ""] = line.split(":");
    return codes_of(codes).map((code): [number, number] => [code, Number(weight)]);
  });
}

function ascii_weights(listed: readonly Listed[]): number[] {
  const weights = Array.from({ length: ASCII_COUNT }, () => 0);
  let weight = FIRST_ASCII_WEIGHT - ASCII_WEIGHT_STEP;
  let letter = 0;
  for (const entry of listed) {
    if (entry.code >= ASCII_COUNT) continue;
    if (entry.accent !== 0 || entry.form !== 0)
      throw new Error(`ASCII ${entry.code} is not a plain letter`);
    if (entry.letter !== letter) weight += ASCII_WEIGHT_STEP;
    letter = entry.letter;
    weights[entry.code] = weight;
  }
  return weights;
}

/** The characters that count last, with their ranks from 1. */
function ranked_last(lines: readonly string[]): [number, number][] {
  return lines.flatMap((line, index) =>
    codes_of(line).map((code): [number, number] => [code, index + 1]),
  );
}

function ascii_last_ranks(last: readonly (readonly [code: number, rank: number])[]): number[] {
  const ranks = Array.from({ length: ASCII_COUNT }, () => 0);
  for (const [code, rank] of last) if (code < ASCII_COUNT) ranks[code] = rank;
  return ranks;
}

function table(sections: ReadonlyMap<string, string[]>, listed: readonly Listed[]): Uint8Array {
  const last = ranked_last(section(sections, "last"));
  const ignored = section(sections, "ignored").flatMap((line) =>
    codes_of(line).map((code): [number, number] => [code, 0]),
  );
  const streams = [
    ...encoded_letters(without_capitals(listed)),
    encoded_several(section(sections, "several")),
    encoded_weights(weighted_marks(section(sections, "marks"))),
    encoded_weights(last),
    encoded_weights(ignored),
  ];
  const whole = new Bytes();
  for (const stream of streams) {
    whole.number(stream.written.length);
    for (const byte of stream.written) whole.written.push(byte);
  }
  return Uint8Array.from(whole.written);
}

function ascii_rows(values: readonly number[]): string[] {
  const rows: string[] = [];
  for (let first = 0; first < ASCII_COUNT; first += 16) {
    rows.push(`    ${values.slice(first, first + 16).join(", ")},`);
  }
  return rows;
}

function ascii_module(weights: readonly number[], last_ranks: readonly number[]): string {
  return [
    "// Generated by scripts/text-order.ts from scripts/text-order/excel-order.txt.",
    "/// The first weight of each ASCII character; 0 for one that counts last.",
    "/// Letters between two of them share the odd weight between theirs.",
    "#[rustfmt::skip]",
    `pub(super) const ASCII_WEIGHTS: [u8; ${ASCII_COUNT}] = [`,
    ...ascii_rows(weights),
    "];",
    "/// The rank of each ASCII character that counts last; 0 for a letter.",
    "#[rustfmt::skip]",
    `pub(super) const ASCII_LAST_RANKS: [u8; ${ASCII_COUNT}] = [`,
    ...ascii_rows(last_ranks),
    "];",
    "/// The highest of [`ASCII_WEIGHTS`].",
    `pub(super) const LAST_ASCII_WEIGHT: u8 = ${Math.max(...weights)};`,
    "",
  ].join("\n");
}

if (import.meta.main) {
  const sections = sections_of(readFileSync(SOURCE_PATH, "utf8"));
  const listed = listed_letters(section(sections, "letters"));
  const ascii_source = ascii_module(
    ascii_weights(listed),
    ascii_last_ranks(ranked_last(section(sections, "last"))),
  );
  const outputs: [string, Uint8Array][] = [
    [TABLE_PATH, table(sections, listed)],
    [ASCII_PATH, new TextEncoder().encode(ascii_source)],
  ];
  for (const [path, content] of outputs) {
    if (!process.argv.includes("--check")) writeFileSync(path, content);
    else if (!readFileSync(path).equals(content)) {
      console.error(`Stale text order table: ${path}`);
      console.error("Run: bun scripts/text-order.ts");
      process.exit(1);
    }
  }
}
