// `crates/base/src/name_key.rs` has the same two rules for the engine and the XLSX files.

/**
 * The same for all spellings that Excel takes for one sheet: only the letter case is ignored.
 *
 * @param name - A sheet name.
 */
export function sheetNameKey(name: string): string {
  return name.toLowerCase().replaceAll("ς", "σ").replaceAll("ϵ", "ε");
}

/**
 * The same for all spellings that Excel takes for one table, column or defined name. Letters
 * written in two ways are one here, such as `ß` and `ss`.
 *
 * @param name - A table, column or defined name.
 */
export function formulaNameKey(name: string): string {
  return sheetNameKey(name)
    .normalize("NFC")
    .replaceAll("ß", "ss")
    .replace(/[ﬀ-ﬆ]/g, (ligature) => ligature.normalize("NFKC"));
}

/**
 * Excel's order of defined names: A to Z, ignoring letter case and accents.
 * Name Manager lists names in it, and the name box shows the first of the
 * names that refer to the selection.
 */
export const NAME_ORDER = new Intl.Collator(undefined, { sensitivity: "base" });
