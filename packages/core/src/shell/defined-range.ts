import { parseRangeText } from "../panels/range-text.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { Workbook } from "../types/document.js";

export type NamedRangeDefinition = NonNullable<Workbook["namedRanges"]>[number];

/**
 * The one range `definition` refers to, where a formula without a sheet is on
 * `defaultSheet`; null for a name that holds any other formula, such as a
 * constant.
 */
export function definedRange(
  definition: NamedRangeDefinition,
  sheets: Workbook["sheets"],
  defaultSheet: SheetId,
): Range | null {
  if (definition.range !== undefined) return definition.range;

  const parsed = parseRangeText(definition.formula.slice(1), sheets, defaultSheet);
  return "range" in parsed ? parsed.range : null;
}
