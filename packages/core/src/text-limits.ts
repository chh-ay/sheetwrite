/**
 * The limits that the engine sets for names, ids and texts, each with what is wrong
 * with a text that breaks it; null for one that the engine takes. The checks of
 * `crates/document` are the same: `ids.rs`, `short_text.rs`, `sheet_name.rs` and
 * `note.rs`.
 */
import { validateSheetName } from "./sheet-name.js";

const NAME_LENGTH_MAX = 255;
const NOTE_LENGTH_MAX = 32_767;

export type TextFault = (text: string) => string | null;

/** A label or a permission. */
export const shortTextFault: TextFault = (text) =>
  text.length <= NAME_LENGTH_MAX && !/\p{Cc}/u.test(text)
    ? null
    : `Must be one line of at most ${NAME_LENGTH_MAX} characters`;

export const idFault: TextFault = (text) =>
  text === text.trim() ? shortTextFault(text) : "Must not start or end with a space";

export const noteFault: TextFault = (text) => {
  if (text.length > NOTE_LENGTH_MAX) return "Must have at most 32,767 characters";

  return text.isWellFormed() ? null : "Must not hold half of a character";
};

const NAME_FAULTS: Readonly<Record<string, string>> = {
  blank: "Must not be blank",
  "too-long": "Must have at most 31 characters",
  "edge-apostrophe": "Must not start or end with an apostrophe",
  "forbidden-character": "Must not contain \\ / ? * : [ ] or a line break",
};

/** A saved workbook may have the name History, which only Excel's own dialog refuses. */
export const sheetNameFault: TextFault = (name) => {
  const checked = validateSheetName(name);

  return checked.ok ? null : (NAME_FAULTS[checked.code] ?? null);
};
