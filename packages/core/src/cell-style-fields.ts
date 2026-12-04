import { dataProperties } from "./plain-data.js";
import type { CellAlign, CellBorder, CellStyle, CellVerticalAlign } from "./types/cell.js";

/** Style of a cell without one: shared and never mutated, so hot paths allocate no `{}` per cell. */
export const EMPTY_STYLE: CellStyle = {};

/** Longest font family name a cell style may carry. */
export const MAX_FONT_FAMILY_LENGTH = 128;

/** Excel's limit for one number-format code. */
export const MAX_NUMBER_FORMAT_LENGTH = 255;

// A family name is spliced into a canvas/CSS font string, so it may only hold
// characters that cannot close the family token or start another one: no
// quotes, commas, semicolons, slashes or control characters.
const FONT_FAMILY_RE = /^[\p{L}\p{N}](?:[\p{L}\p{N} ._-]*[\p{L}\p{N}._-])?$/u;

/**
 * Whether `value` is a valid cell `fontFamily`. A valid name has 1-128
 * letters, digits, spaces, `.`, `_` or `-`, starts with a letter or digit and
 * does not end in a space. The same rule guards snapshots, hyperlinks,
 * clipboard and XLSX import.
 *
 * @param value - A font family name, such as `Courier New`.
 * @returns `true` when a cell style may use it.
 */
export function isCellFontFamily(value: string): boolean {
  return value.length <= MAX_FONT_FAMILY_LENGTH && FONT_FAMILY_RE.test(value);
}

export function isCellAlign(value: unknown): value is CellAlign {
  return (
    value === "left" ||
    value === "center" ||
    value === "right" ||
    value === "fill" ||
    value === "justify" ||
    value === "centerAcrossSelection" ||
    value === "distributed"
  );
}

export function isCellVerticalAlign(value: unknown): value is CellVerticalAlign {
  return (
    value === "top" ||
    value === "middle" ||
    value === "bottom" ||
    value === "justify" ||
    value === "distributed"
  );
}

/** Excel's largest Format Cells › Alignment › Indent level. */
export const MAX_CELL_INDENT = 250;

export function isCellIndent(value: unknown): value is number {
  return (
    typeof value === "number" && Number.isInteger(value) && value >= 0 && value <= MAX_CELL_INDENT
  );
}

/** Excel's steepest text angle, in degrees either way. */
export const MAX_TEXT_ROTATION = 90;

/** Whether `value` is a cell `textRotation`: whole degrees from -90 to 90, or `"vertical"`. */
export function isCellTextRotation(value: unknown): value is CellStyle["textRotation"] {
  return (
    value === "vertical" ||
    (typeof value === "number" && Number.isInteger(value) && Math.abs(value) <= MAX_TEXT_ROTATION)
  );
}

export function isCellNumberFormat(value: string): boolean {
  if (value.length === 0 || value.length > MAX_NUMBER_FORMAT_LENGTH) return false;
  for (let index = 0; index < value.length; index += 1) {
    const code = value.charCodeAt(index);
    if (code <= 0x1f || code === 0x7f) return false;
  }
  return true;
}

const PIXELS_PER_POINT = 96 / 72;
/**
 * Smallest and largest cell font size, in CSS pixels: Excel accepts 1 to 409
 * points (https://support.microsoft.com/en-us/office/change-the-font-size-931e064e-f99f-4ba4-a1bf-8047a35552be).
 */
export const MIN_CELL_FONT_SIZE = PIXELS_PER_POINT;
export const MAX_CELL_FONT_SIZE = 409 * PIXELS_PER_POINT;
/** Widest border a cell style may draw, in CSS pixels. */
const MAX_BORDER_WIDTH = 64;
const HEX_COLOR = /^#[0-9a-f]{6}$/iu;
const BOOLEAN_STYLE_KEYS = [
  "bold",
  "italic",
  "underline",
  "strikethrough",
  "wrap",
  "shrinkToFit",
] as const;
const BORDER_SIDE_KEYS = ["all", "top", "right", "bottom", "left"] as const;
const STYLE_KEYS = new Set<string>([
  ...BOOLEAN_STYLE_KEYS,
  "fontSize",
  "fontFamily",
  "numberFormat",
  "color",
  "backgroundColor",
  "align",
  "verticalAlign",
  "indent",
  "textRotation",
  "border",
]);
const BORDER_SIDES = new Set<string>(BORDER_SIDE_KEYS);
const BORDER_KEYS = new Set(["color", "width", "style"]);

/** Absent, a valid `#rrggbb` color, or null for anything else. */
function sanitize_color(value: unknown): string | undefined | null {
  if (value === undefined) return undefined;

  return typeof value === "string" && HEX_COLOR.test(value) ? value : null;
}

function sanitize_border(value: unknown): CellBorder | null {
  const border = dataProperties(value, BORDER_KEYS);
  if (!border) return null;

  const color = sanitize_color(border.color);
  if (color === null) return null;

  const { width, style } = border;
  if (
    width !== undefined &&
    (typeof width !== "number" || !Number.isFinite(width) || width < 0 || width > MAX_BORDER_WIDTH)
  ) {
    return null;
  }

  if (style !== undefined && style !== "solid" && style !== "dashed" && style !== "dotted") {
    return null;
  }

  return {
    ...(color !== undefined ? { color } : {}),
    ...(width !== undefined ? { width } : {}),
    ...(style !== undefined ? { style } : {}),
  };
}

function sanitize_borders(value: unknown): CellStyle["border"] | null {
  const borders = dataProperties(value, BORDER_SIDES);
  if (!borders) return null;

  const result: NonNullable<CellStyle["border"]> = {};
  for (const side of BORDER_SIDE_KEYS) {
    if (borders[side] === undefined) continue;

    const border = sanitize_border(borders[side]);
    if (!border) return null;
    result[side] = border;
  }
  return result;
}

function is_cell_font_size(value: unknown): value is number {
  return (
    typeof value === "number" &&
    Number.isFinite(value) &&
    value >= MIN_CELL_FONT_SIZE &&
    value <= MAX_CELL_FONT_SIZE
  );
}

/**
 * A safe copy of an untrusted cell style, or null when it is invalid. The copy
 * is plain and bounded; the result is null when `value` is not a plain object
 * of known style fields or any field breaks its rule. The same rule guards
 * hyperlinks, table styles and pasted cells.
 *
 * @param value - A style from outside your code, such as parsed JSON.
 * @returns A new style with only the known fields, or `null` when any field is invalid.
 */
export function sanitizeCellStyle(value: unknown): CellStyle | null {
  const style = dataProperties(value, STYLE_KEYS);
  if (!style) return null;

  const result: CellStyle = {};
  for (const key of BOOLEAN_STYLE_KEYS) {
    const flag = style[key];
    if (flag === undefined) continue;
    if (typeof flag !== "boolean") return null;
    result[key] = flag;
  }

  const {
    fontSize: font_size,
    fontFamily: font_family,
    numberFormat: number_format,
    align,
    verticalAlign: vertical_align,
    indent,
    textRotation: text_rotation,
    border,
  } = style;
  if (font_size !== undefined) {
    if (!is_cell_font_size(font_size)) return null;
    result.fontSize = font_size;
  }

  if (font_family !== undefined) {
    if (typeof font_family !== "string" || !isCellFontFamily(font_family)) return null;
    result.fontFamily = font_family;
  }

  if (number_format !== undefined) {
    if (typeof number_format !== "string" || !isCellNumberFormat(number_format)) return null;
    result.numberFormat = number_format;
  }

  const color = sanitize_color(style.color);
  const background_color = sanitize_color(style.backgroundColor);
  if (color === null || background_color === null) return null;
  if (color !== undefined) result.color = color;
  if (background_color !== undefined) result.backgroundColor = background_color;

  if (align !== undefined) {
    if (!isCellAlign(align)) return null;
    result.align = align;
  }

  if (vertical_align !== undefined) {
    if (!isCellVerticalAlign(vertical_align)) return null;
    result.verticalAlign = vertical_align;
  }

  if (indent !== undefined) {
    if (!isCellIndent(indent)) return null;
    result.indent = indent;
  }

  if (text_rotation !== undefined) {
    if (!isCellTextRotation(text_rotation)) return null;
    result.textRotation = text_rotation;
  }

  if (border !== undefined) {
    const borders = sanitize_borders(border);
    if (!borders) return null;
    result.border = borders;
  }
  return result;
}
