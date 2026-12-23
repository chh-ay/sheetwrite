// What a cell style may hold, for snapshots, edits and columns.

import {
  isCellAlign,
  isCellFontFamily,
  isCellIndent,
  isCellNumberFormat,
  isCellPatternStyle,
  isCellTextRotation,
  isCellUnderline,
  isCellVerticalAlign,
  MAX_CELL_INDENT,
  MAX_FONT_FAMILY_LENGTH,
  MAX_GRADIENT_STOPS,
  MAX_NUMBER_FORMAT_LENGTH,
  MAX_TEXT_ROTATION,
  sanitizeGradientFill,
} from "./cell-style-fields.js";
import { errorMessage, type SheetwriteErrorMessage } from "./error-text.js";
import { SheetwriteError } from "./errors.js";
import { isPlainRecord, ownValue, type PlainRecord } from "./plain-data.js";
import type { Column } from "./types/cell.js";
import {
  checkFields,
  checkValue,
  type DocumentValidationError,
  type FieldReader,
  fieldRules,
  finiteNumber,
  invalid,
  recordAt,
} from "./validation-schema.js";

// Every cell operation checks a style, so these fields are read inline, not through `checkFields`.
const STYLE_FLAGS = ["bold", "italic", "strikethrough", "wrap", "shrinkToFit", "ignoresColumn"];
const STYLE_COLORS = ["color", "backgroundColor", "patternColor"];
const DIAGONAL_BORDER_FIELDS = fieldRules({
  up: "boolean?",
  down: "boolean?",
});
const BORDER_COLOR_FIELDS = fieldRules({ color: "string?" });

function validate_cell_border(
  value: unknown,
  path: string,
  errors: DocumentValidationError[],
  read: FieldReader,
  diagonal = false,
): void {
  const border = recordAt(value, path, errors);
  if (!border) return;
  checkFields(border, path, errors, BORDER_COLOR_FIELDS, read);
  const width = read(border, "width");
  if (width !== undefined && (!finiteNumber(width) || width < 0)) {
    invalid(errors, `${path}.width`, "Border width must be finite and non-negative");
  }
  const style = read(border, "style");
  if (style !== undefined && !["solid", "dashed", "dotted"].includes(String(style))) {
    invalid(errors, `${path}.style`, "Border style is invalid");
  }
  if (diagonal) checkFields(border, path, errors, DIAGONAL_BORDER_FIELDS, read);
}

const NUMBER_FORMAT_PLACE =
  "A column's number format is its numberFormat, not a field of its cellStyle";

const NO_COLUMN_TYPE =
  "A column has no type. Its numberFormat decides how typing is read (`@` keeps text), and columnTypes of the data which texts are numbers or dates";

/** Checks how `column`, a whole column or the changed fields of one, shows and reads its cells. */
export function validateColumnFormat(
  column: PlainRecord,
  path: string,
  errors: DocumentValidationError[],
): void {
  if (ownValue(column, "type") !== undefined) invalid(errors, `${path}.type`, NO_COLUMN_TYPE);

  const header_style = ownValue(column, "headerStyle");
  if (header_style !== undefined) validateCellStyle(header_style, `${path}.headerStyle`, errors);

  const cell_style = ownValue(column, "cellStyle");
  if (cell_style === undefined) return;

  validateCellStyle(cell_style, `${path}.cellStyle`, errors);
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

export function validateCellStyle(
  value: unknown,
  path: string,
  errors: DocumentValidationError[],
  read: FieldReader = ownValue,
): void {
  const style = recordAt(value, path, errors);
  if (!style) return;
  for (const key of STYLE_FLAGS) {
    const flag = read(style, key);
    if (flag !== undefined && typeof flag !== "boolean") {
      checkValue(flag, path, errors, key, "boolean?");
    }
  }

  const underline = read(style, "underline");
  if (underline !== undefined && !isCellUnderline(underline)) {
    invalid(
      errors,
      `${path}.underline`,
      "underline must be a boolean, double, singleAccounting, or doubleAccounting",
    );
  }

  for (const key of STYLE_COLORS) {
    const color = read(style, key);
    if (color !== undefined && typeof color !== "string") {
      checkValue(color, path, errors, key, "string?");
    }
  }

  const pattern_style = read(style, "patternStyle");
  if (pattern_style !== undefined && !isCellPatternStyle(pattern_style)) {
    invalid(errors, `${path}.patternStyle`, "patternStyle must be one of Excel's pattern styles");
  }

  const gradient_fill = read(style, "gradientFill");
  if (gradient_fill !== undefined && !sanitizeGradientFill(gradient_fill)) {
    invalid(
      errors,
      `${path}.gradientFill`,
      `gradientFill must have 1-${MAX_GRADIENT_STOPS} #RRGGBB stops at positions from 0 to 1`,
    );
  }

  const font_size = read(style, "fontSize");
  if (font_size !== undefined && (!finiteNumber(font_size) || font_size < 0)) {
    invalid(errors, `${path}.fontSize`, "fontSize must be finite and non-negative");
  }

  const align = read(style, "align");
  if (align !== undefined && !isCellAlign(align)) {
    invalid(
      errors,
      `${path}.align`,
      "align must be left, center, right, fill, justify, centerAcrossSelection, or distributed",
    );
  }

  const vertical_align = read(style, "verticalAlign");
  if (vertical_align !== undefined && !isCellVerticalAlign(vertical_align)) {
    invalid(
      errors,
      `${path}.verticalAlign`,
      "verticalAlign must be top, middle, bottom, justify, or distributed",
    );
  }

  const indent = read(style, "indent");
  if (indent !== undefined && !isCellIndent(indent)) {
    invalid(errors, `${path}.indent`, `indent must be an integer from 0 to ${MAX_CELL_INDENT}`);
  }

  const text_rotation = read(style, "textRotation");
  if (text_rotation !== undefined && !isCellTextRotation(text_rotation)) {
    invalid(
      errors,
      `${path}.textRotation`,
      `textRotation must be an integer from -${MAX_TEXT_ROTATION} to ${MAX_TEXT_ROTATION}, or vertical`,
    );
  }

  const font_family = read(style, "fontFamily");
  if (
    font_family !== undefined &&
    (typeof font_family !== "string" || !isCellFontFamily(font_family))
  ) {
    invalid(
      errors,
      `${path}.fontFamily`,
      `fontFamily must be 1-${MAX_FONT_FAMILY_LENGTH} letters, digits, spaces, ".", "_" or "-"`,
    );
  }

  const number_format = read(style, "numberFormat");
  if (
    number_format !== undefined &&
    (typeof number_format !== "string" || !isCellNumberFormat(number_format))
  ) {
    invalid(
      errors,
      `${path}.numberFormat`,
      `numberFormat must be 1-${MAX_NUMBER_FORMAT_LENGTH} characters without control characters`,
    );
  }

  const borders = read(style, "border");
  if (borders !== undefined) {
    const border_record = recordAt(borders, `${path}.border`, errors);
    if (border_record) {
      for (const side of ["all", "top", "right", "bottom", "left", "diagonal"]) {
        const border = read(border_record, side);
        if (border !== undefined) {
          validate_cell_border(border, `${path}.border.${side}`, errors, read, side === "diagonal");
        }
      }
    }
  }
}
