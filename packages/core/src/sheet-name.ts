import { sheetNameKey } from "./name-key.js";
import type { SheetNameIssueCode, SheetNameValidationResult } from "./types/document.js";

/** Excel reserves History, in any case, for its change-tracking sheet. */
const RESERVED_KEY = sheetNameKey("History");

const NAME_UNITS_MAX = 31;

function is_forbidden_character(character: string): boolean {
  return character <= "\u001f" || "\\/*?:[]".includes(character);
}

/**
 * Check a worksheet name against Excel's rules and return it in its standard form.
 *
 * @param name - The proposed sheet name.
 * @param existingNames - Names already in use; a match, ignoring case, is a duplicate.
 */
export function validateSheetName(
  name: string,
  existingNames: readonly string[] = [],
): SheetNameValidationResult {
  const normalized = name.normalize("NFC");
  const key = sheetNameKey(normalized);
  let code: SheetNameIssueCode | null = null;
  if (normalized.trim().length === 0) code = "blank";
  else if (normalized.length > NAME_UNITS_MAX) code = "too-long";
  else if (normalized.startsWith("'") || normalized.endsWith("'")) code = "edge-apostrophe";
  else if (Array.from(normalized).some(is_forbidden_character)) code = "forbidden-character";
  else if (existingNames.some((existing) => sheetNameKey(existing) === key)) code = "duplicate";
  else if (key === RESERVED_KEY) code = "reserved";
  return code === null
    ? { ok: true, name: normalized, key }
    : { ok: false, code, name: normalized, key };
}

/** A sheet's name for a file: its own without the ending, cut to Excel's rules; `undefined` when none is left. */
export function sheetNameOfFile(file_name: string): string | undefined {
  let name = "";
  for (const character of file_name.replace(/\.[^.]*$/, "")) {
    if (name.length + character.length > NAME_UNITS_MAX) break;
    name += is_forbidden_character(character) ? " " : character;
  }

  const result = validateSheetName(name.replace(/^[\s']+|[\s']+$/g, ""));
  return result.ok ? result.name : undefined;
}

/**
 * Whether a document operation may give a sheet the validated name. Only a
 * user's rename refuses History, as Excel does (`Grid.renameSheet` checks
 * it): added and copied sheets, undo, version restore, remote operations and
 * files from other programs keep the name.
 */
export function operationAcceptsSheetName(result: SheetNameValidationResult): boolean {
  return result.ok || result.code === "reserved";
}

export type { SheetNameIssueCode, SheetNameValidationResult } from "./types/document.js";
