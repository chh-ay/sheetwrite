import type { PatternStyle } from "./style.js";

/** Without one, text goes left, numbers right and `TRUE` in the middle. */
export type PaintedAlign =
  | "left"
  | "center"
  | "right"
  | "fill"
  | "justify"
  | "centerAcrossSelection"
  | "distributed";

/** Where the grid paints a cell's text from top to bottom. */
export type PaintedVerticalAlign = "top" | "middle" | "bottom" | "justify" | "distributed";

/**
 * A style as the painters read it. The engine makes it from a `Style`: colors are
 * `#rrggbb`, sizes are CSS pixels before zoom. Nothing turns it back into a style.
 */
export interface PaintedStyle {
  bold?: boolean;
  italic?: boolean;
  /** `true` is a single line. */
  underline?: boolean | "double" | "singleAccounting" | "doubleAccounting";
  strikethrough?: boolean;
  fontSize?: number;
  fontFamily?: string;
  color?: string;
  backgroundColor?: string;
  patternStyle?: PatternStyle;
  /** Without one it has the text's color. */
  patternColor?: string;
  gradientFill?: PaintedGradient;
  align?: PaintedAlign;
  verticalAlign: PaintedVerticalAlign;
  indent?: number;
  shrinkToFit?: boolean;
  wrap?: boolean;
  /** Degrees counterclockwise, or upright letters below each other. */
  textRotation?: number | "vertical";
  numberFormat?: string;
  border?: PaintedBorders;
}

/** A gradient with its colors as `#rrggbb`. */
export interface PaintedGradient {
  /** Without `path` it is linear, at `degree`. */
  type?: "path";
  degree?: number;
  left?: number;
  right?: number;
  top?: number;
  bottom?: number;
  stops: { position: number; color: string }[];
}

/** The lines that the grid paints for a cell. */
export interface PaintedBorders {
  top?: PaintedLine;
  right?: PaintedLine;
  bottom?: PaintedLine;
  left?: PaintedLine;
  diagonal?: PaintedLine & { up?: boolean; down?: boolean };
}

/** One painted line. */
export interface PaintedLine {
  /** Without one it has the text's color. */
  color?: string;
  width: number;
  style: "solid" | "dashed" | "dotted";
}
