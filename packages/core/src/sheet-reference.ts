// How formula text names a sheet, and the rewrite that follows a sheet to a
// new name. The engine rewrites the formulas it holds (cells and defined
// names) itself; this serves formulas the document keeps as text.

import { formulaTokens } from "./formula-syntax.js";
import { sheetNameKey } from "./name-key.js";

/** A sheet name that a reference can write without quotes. */
const PLAIN_SHEET_NAME = /^[A-Za-z_][A-Za-z0-9_.]*$/u;

/** How a reference writes a sheet name: plain, or quoted with doubled apostrophes. */
export function referenceSheetName(name: string): string {
  return PLAIN_SHEET_NAME.test(name) ? name : `'${name.replaceAll("'", "''")}'`;
}

/**
 * Point the references of `text` that name sheet `from` at sheet `to`. A
 * 3-D reference such as `Sheet1:Sheet3!A1` names a span of sheets and stays.
 */
export function renameSheetReferences(text: string, from: string, to: string): string {
  const tokens = formulaTokens(text);
  const from_key = sheetNameKey(from);
  let out = "";
  let copied = 0;
  tokens.forEach(({ kind, from: start, to: end, text: written }, index) => {
    if ((kind !== "ident" && kind !== "quoted") || tokens[index + 1]?.kind !== "bang") return;
    // `Sheet1:Sheet3!`: the sheet before the colon has no `!` of its own.
    if (tokens[index - 1]?.kind === "colon" && tokens[index - 3]?.kind !== "bang") return;
    const name = kind === "quoted" ? written.slice(1, -1).replaceAll("''", "'") : written;
    if (sheetNameKey(name) === from_key) {
      out += text.slice(copied, start) + referenceSheetName(to);
      copied = end;
    }
  });
  return copied === 0 ? text : out + text.slice(copied);
}
