import { afterAll, beforeAll, describe, expect, it } from "bun:test";

import type { FindScanOptions } from "../src/find-formatted-texts.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { scanCells } from "../src/scan-cells.js";
import { storeEngine } from "../src/store/engine-registry.js";
import type { CellScalar } from "../src/types/cell.js";
import type { DocumentOp } from "../src/types/document.js";
import { makeWorkbook } from "./fixtures.js";

const SHEET = "s1";
const ROWS = 60;
const QUERIES = 4_000;

/**
 * Letters whose case or accents differ between simple comparisons, and Excel's
 * wildcards. No emoji: the engine's `?` stands for half of one.
 */
const LETTERS = [
  ..."aAbBeEiIsSzZ01 .,-#*?~",
  ..."éÉèöÖüÜñÑçÇåÅøØ",
  ..."ßẞıİſKÅµμΣσςΩω",
  ..."日本語한글",
  "e\u0301",
  "E\u0301",
  "ﬁ",
  "\u00A0",
  "\n",
];
const FORMATS = [
  "0.00",
  "0%",
  "#,##0",
  "yyyy-mm-dd",
  "m/d/yyyy",
  "$#,##0.00",
  '"é"0',
  "[$-407]mmmm",
];
/** JavaScript writes some of these with an exponent and the engine without. */
const EXTREME_NUMBERS = [1e21, -1.5e21, 1e23, 1e300, 1e-6, 1.5e-7, -2.25e-10, 1e20, 0];
const FORMULAS = ['="É"&"a"', "=1+2", "=1/0", "=A1", '="*"&"?"', "=NOT(TRUE)"];

/** The same sequence of numbers from 0 to below 1 in every run. */
function sequence(seed: number): () => number {
  let state = seed;
  return () => {
    state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
    return state / 2 ** 32;
  };
}

const next = sequence(20_261_223);
const pick = <T>(items: readonly T[]): T => items[Math.floor(next() * items.length)]!;
const text = (longest: number): string =>
  Array.from({ length: 1 + Math.floor(next() * longest) }, () => pick(LETTERS)).join("");

function random_value(): CellScalar {
  const kind = next();
  if (kind < 0.6) return text(8);
  if (kind < 0.7) return next() < 0.5;
  if (kind < 0.8) return 1 - Math.ceil(next() * 50);
  if (kind < 0.87) return pick(EXTREME_NUMBERS);
  return Math.round(next() * 5_000_000) / 100;
}

describe("the search in JavaScript", () => {
  let store: SheetwriteStore;
  const texts: string[] = [];

  beforeAll(async () => {
    await initSheetwrite();
    store = new SheetwriteStore(makeWorkbook(ROWS));
    const patches: DocumentOp[] = [];

    for (let row = 0; row < ROWS; row++) {
      for (let col = 0; col < 3; col++) {
        const addr = { sheet: SHEET, row, col };
        const style = next() < 0.5 ? { style: { numberFormat: pick(FORMATS) } } : {};
        if (next() < 0.1) {
          const src = pick(FORMULAS);
          texts.push(src);
          patches.push({ op: "set", addr, value: { kind: "formula", src }, ...style });
          continue;
        }

        const value = random_value();
        const shown = EXTREME_NUMBERS.includes(Number(value)) ? {} : style;
        texts.push(String(value));
        patches.push({ op: "set", addr, value: { kind: "literal", value }, ...shown });
      }
    }

    expect(store.applyTransaction({ patches }).status).toBe("applied");
  });

  afterAll(() => store.dispose());

  /** A part of some cell's text, often in other case or with a wildcard, or random letters. */
  function random_query(): string {
    if (next() < 0.25) return text(3);

    const letters = [...pick(texts)];
    const start = Math.floor(next() * letters.length);
    let query = letters.slice(start, start + 1 + Math.floor(next() * 5)).join("");
    if (next() < 0.3) query = query.toUpperCase();
    else if (next() < 0.3) query = query.toLowerCase();
    if (next() < 0.2) query = `${query}*`;
    if (next() < 0.2) query = `?${query}`;
    if (next() < 0.1) query = query.replace("*", "~*");
    return query;
  }

  it("finds the same cells as the engine, with accents, wildcards, case and whole cells", () => {
    const engine = storeEngine(store)!;
    const sheet = store.getWorkbook().sheets[0]!;
    const differences: unknown[] = [];
    let found = 0;

    for (let i = 0; i < QUERIES; i++) {
      const query = random_query();
      const opts: FindScanOptions = {
        matchCase: next() < 0.4,
        wholeCell: next() < 0.3,
        lookIn: next() < 0.5 ? "values" : "formulas",
        ...(next() < 0.2 ? { columns: pick([[2, 0], [1], [2, 1, 2]]) } : {}),
      };
      expect(engine.findTextsFormats(SHEET, opts.lookIn!)).toBe(true);

      const expected = [...engine.searchCellsFlat(SHEET, query, opts)];
      const actual = [...scanCells(store, sheet, query, opts, true)];
      if (actual.join() !== expected.join()) differences.push({ query, opts, expected, actual });
      found += expected.length;
    }

    expect(differences.slice(0, 5)).toEqual([]);
    // The queries must hit cells for the comparison to mean anything.
    expect(found).toBeGreaterThan(QUERIES);
  });
});
