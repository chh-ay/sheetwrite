// `crates/base/src/name_key.rs` has the same two rules for the engine and the XLSX files.

/**
 * The same for all spellings that Excel takes for one sheet: only the letter case is ignored.
 *
 * @param name - A sheet name.
 */
export function sheetNameKey(name: string): string {
  return name.toLowerCase().replaceAll("ς", "σ").replaceAll("ϵ", "ε");
}

const LETTERS_OF: Readonly<Record<string, string>> = {
  ß: "ss",
  æ: "ae",
  œ: "oe",
  ĳ: "ij",
  þ: "th",
  ǆ: "dž",
  ǉ: "lj",
  ǌ: "nj",
  ǳ: "dz",
};

/**
 * The same for all spellings that Excel takes for one table, column or defined name. Letters
 * written in two ways are one here, such as `ß` and `ss`. The parts of a Hangul syllable are not
 * the syllable, and `ﬅ` is not `st`.
 *
 * @param name - A table, column or defined name.
 */
export function formulaNameKey(name: string): string {
  return sheetNameKey(name)
    .replace(/[^\u1100-\u11ff]+/g, (letters) => letters.normalize("NFC"))
    .replace(/[ßæœĳþǆǉǌǳ]/g, (letter) => LETTERS_OF[letter] ?? letter)
    .replace(/[ﬀ-ﬄﬆ]/g, (ligature) => ligature.normalize("NFKC"));
}

/**
 * Excel's order of defined names: A to Z, ignoring letter case and accents.
 * Name Manager lists names in it, and the name box shows the first of the
 * names that refer to the selection.
 */
export const NAME_ORDER = new Intl.Collator(undefined, { sensitivity: "base" });
