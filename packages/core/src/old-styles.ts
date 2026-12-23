// Cell formats as versions up to 0.8 saved them, in today's form. They were flat, sizes
// were in CSS pixels, and a cell's format lay over that of its column. Today a cell's
// format is whole.

import { ownValue } from "./plain-data.js";

type Fields = Record<string, unknown>;

/** What a cell of 0.8 showed without any format: its text was in the middle of the row. */
export const OLD_PLAIN_STYLE = { alignment: { vertical: "center" } };

const POINTS_PER_PIXEL = 72 / 96;
/** A longer font name isn't valid today, and Excel has none. */
const MAX_FONT_NAME_LENGTH = 31;
const SIDES = ["left", "right", "top", "bottom"] as const;

/** The fields that only an old format has. A `numberFormat` was a text. */
const OLD_FIELDS = [
  "bold",
  "italic",
  "underline",
  "strikethrough",
  "fontSize",
  "fontFamily",
  "color",
  "backgroundColor",
  "patternStyle",
  "patternColor",
  "gradientFill",
  "align",
  "verticalAlign",
  "indent",
  "shrinkToFit",
  "textRotation",
  "wrap",
  "border",
  "ignoresColumn",
];

function is_fields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isOldStyle(style: unknown): style is Fields {
  return (
    is_fields(style) &&
    (typeof ownValue(style, "numberFormat") === "string" ||
      OLD_FIELDS.some((field) => Object.hasOwn(style, field)))
  );
}

/** `fields` without those that have no value, or nothing when none has one. */
function given(fields: Fields): Fields | undefined {
  const entries = Object.entries(fields).filter(([, value]) => value !== undefined);
  return entries.length > 0 ? Object.fromEntries(entries) : undefined;
}

function font_of(style: Fields): Fields | undefined {
  const name = ownValue(style, "fontFamily");
  const size = ownValue(style, "fontSize");
  const underline = ownValue(style, "underline");

  return given({
    name: typeof name === "string" && name.length > MAX_FONT_NAME_LENGTH ? undefined : name,
    size: typeof size === "number" ? Math.round(size * POINTS_PER_PIXEL * 100) / 100 : size,
    color: ownValue(style, "color"),
    bold: ownValue(style, "bold"),
    italic: ownValue(style, "italic"),
    underline: underline === true ? "single" : underline === false ? "none" : underline,
    strikethrough: ownValue(style, "strikethrough"),
  });
}

function gradient_of(gradient: Fields): Fields {
  const at = (field: string) => ownValue(gradient, field) ?? 0;
  const shape =
    ownValue(gradient, "type") === "path"
      ? { from: { left: at("left"), right: at("right"), top: at("top"), bottom: at("bottom") } }
      : { angle: at("degree") };
  return { shape, stops: ownValue(gradient, "stops") };
}

/** A gradient hid the pattern and the color, and a pattern lay over the color. */
function fill_of(style: Fields): Fields | undefined {
  const gradient = ownValue(style, "gradientFill");
  if (is_fields(gradient)) return { gradient: gradient_of(gradient) };

  const color = ownValue(style, "backgroundColor");
  const pattern = ownValue(style, "patternStyle");
  if (pattern === undefined) return color === undefined ? undefined : { solid: color };

  const line_color = ownValue(style, "patternColor");
  return {
    pattern: given({ style: pattern, lineColor: line_color, backgroundColor: color }),
  };
}

function line_of(border: Fields): Fields {
  const width = ownValue(border, "width");
  const is_thick = typeof width === "number" && width >= 2;
  const dash = ownValue(border, "style") ?? "solid";
  const style =
    dash === "solid"
      ? is_thick
        ? "medium"
        : "thin"
      : dash === "dashed" && is_thick
        ? "mediumDashed"
        : dash;

  const color = ownValue(border, "color");
  return color === undefined ? { style } : { style, color };
}

/** Every side is in it, because an old `border` replaced all lines of the format under it. */
function borders_of(border: Fields): Fields {
  const all = ownValue(border, "all");
  const borders: Fields = {};
  for (const side of SIDES) {
    const line = ownValue(border, side) ?? all;
    borders[side] = is_fields(line) ? line_of(line) : { style: "none" };
  }

  const diagonal = ownValue(border, "diagonal");
  if (is_fields(diagonal)) {
    borders.diagonal = given({
      line: line_of(diagonal),
      up: ownValue(diagonal, "up"),
      down: ownValue(diagonal, "down"),
    });
  }
  return borders;
}

function alignment_of(style: Fields): Fields | undefined {
  const vertical = ownValue(style, "verticalAlign");
  const rotation = ownValue(style, "textRotation");

  return given({
    horizontal: ownValue(style, "align"),
    vertical: vertical === "middle" ? "center" : vertical,
    rotation:
      rotation === undefined
        ? undefined
        : rotation === "vertical"
          ? { stacked: true }
          : { degrees: rotation },
    wrapText: ownValue(style, "wrap"),
    shrinkToFit: ownValue(style, "shrinkToFit"),
    indent: ownValue(style, "indent"),
  });
}

/** What an old format sets, as a change: for a conditional format, or an edit of a range. */
export function changeOfOldStyle(style: unknown): unknown {
  if (!isOldStyle(style)) return style;

  const code = ownValue(style, "numberFormat");
  const border = ownValue(style, "border");
  return (
    given({
      numberFormat: typeof code === "string" && code !== "" ? { code } : undefined,
      font: font_of(style),
      fill: fill_of(style),
      borders: is_fields(border) ? borders_of(border) : border,
      alignment: alignment_of(style),
    }) ?? {}
  );
}

/** The whole format of a column. */
export function columnStyleOfOld(style: unknown): unknown {
  if (!isOldStyle(style)) return style;
  return changeOfOldStyle({ verticalAlign: "middle", ...style });
}

/** What a linked cell showed under every format. */
const LINK_LOOK = { color: "#0563c1", underline: true };

/**
 * The whole format of a cell in `column`, both as they were saved, or nothing for a cell
 * that shows its column's.
 */
export function cellStyleOfOld(style: unknown, column: unknown, is_linked = false): unknown {
  if (!is_fields(style)) return style;
  if (Object.keys(style).length === 0) return undefined;
  if (!isOldStyle(style)) return style;

  const { cellStyle: column_style, numberFormat: code } = is_fields(column) ? column : {};
  const under = ownValue(style, "ignoresColumn") === true ? undefined : column_style;
  return columnStyleOfOld({
    ...(is_linked ? LINK_LOOK : {}),
    ...(code === undefined ? {} : { numberFormat: code }),
    ...(is_fields(under) ? under : {}),
    ...style,
  });
}
