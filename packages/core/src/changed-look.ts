import type { PaintedBorders, PaintedStyle } from "./types/painted-style.js";
import type { Style } from "./types/style.js";

type LookName = Exclude<keyof PaintedStyle, "border">;

const FONT = {
  name: "fontFamily",
  size: "fontSize",
  color: "color",
  bold: "bold",
  italic: "italic",
  underline: "underline",
  strikethrough: "strikethrough",
} as const;

const ALIGNMENT = {
  horizontal: "align",
  vertical: "verticalAlign",
  rotation: "textRotation",
  wrapText: "wrap",
  shrinkToFit: "shrinkToFit",
  indent: "indent",
} as const;

const FILL = ["backgroundColor", "patternStyle", "patternColor", "gradientFill"] as const;
const SIDES = ["top", "right", "bottom", "left"] as const;

/**
 * What a cell that looks like `before` looks like after `change`, for a preview of what
 * isn't in the document yet. `look` is how the engine paints `change` alone: what the
 * change turns off is missing there, and so it is taken away here.
 */
export function changedLook(before: PaintedStyle, change: Style, look: PaintedStyle): PaintedStyle {
  const { numberFormat: number_format, font = {}, fill, borders, alignment = {} } = change;
  const names: LookName[] = [
    ...(number_format === undefined ? [] : ["numberFormat" as const]),
    ...set_names(font, FONT),
    ...set_names(alignment, ALIGNMENT),
    ...(fill === undefined ? [] : FILL),
  ];
  const after = { ...before, ...Object.fromEntries(names.map((name) => [name, look[name]])) };
  if (borders === undefined) return after;

  const lines: PaintedBorders = { ...before.border };
  for (const side of SIDES) if (borders[side] !== undefined) lines[side] = look.border?.[side];
  if (borders.diagonal !== undefined) {
    // One line for both directions: a change can turn a direction without a new line.
    const { line, up = lines.diagonal?.up, down = lines.diagonal?.down } = borders.diagonal;
    const drawn = line === undefined ? lines.diagonal : look.border?.diagonal;
    lines.diagonal = drawn && { ...drawn, up, down };
  }
  return { ...after, border: lines };
}

function set_names<T extends object, Name extends LookName>(
  change: T,
  names: { readonly [K in keyof T]?: Name },
): Name[] {
  return Object.entries(names).flatMap(([property, name]) =>
    Reflect.get(change, property) === undefined ? [] : [name as Name],
  );
}
