/**
 * How a cell looks, with Excel's properties and names. In a cell, what is left out is
 * off or has its default. In a change, what is left out stays as it is, so turning
 * bold off is `{ font: { bold: false } }`.
 */
export interface Style {
  numberFormat?: NumberFormat;
  font?: FontStyle;
  fill?: Fill;
  borders?: Borders;
  alignment?: Alignment;
  protection?: CellProtection;
}

/** A format code such as `0.00%`, or the number that Excel has for a built-in one. */
export type NumberFormat = { code: string } | { builtIn: number };

/**
 * `"#4472c4"`, or where the color comes from. A theme color follows the workbook's
 * theme. `tint` makes it lighter, up to 1, or darker, down to -1.
 */
export type Color =
  | string
  | { rgb: string; tint?: number }
  | { theme: ThemeColor; tint?: number }
  | { indexed: number; tint?: number }
  | { automatic: true };

/** The colors of the workbook's theme, by Excel's names. */
export type ThemeColor =
  | "background1"
  | "text1"
  | "background2"
  | "text2"
  | "accent1"
  | "accent2"
  | "accent3"
  | "accent4"
  | "accent5"
  | "accent6"
  | "hyperlink"
  | "followedHyperlink";

/** A cell's font, as on Excel's Font tab. */
export interface FontStyle {
  /** At most 31 characters. Without a name it is the workbook's font. */
  name?: string;
  /** In points, 1 to 409.55. */
  size?: number;
  color?: Color;
  bold?: boolean;
  italic?: boolean;
  /** The accounting kinds run the width of the cell. */
  underline?: "none" | "single" | "double" | "singleAccounting" | "doubleAccounting";
  strikethrough?: boolean;
  position?: "baseline" | "superscript" | "subscript";
  outline?: boolean;
  shadow?: boolean;
  condense?: boolean;
  extend?: boolean;
  /** The font of the theme that this one follows. */
  themeFont?: "none" | "headings" | "body";
  family?: "notApplicable" | "roman" | "swiss" | "modern" | "script" | "decorative";
  /** Windows' number for it, such as 161 for Greek. */
  characterSet?: number;
}

/** What is behind a cell's text: nothing, one color, a pattern or a gradient. */
export type Fill =
  | { none: true }
  | { solid: Color }
  | { pattern: PatternFill }
  | { gradient: Gradient };

/** One of Excel's patterns in `lineColor` over `backgroundColor`. */
export interface PatternFill {
  style?: PatternStyle;
  /** Black without one. */
  lineColor?: Color;
  backgroundColor?: Color;
}

/** Excel's Pattern Style. The grays go from 75% (`darkGray`) to 6.25% (`gray0625`). */
export type PatternStyle =
  | "darkGray"
  | "mediumGray"
  | "lightGray"
  | "gray125"
  | "gray0625"
  | "darkHorizontal"
  | "darkVertical"
  | "darkDown"
  | "darkUp"
  | "darkGrid"
  | "darkTrellis"
  | "lightHorizontal"
  | "lightVertical"
  | "lightDown"
  | "lightUp"
  | "lightGrid"
  | "lightTrellis";

/** Excel's Fill Effects: colors that run into each other. */
export interface Gradient {
  /**
   * Along a line at `angle` degrees, clockwise from left to right, or `from` an inner
   * rectangle out to the edges.
   */
  shape: { angle: number } | { from: InnerRectangle };
  /** 1 to 256. */
  stops: GradientStop[];
}

/** Its edges, as fractions of the cell from its left and top edge. */
export interface InnerRectangle {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

/** One color of a gradient and where it is. */
export interface GradientStop {
  /** From 0, the start, to 1, the end. */
  position: number;
  color: Color;
}

/** The lines around a cell and through it. A side that is left out has none. */
export interface Borders {
  left?: Border;
  right?: Border;
  top?: Border;
  bottom?: Border;
  diagonal?: DiagonalBorder;
  /** Between the columns of a range that a conditional format or a table covers. */
  innerVertical?: Border;
  innerHorizontal?: Border;
}

/** `none` takes a line away. */
export type Border = { style: "none" } | { style: LineStyle; color?: Color };

/** Excel's border lines. */
export type LineStyle =
  | "hair"
  | "thin"
  | "medium"
  | "thick"
  | "double"
  | "dotted"
  | "dashed"
  | "dashDot"
  | "dashDotDot"
  | "mediumDashed"
  | "mediumDashDot"
  | "mediumDashDotDot"
  | "slantDashDot";

/** One line for both directions. */
export interface DiagonalBorder {
  line?: Border;
  /** From the bottom left corner to the top right one. */
  up?: boolean;
  down?: boolean;
}

/** Where the text is in its cell, as on Excel's Alignment tab. */
export interface Alignment {
  /** `general`, the default, puts text left, numbers right and `TRUE` in the middle. */
  horizontal?:
    | "general"
    | "left"
    | "center"
    | "right"
    | "fill"
    | "justify"
    | "centerAcrossSelection"
    | "distributed";
  /** `bottom` is the default. */
  vertical?: "top" | "center" | "bottom" | "justify" | "distributed";
  rotation?: TextRotation;
  wrapText?: boolean;
  shrinkToFit?: boolean;
  /** 0 to 250. */
  indent?: number;
  /** What a conditional format adds to the cell's own indent, -15 to 15. */
  relativeIndent?: number;
  justifyLastLine?: boolean;
  readingOrder?: "byContext" | "leftToRight" | "rightToLeft";
}

/** Degrees go counterclockwise, -90 to 90. `stacked` puts upright letters below each other. */
export type TextRotation = { degrees: number } | { stacked: true } | { byContext: true };

/** Both count only on a protected sheet. */
export interface CellProtection {
  /** `true` is the default. */
  locked?: boolean;
  formulaHidden?: boolean;
}
