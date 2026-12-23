// What a style may hold, for snapshots, edits and columns. The rules are the engine's.

import { availableEngine } from "./engine.js";
import { errorMessage, type SheetwriteErrorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { isPlainRecord, ownValue, type PlainRecord } from "./plain-data.js";
import type { Column } from "./types/cell.js";
import type { Style } from "./types/style.js";
import { type DocumentValidationError, invalid, recordAt } from "./validation-schema.js";

const NUMBER_FORMAT_PLACE =
  "A column's number format is its numberFormat, not a field of its cellStyle";

const NO_COLUMN_TYPE =
  "A column has no type. Its numberFormat decides how typing is read (`@` keeps text), and columnTypes of the data which texts are numbers or dates";

/** Texts of styles that the engine accepted: a document repeats a few styles very often. */
const accepted = new Set<string>();
const ACCEPTED_MAX = 4_096;

/** What is wrong with `style`: the path of its property in the first line, then the words. */
function style_problem(style: PlainRecord): string | undefined {
  const text = JSON.stringify(style);
  if (accepted.has(text)) return undefined;

  const problem = availableEngine().styleProblem(text);
  if (problem === undefined) {
    if (accepted.size >= ACCEPTED_MAX) accepted.clear();
    accepted.add(text);
  }
  return problem;
}

/** Whether `value`, which has to be plain data already, is a style. */
export function isStyle(value: unknown): value is Style {
  return isPlainRecord(value) && style_problem(value) === undefined;
}

/** Adds what is wrong with `value` as a style. It has to be plain data already. */
export function validateStyle(
  value: unknown,
  path: string,
  errors: DocumentValidationError[],
): void {
  const style = recordAt(value, path, errors);
  if (!style) return;

  const problem = style_problem(style);
  if (problem === undefined) return;

  const line_end = problem.indexOf("\n");
  const property = problem.slice(0, line_end);
  invalid(errors, property === "" ? path : `${path}.${property}`, problem.slice(line_end + 1));
}

/** Checks how `column`, a whole column or the changed fields of one, shows and reads its cells. */
export function validateColumnFormat(
  column: PlainRecord,
  path: string,
  errors: DocumentValidationError[],
): void {
  if (ownValue(column, "type") !== undefined) invalid(errors, `${path}.type`, NO_COLUMN_TYPE);

  const header_style = ownValue(column, "headerStyle");
  if (header_style !== undefined) validateStyle(header_style, `${path}.headerStyle`, errors);

  const cell_style = ownValue(column, "cellStyle");
  if (cell_style === undefined) return;

  validateStyle(cell_style, `${path}.cellStyle`, errors);
  if (isPlainRecord(cell_style) && ownValue(cell_style, "numberFormat") !== undefined) {
    invalid(errors, `${path}.cellStyle.numberFormat`, NUMBER_FORMAT_PLACE);
  }
}

function refuse_column(message: SheetwriteErrorMessage, { key }: Column): never {
  throw new SheetwriteError("invalid-argument", "snapshot-allocate", message, {
    context: { column: key },
  });
}

/**
 * Refuses the workbook of an app in plain JavaScript that has a number format in a column's
 * `cellStyle`, or a `type`, as up to 0.8: no cell would follow it.
 */
export function assertColumnFormats(columns: readonly Column[]): void {
  for (const column of columns) {
    if (column.cellStyle?.numberFormat !== undefined) {
      refuse_column(
        errorMessage("column-number-format-place", `${NUMBER_FORMAT_PLACE} ("${column.key}")`),
        column,
      );
    }
    if ("type" in column && column.type !== undefined) {
      refuse_column(errorMessage("column-type", `${NO_COLUMN_TYPE} ("${column.key}")`), column);
    }
  }
}
