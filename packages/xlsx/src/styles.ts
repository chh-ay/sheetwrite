import type {
  CellAlign,
  CellBorder,
  CellDiagonalBorder,
  CellGradientFill,
  CellPatternStyle,
  CellStyle,
  CellTextRotation,
  ColumnCellStyle,
  CellUnderline,
  CellVerticalAlign,
  SheetSnapshot,
  WorkbookFont,
  WorkbookThemeColors,
} from "@sheetwrite/core";
import {
  cellLook,
  isCellFontFamily,
  isCellIndent,
  isCellPatternStyle,
  sanitizeGradientFill,
} from "@sheetwrite/core/codec";

import {
  type DefaultFontMetrics,
  defaultFontMetrics,
  DRAWINGML_NAMESPACES,
  FALLBACK_DEFAULT_FONT,
  MAIN_NAMESPACES,
  MAIN_NS,
} from "./format.js";
import { readerFailure } from "./reader-values.js";
import { assertResource, emitWarning, type XlsxCodecContext } from "./resources.js";
import {
  assertXmlRoot,
  escapeXml,
  XmlBuffer,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
} from "./xml.js";

const BUILTIN_NUMBER_FORMATS: Readonly<Record<number, string>> = {
  0: "General",
  1: "0",
  2: "0.00",
  3: "#,##0",
  4: "#,##0.00",
  9: "0%",
  10: "0.00%",
  11: "0.00E+00",
  12: "# ?/?",
  13: "# ??/??",
  14: "mm-dd-yy",
  15: "d-mmm-yy",
  16: "d-mmm",
  17: "mmm-yy",
  18: "h:mm AM/PM",
  19: "h:mm:ss AM/PM",
  20: "h:mm",
  21: "h:mm:ss",
  22: "m/d/yy h:mm",
  37: "#,##0 ;(#,##0)",
  38: "#,##0 ;[Red](#,##0)",
  39: "#,##0.00;(#,##0.00)",
  40: "#,##0.00;[Red](#,##0.00)",
  45: "mm:ss",
  46: "[h]:mm:ss",
  47: "mmss.0",
  48: "##0.0E+0",
  49: "@",
};

const INDEXED_COLORS = [
  "000000",
  "FFFFFF",
  "FF0000",
  "00FF00",
  "0000FF",
  "FFFF00",
  "FF00FF",
  "00FFFF",
  "000000",
  "FFFFFF",
  "FF0000",
  "00FF00",
  "0000FF",
  "FFFF00",
  "FF00FF",
  "00FFFF",
  "800000",
  "008000",
  "000080",
  "808000",
  "800080",
  "008080",
  "C0C0C0",
  "808080",
  "9999FF",
  "993366",
  "FFFFCC",
  "CCFFFF",
  "660066",
  "FF8080",
  "0066CC",
  "CCCCFF",
  "000080",
  "FF00FF",
  "FFFF00",
  "00FFFF",
  "800080",
  "800000",
  "008080",
  "0000FF",
  "00CCFF",
  "CCFFFF",
  "CCFFCC",
  "FFFF99",
  "99CCFF",
  "FF99CC",
  "CC99FF",
  "FFCC99",
  "3366FF",
  "33CCCC",
  "99CC00",
  "FFCC00",
  "FF9900",
  "FF6600",
  "666699",
  "969696",
  "003366",
  "339966",
  "003300",
  "333300",
  "993300",
  "993366",
  "333399",
  "333333",
] as const;

interface FontRecord {
  readonly bold?: boolean;
  readonly italic?: boolean;
  readonly underline?: boolean | CellUnderline;
  readonly strikethrough?: boolean;
  readonly fontSize?: number;
  readonly fontFamily?: string;
  readonly color?: string;
}

/** A cell's fill: a solid color, a pattern over a color, or a gradient. */
interface FillRecord {
  readonly backgroundColor?: string;
  readonly patternStyle?: CellPatternStyle;
  readonly patternColor?: string;
  readonly gradientFill?: CellGradientFill;
}

interface BorderRecord {
  top?: CellBorder;
  right?: CellBorder;
  bottom?: CellBorder;
  left?: CellBorder;
  diagonal?: CellDiagonalBorder;
}

const GRADIENT_INSETS = ["left", "right", "top", "bottom"] as const;

/** Cell underlines by their XLSX `<u val>`; `single` is Sheetwrite's `true`. */
const XLSX_UNDERLINES: Readonly<Record<string, true | CellUnderline>> = {
  single: true,
  double: "double",
  singleAccounting: "singleAccounting",
  doubleAccounting: "doubleAccounting",
};

export interface ParsedCellStyle {
  readonly style?: ColumnCellStyle;
  readonly numberFormat?: string;
  readonly date: boolean;
}

function argb(value: string | undefined): string | undefined {
  if (!value) return undefined;
  const color = value.trim().replace(/^#/, "");
  if (/^[\da-f]{3}$/i.test(color)) {
    return `FF${[...color]
      .map((component) => component.repeat(2))
      .join("")
      .toUpperCase()}`;
  }
  if (/^[\da-f]{6}$/i.test(color)) return `FF${color.toUpperCase()}`;
  if (/^[\da-f]{8}$/i.test(color)) return color.toUpperCase();
  return undefined;
}

function sheetwrite_color(value: string | undefined): string | undefined {
  if (!value || !/^[\da-f]{8}$/i.test(value)) return undefined;
  return `#${value.slice(2).toUpperCase()}`;
}

function tint_color(value: string, tint: number): string {
  const red = Number.parseInt(value.slice(0, 2), 16) / 255;
  const green = Number.parseInt(value.slice(2, 4), 16) / 255;
  const blue = Number.parseInt(value.slice(4, 6), 16) / 255;
  const maximum = Math.max(red, green, blue);
  const minimum = Math.min(red, green, blue);
  let hue = 0;
  let saturation = 0;
  let lightness = (maximum + minimum) / 2;
  if (maximum !== minimum) {
    const delta = maximum - minimum;
    saturation = lightness > 0.5 ? delta / (2 - maximum - minimum) : delta / (maximum + minimum);
    if (maximum === red) hue = (green - blue) / delta + (green < blue ? 6 : 0);
    else if (maximum === green) hue = (blue - red) / delta + 2;
    else hue = (red - green) / delta + 4;
    hue /= 6;
  }
  hue = Math.round(hue * 240) / 240;
  saturation = Math.round(saturation * 240) / 240;
  lightness = Math.round(lightness * 240);
  lightness =
    Math.round(tint < 0 ? lightness * (1 + tint) : lightness * (1 - tint) + 240 * tint) / 240;
  const hue_channel = (first: number, second: number, offset: number): number => {
    let normalized = offset;
    if (normalized < 0) normalized += 1;
    if (normalized > 1) normalized -= 1;
    if (normalized < 1 / 6) return first + (second - first) * 6 * normalized;
    if (normalized < 1 / 2) return second;
    if (normalized < 2 / 3) return first + (second - first) * (2 / 3 - normalized) * 6;
    return first;
  };
  const output =
    saturation === 0
      ? [lightness, lightness, lightness]
      : (() => {
          const second =
            lightness < 0.5
              ? lightness * (1 + saturation)
              : lightness + saturation - lightness * saturation;
          const first = 2 * lightness - second;
          return [
            hue_channel(first, second, hue + 1 / 3),
            hue_channel(first, second, hue),
            hue_channel(first, second, hue - 1 / 3),
          ];
        })();
  return output
    .map((channel) =>
      Math.round(Math.max(0, Math.min(1, channel)) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")
    .toUpperCase();
}

function parsed_theme_colors(
  root: XmlElement | undefined,
  part: string,
): ReadonlyMap<number, string> {
  const colors = new Map<number, string>();
  if (!root) return colors;
  assertXmlRoot(root, "theme", DRAWINGML_NAMESPACES, part);
  const scheme = xmlChild(xmlChild(root, "themeElements") ?? root, "clrScheme");
  if (!scheme) return colors;
  const names = [
    "lt1",
    "dk1",
    "lt2",
    "dk2",
    "accent1",
    "accent2",
    "accent3",
    "accent4",
    "accent5",
    "accent6",
    "hlink",
    "folHlink",
  ] as const;
  for (const [index, name] of names.entries()) {
    const item = xmlChild(scheme, name);
    const source = item?.children[0];
    const raw =
      source &&
      (source.name.endsWith("sysClr")
        ? xmlAttribute(source, "lastClr")
        : xmlAttribute(source, "val"));
    if (raw && /^[\da-f]{6}$/i.test(raw)) colors.set(index, raw.toUpperCase());
  }
  return colors;
}

function resolved_color(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): string | undefined {
  if (!element) return undefined;
  const rgb = sheetwrite_color(xmlAttribute(element, "rgb"));
  let six_digit = rgb?.slice(1);
  const theme_index = Number(xmlAttribute(element, "theme"));
  const indexed = Number(xmlAttribute(element, "indexed"));
  if (!six_digit && Number.isInteger(theme_index)) six_digit = theme.get(theme_index);
  if (!six_digit && Number.isInteger(indexed) && indexed >= 0 && indexed < INDEXED_COLORS.length) {
    six_digit = INDEXED_COLORS[indexed];
  }
  if (!six_digit) {
    const key = JSON.stringify(element.attributes);
    if (!warnings.has(key)) {
      warnings.add(key);
      emitWarning(context, {
        code: "format-loss",
        message: "An automatic, invalid, or unavailable theme style color was dropped",
        part,
      });
    }
    return undefined;
  }
  const raw_tint = xmlAttribute(element, "tint");
  if (raw_tint !== undefined) {
    const tint = Number(raw_tint);
    if (!Number.isFinite(tint) || tint < -1 || tint > 1) {
      emitWarning(context, {
        code: "format-loss",
        message: `Invalid style color tint ${raw_tint} was ignored`,
        part,
      });
    } else {
      six_digit = tint_color(six_digit, tint);
    }
  }
  return `#${six_digit}`;
}

function canonical_style(style: CellStyle | undefined): CellStyle | undefined {
  if (!style) return undefined;
  const border = style.border;
  const ordered_border = border
    ? {
        ...(border.all ? { all: { ...border.all } } : {}),
        ...(border.top ? { top: { ...border.top } } : {}),
        ...(border.right ? { right: { ...border.right } } : {}),
        ...(border.bottom ? { bottom: { ...border.bottom } } : {}),
        ...(border.left ? { left: { ...border.left } } : {}),
        ...(border.diagonal ? { diagonal: { ...border.diagonal } } : {}),
      }
    : undefined;
  const ordered: CellStyle = {
    ...(style.bold !== undefined ? { bold: style.bold } : {}),
    ...(style.italic !== undefined ? { italic: style.italic } : {}),
    ...(style.underline !== undefined ? { underline: style.underline } : {}),
    ...(style.strikethrough !== undefined ? { strikethrough: style.strikethrough } : {}),
    ...(style.fontSize !== undefined ? { fontSize: style.fontSize } : {}),
    ...(style.fontFamily !== undefined ? { fontFamily: style.fontFamily } : {}),
    ...(style.color !== undefined ? { color: style.color } : {}),
    ...(style.backgroundColor !== undefined ? { backgroundColor: style.backgroundColor } : {}),
    ...(style.patternStyle !== undefined ? { patternStyle: style.patternStyle } : {}),
    ...(style.patternColor !== undefined ? { patternColor: style.patternColor } : {}),
    ...(style.gradientFill !== undefined ? { gradientFill: style.gradientFill } : {}),
    ...(style.align !== undefined ? { align: style.align } : {}),
    ...(style.verticalAlign !== undefined ? { verticalAlign: style.verticalAlign } : {}),
    ...(style.indent ? { indent: style.indent } : {}),
    ...(style.shrinkToFit !== undefined ? { shrinkToFit: style.shrinkToFit } : {}),
    ...(style.textRotation ? { textRotation: style.textRotation } : {}),
    ...(style.wrap !== undefined ? { wrap: style.wrap } : {}),
    ...(ordered_border && Object.keys(ordered_border).length > 0 ? { border: ordered_border } : {}),
  };
  return Object.keys(ordered).length > 0 ? ordered : undefined;
}

function border_style(border: CellBorder | undefined): string | undefined {
  if (!border) return undefined;
  if (border.style === "dashed") return (border.width ?? 1) >= 2 ? "mediumDashed" : "dashed";
  if (border.style === "dotted") return "dotted";
  return (border.width ?? 1) >= 2 ? "medium" : "thin";
}

function imported_border(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): CellBorder | undefined {
  if (!element) return undefined;
  const raw_style = xmlAttribute(element, "style");
  const color = resolved_color(xmlChild(element, "color"), theme, context, warnings, part);
  if (!raw_style && !color) return undefined;
  const border: CellBorder = {};
  if (raw_style === "dashed" || raw_style?.includes("Dash")) border.style = "dashed";
  else if (raw_style === "dotted") border.style = "dotted";
  else if (raw_style) border.style = "solid";
  if (
    raw_style === "medium" ||
    raw_style === "thick" ||
    raw_style === "double" ||
    raw_style?.startsWith("medium")
  ) {
    border.width = 2;
  } else if (raw_style) {
    border.width = 1;
  }
  if (color) border.color = color;
  return border;
}

function style_key(style: CellStyle | undefined, number_format: string | undefined): string {
  return JSON.stringify([canonical_style(style) ?? null, number_format ?? null]);
}

function date_number_format(format: string | undefined): boolean {
  if (!format) return false;
  const has_elapsed_time = /\[(?:h+|m+|s+)\]/i.test(format);
  const stripped = format.replace(/"[^"]*"|\\.|\[[^\]]*\]/g, "").toLowerCase();
  return has_elapsed_time || /[ymdhis]/.test(stripped);
}

/** XLSX spells the centered vertical alignment `center`; cell styles say `middle`. */
const XLSX_VERTICAL: Readonly<Record<CellVerticalAlign, string>> = {
  top: "top",
  middle: "center",
  bottom: "bottom",
  justify: "justify",
  distributed: "distributed",
};

/** XLSX spells Center Across Selection `centerContinuous`; the other names are the same. */
const XLSX_HORIZONTAL: Readonly<Record<CellAlign, string>> = {
  left: "left",
  center: "center",
  right: "right",
  fill: "fill",
  justify: "justify",
  centerAcrossSelection: "centerContinuous",
  distributed: "distributed",
};

const IMPORTED_HORIZONTAL: ReadonlyMap<string, CellAlign> = new Map(
  Object.entries(XLSX_HORIZONTAL).map(([align, xlsx]) => [xlsx, align as CellAlign]),
);

/** `textRotation="255"` stacks the letters, Excel's Vertical Text. */
const XLSX_VERTICAL_TEXT = 255;

/**
 * XLSX writes an angle below zero as 90 plus its size: -45 degrees is 135,
 * -90 is 180.
 */
function xlsx_text_rotation(rotation: CellTextRotation): number {
  if (rotation === "vertical") return XLSX_VERTICAL_TEXT;
  return rotation < 0 ? 90 - rotation : rotation;
}

function imported_text_rotation(raw: string | undefined): CellTextRotation | undefined {
  const value = Number(raw ?? 0);
  if (value === XLSX_VERTICAL_TEXT) return "vertical";
  if (!Number.isInteger(value) || value <= 0 || value > 180) return undefined;
  return value > 90 ? 90 - value : value;
}

function has_alignment(style: CellStyle): boolean {
  return (
    style.align !== undefined ||
    style.verticalAlign !== undefined ||
    style.wrap !== undefined ||
    style.shrinkToFit !== undefined ||
    Boolean(style.indent) ||
    Boolean(style.textRotation)
  );
}

function alignment_xml(style: CellStyle | undefined, differential = false): string {
  // Ordinary cells default to center in Sheetwrite, but bottom in OOXML.
  // A differential style instead leaves unspecified fields untouched.
  const vertical = differential
    ? style?.verticalAlign && XLSX_VERTICAL[style.verticalAlign]
    : style?.verticalAlign === "bottom"
      ? undefined
      : XLSX_VERTICAL[style?.verticalAlign ?? "middle"];
  const horizontal = style?.align && XLSX_HORIZONTAL[style.align];
  const rotation = style?.textRotation ? xlsx_text_rotation(style.textRotation) : 0;
  return `<alignment${horizontal ? ` horizontal="${horizontal}"` : ""}${vertical ? ` vertical="${vertical}"` : ""}${rotation ? ` textRotation="${rotation}"` : ""}${style?.wrap ? ' wrapText="1"' : ""}${style?.indent ? ` indent="${style.indent}"` : ""}${style?.shrinkToFit ? ' shrinkToFit="1"' : ""}/>`;
}

/** Alignment fields of a cell or differential style from its `<alignment>` element. */
function imported_alignment(
  alignment: XmlElement | undefined,
  differential = false,
): ColumnCellStyle {
  const style: ColumnCellStyle = differential ? {} : { verticalAlign: "bottom" };
  if (!alignment) return style;
  const horizontal = IMPORTED_HORIZONTAL.get(xmlAttribute(alignment, "horizontal") ?? "");
  if (horizontal !== undefined) style.align = horizontal;
  const vertical = xmlAttribute(alignment, "vertical");
  if (
    vertical === "top" ||
    vertical === "bottom" ||
    vertical === "justify" ||
    vertical === "distributed"
  ) {
    style.verticalAlign = vertical;
  } else if (vertical === "center") {
    if (differential) style.verticalAlign = "middle";
    else delete style.verticalAlign;
  }
  const indent = Number(xmlAttribute(alignment, "indent") ?? 0);
  if (isCellIndent(indent) && indent > 0) style.indent = indent;
  const rotation = imported_text_rotation(xmlAttribute(alignment, "textRotation"));
  if (rotation !== undefined) style.textRotation = rotation;
  if (xmlBoolean(xmlAttribute(alignment, "wrapText"))) style.wrap = true;
  if (xmlBoolean(xmlAttribute(alignment, "shrinkToFit"))) style.shrinkToFit = true;
  return style;
}

function font_xml(font: FontRecord, defaults?: FontRecord): string {
  let xml = "<font>";
  if (font.bold) xml += "<b/>";
  if (font.italic) xml += "<i/>";
  if (font.underline) xml += font.underline === true ? "<u/>" : `<u val="${font.underline}"/>`;
  if (font.strikethrough) xml += "<strike/>";
  const font_size = font.fontSize ?? defaults?.fontSize;
  if (font_size !== undefined) xml += `<sz val="${(font_size * 72) / 96}"/>`;
  const color = argb(font.color);
  if (color) xml += `<color rgb="${color}"/>`;
  // Validated cell families need no escaping; XML-escape anyway as the boundary rule.
  const font_family = font.fontFamily ?? defaults?.fontFamily;
  if (font_family !== undefined) xml += `<name val="${escapeXml(font_family)}"/>`;
  return `${xml}</font>`;
}

function border_side_xml(name: string, border: CellBorder | undefined): string {
  const style = border_style(border);
  if (!style) return `<${name}/>`;
  const color = argb(border?.color);
  return `<${name} style="${style}">${color ? `<color rgb="${color}"/>` : ""}</${name}>`;
}

function border_xml(border: BorderRecord): string {
  const diagonal = border.diagonal;
  return `<border${diagonal?.up ? ' diagonalUp="1"' : ""}${diagonal?.down ? ' diagonalDown="1"' : ""}>${border_side_xml("left", border.left)}${border_side_xml("right", border.right)}${border_side_xml("top", border.top)}${border_side_xml("bottom", border.bottom)}${border_side_xml("diagonal", diagonal)}</border>`;
}

/**
 * A fill as Excel writes it: a gradient with its stops; a pattern in its
 * pattern color (`fgColor`) over its background (`bgColor`), either left out
 * for Excel's Automatic; or a solid fill in `fgColor`.
 */
function fill_xml(fill: FillRecord): string {
  const gradient = fill.gradientFill;
  if (gradient) {
    let xml = `<fill><gradientFill${gradient.type === "path" ? ' type="path"' : ""}${gradient.degree ? ` degree="${gradient.degree}"` : ""}`;
    for (const inset of GRADIENT_INSETS) {
      if (gradient[inset]) xml += ` ${inset}="${gradient[inset]}"`;
    }

    xml += ">";
    for (const stop of gradient.stops) {
      xml += `<stop position="${stop.position}"><color rgb="${argb(stop.color)}"/></stop>`;
    }
    return `${xml}</gradientFill></fill>`;
  }

  const background = argb(fill.backgroundColor);
  if (fill.patternStyle) {
    const pattern = argb(fill.patternColor);
    return `<fill><patternFill patternType="${fill.patternStyle}">${pattern ? `<fgColor rgb="${pattern}"/>` : ""}${background ? `<bgColor rgb="${background}"/>` : ""}</patternFill></fill>`;
  }

  if (background === undefined) throw new TypeError("Sheetwrite: XLSX fill has no valid color");
  return `<fill><patternFill patternType="solid"><fgColor rgb="${background}"/><bgColor indexed="64"/></patternFill></fill>`;
}

function style_fill(style: CellStyle | undefined): FillRecord {
  if (style?.gradientFill) return { gradientFill: style.gradientFill };
  const background_color =
    style?.backgroundColor !== undefined && argb(style.backgroundColor)
      ? style.backgroundColor
      : undefined;
  if (style?.patternStyle) {
    const pattern_color = style.patternColor;
    return {
      patternStyle: style.patternStyle,
      ...(pattern_color !== undefined && argb(pattern_color)
        ? { patternColor: pattern_color }
        : {}),
      ...(background_color !== undefined ? { backgroundColor: background_color } : {}),
    };
  }
  return background_color !== undefined ? { backgroundColor: background_color } : {};
}

function style_font(style: CellStyle | undefined): FontRecord {
  const color = style?.color;
  return {
    ...(style?.bold ? { bold: true } : {}),
    ...(style?.italic ? { italic: true } : {}),
    ...(style?.underline ? { underline: style.underline } : {}),
    ...(style?.strikethrough ? { strikethrough: true } : {}),
    ...(style?.fontSize !== undefined ? { fontSize: style.fontSize } : {}),
    ...(style?.fontFamily !== undefined ? { fontFamily: style.fontFamily } : {}),
    ...(color !== undefined && argb(color) ? { color } : {}),
  };
}

function style_border(style: CellStyle | undefined): BorderRecord {
  const result: BorderRecord = {};
  for (const side of ["top", "right", "bottom", "left"] as const) {
    const value = style?.border?.[side] ?? style?.border?.all;
    if (value && (border_style(value) || argb(value.color))) result[side] = value;
  }
  // Excel draws the diagonal line only toward the corners it names.
  const diagonal = style?.border?.diagonal;
  if (diagonal?.up || diagonal?.down) result.diagonal = diagonal;
  return result;
}

function differential_xml(style: CellStyle): string {
  const font = style_font(style);
  const border = style_border(style);
  let xml = "<dxf>";
  if (Object.keys(font).length > 0) xml += font_xml(font);
  const fill_color = argb(style.backgroundColor);
  if (fill_color) {
    xml += `<fill><patternFill><bgColor rgb="${fill_color}"/></patternFill></fill>`;
  }
  if (Object.keys(border).length > 0) {
    xml += `<border>${border_side_xml("left", border.left)}${border_side_xml("right", border.right)}${border_side_xml("top", border.top)}${border_side_xml("bottom", border.bottom)}</border>`;
  }
  if (has_alignment(style)) xml += alignment_xml(style, true);
  return `${xml}</dxf>`;
}

type SheetColumn = SheetSnapshot["columns"][number];

/** One column's cell style ids: without a cell style, and by cell style object. */
interface ColumnStyleIds {
  plain?: number;
  readonly styled: WeakMap<CellStyle, number>;
}

/** Deterministic style table shared by table and workbook writers. */
export class StylesRegistry {
  readonly #context: XlsxCodecContext;
  /** Font 0, which every cell font without a family or size takes them from. */
  readonly #default_font: WorkbookFont;
  /** Excel's metrics of the default font: the units of column widths and the default row height. */
  readonly metrics: DefaultFontMetrics;
  readonly #styles: { style?: CellStyle; numberFormat?: string }[] = [{}];
  readonly #style_ids = new Map<string, number>([[style_key(undefined, undefined), 0]]);
  readonly #differentials: CellStyle[] = [];
  readonly #differential_ids = new Map<string, number>();
  readonly #custom_formats: string[] = [];
  readonly #custom_format_ids = new Map<string, number>();
  readonly #column_style_ids = new WeakMap<SheetColumn, ColumnStyleIds>();

  /** `defaultFont` is the workbook's; a workbook without one is written in Calibri 11. */
  constructor(context: XlsxCodecContext, defaultFont: WorkbookFont = FALLBACK_DEFAULT_FONT) {
    this.#context = context;
    this.#default_font = defaultFont;
    this.metrics = defaultFontMetrics(defaultFont);
  }

  /**
   * The `numFmtId` of `format`: a built-in id, or a custom id from 164 that
   * `styles.xml` lists. Cell styles and pivot value fields share the ids.
   */
  numberFormatId(format: string): number {
    const builtin = Object.entries(BUILTIN_NUMBER_FORMATS).find(([, value]) => value === format);
    if (builtin) return Number(builtin[0]);
    let custom = this.#custom_format_ids.get(format);
    if (custom === undefined) {
      custom = 164 + this.#custom_formats.length;
      this.#custom_formats.push(format);
      this.#custom_format_ids.set(format, custom);
    }
    return custom;
  }

  register(style: CellStyle | undefined, numberFormat: string | undefined): number {
    const cleaned_style = canonical_style(style);
    const cleaned_format = numberFormat && numberFormat !== "General" ? numberFormat : undefined;
    const key = style_key(cleaned_style, cleaned_format);
    const existing = this.#style_ids.get(key);
    if (existing !== undefined) return existing;
    for (const [side, border] of Object.entries(cleaned_style?.border ?? {})) {
      if (border?.width !== undefined && border.width !== 1 && border.width !== 2) {
        emitWarning(this.#context, {
          code: "format-loss",
          message: `Border ${side} width ${border.width} is preserved in metadata; native XLSX uses the closest standard width`,
          part: "xl/styles.xml",
        });
      }
    }
    const id = this.#styles.length;
    assertResource(this.#context, "maxStyles", id + 1);
    this.#styles.push({ style: cleaned_style, numberFormat: cleaned_format });
    this.#style_ids.set(key, id);
    return id;
  }

  /**
   * The style id of a cell in `column`: the cell's style over the column's.
   * Snapshots share style objects between cells, so each pair of column and
   * style object is registered once.
   */
  cellStyleId(column: SheetColumn, style: CellStyle | undefined): number {
    let ids = this.#column_style_ids.get(column);
    if (ids === undefined) {
      ids = { styled: new WeakMap() };
      this.#column_style_ids.set(column, ids);
    }
    if (style === undefined) return (ids.plain ??= this.#register_cell(column, undefined));
    let id = ids.styled.get(style);
    if (id === undefined) {
      id = this.#register_cell(column, style);
      ids.styled.set(style, id);
    }
    return id;
  }

  #register_cell(column: SheetColumn, style: CellStyle | undefined): number {
    const { ignoresColumn: _, numberFormat: format, ...shown } = cellLook(column, style);
    const has_style = Object.keys(shown).length > 0;
    return this.register(has_style ? shown : undefined, format);
  }

  registerDifferential(style: CellStyle): number {
    const cleaned = canonical_style(style) ?? {};
    const key = JSON.stringify(cleaned);
    const existing = this.#differential_ids.get(key);
    if (existing !== undefined) return existing;
    for (const [side, border] of Object.entries(cleaned.border ?? {})) {
      if (border?.width !== undefined && border.width !== 1 && border.width !== 2) {
        emitWarning(this.#context, {
          code: "format-loss",
          message: `Conditional-format border ${side} width ${border.width} is preserved in metadata; native XLSX uses the closest standard width`,
          part: "xl/styles.xml",
        });
      }
    }
    const id = this.#differentials.length;
    assertResource(this.#context, "maxStyles", this.#styles.length + id + 1);
    this.#differentials.push(cleaned);
    this.#differential_ids.set(key, id);
    return id;
  }

  toXml(): Uint8Array {
    const fonts: FontRecord[] = [{}];
    const fills: FillRecord[] = [{}, {}];
    const borders: BorderRecord[] = [{}];
    const font_ids = new Map<string, number>([["{}", 0]]);
    const fill_ids = new Map<string, number>([["{}", 0]]);
    const border_ids = new Map<string, number>([["{}", 0]]);
    const xfs: {
      fontId: number;
      fillId: number;
      borderId: number;
      numFmtId: number;
      alignment?: CellStyle;
    }[] = [];

    for (const record of this.#styles) {
      const style = record.style;
      const font = style_font(style);
      const fill = style_fill(style);
      const border = style_border(style);
      const font_key = JSON.stringify(font);
      const fill_key = JSON.stringify(fill);
      const border_key = JSON.stringify(border);
      let font_id = font_ids.get(font_key);
      if (font_id === undefined) {
        font_id = fonts.length;
        fonts.push(font);
        font_ids.set(font_key, font_id);
      }
      let fill_id = fill_ids.get(fill_key);
      if (fill_id === undefined) {
        fill_id = fills.length;
        fills.push(fill);
        fill_ids.set(fill_key, fill_id);
      }
      let border_id = border_ids.get(border_key);
      if (border_id === undefined) {
        border_id = borders.length;
        borders.push(border);
        border_ids.set(border_key, border_id);
      }
      const num_fmt_id = record.numberFormat ? this.numberFormatId(record.numberFormat) : 0;
      xfs.push({
        fontId: font_id,
        fillId: fill_id,
        borderId: border_id,
        numFmtId: num_fmt_id,
        alignment: style,
      });
    }

    const xml = new XmlBuffer(this.#context);
    xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
    xml.append(`<styleSheet xmlns="${MAIN_NS}">`);
    const custom_formats = this.#custom_formats;
    if (custom_formats.length > 0) {
      xml.append(`<numFmts count="${custom_formats.length}">`);
      for (const [index, format] of custom_formats.entries()) {
        xml.append(`<numFmt numFmtId="${164 + index}" formatCode="${escapeXml(format)}"/>`);
      }
      xml.append("</numFmts>");
    }
    xml.append(`<fonts count="${fonts.length}">`);
    for (const font of fonts) xml.append(font_xml(font, this.#default_font));
    xml.append("</fonts>");
    xml.append(
      `<fills count="${fills.length}"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>`,
    );
    for (const [index, fill] of fills.entries()) {
      if (index >= 2) xml.append(fill_xml(fill));
    }
    xml.append("</fills>");
    xml.append(`<borders count="${borders.length}">`);
    for (const border of borders) xml.append(border_xml(border));
    xml.append("</borders>");
    xml.append(
      '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" applyAlignment="1"><alignment vertical="center"/></xf></cellStyleXfs>',
    );
    xml.append(`<cellXfs count="${xfs.length}">`);
    for (const xf of xfs) {
      const alignment = xf.alignment;
      // Every xf writes its alignment, xf0 included. Without it, unstyled cells
      // take the OOXML default and render bottom-aligned, not centered.
      xml.append(
        `<xf numFmtId="${xf.numFmtId}" fontId="${xf.fontId}" fillId="${xf.fillId}" borderId="${xf.borderId}" xfId="0"${xf.numFmtId ? ' applyNumberFormat="1"' : ""}${xf.fontId ? ' applyFont="1"' : ""}${xf.fillId > 1 ? ' applyFill="1"' : ""}${xf.borderId ? ' applyBorder="1"' : ""} applyAlignment="1">`,
      );
      xml.append(alignment_xml(alignment));
      xml.append("</xf>");
    }
    xml.append("</cellXfs>");
    xml.append(
      '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>',
    );
    if (this.#differentials.length > 0) {
      xml.append(`<dxfs count="${this.#differentials.length}">`);
      for (const style of this.#differentials) xml.append(differential_xml(style));
      xml.append("</dxfs>");
    }
    xml.append("</styleSheet>");
    return xml.finish();
  }
}

function integer_attribute(element: XmlElement, name: string, fallback = 0): number {
  const raw = xmlAttribute(element, name);
  if (raw === undefined) return fallback;
  const value = Number(raw);
  if (!Number.isInteger(value) || value < 0) {
    return readerFailure(`style attribute ${name}=${JSON.stringify(raw)} is invalid`);
  }
  return value;
}

function font_property_enabled(element: XmlElement | undefined): boolean {
  if (!element) return false;
  const value = xmlAttribute(element, "val");
  return value === undefined || xmlBoolean(value);
}

/** A font's `<u>` as a cell underline: without `val` it is Single; `none` or a false flag is none. */
function imported_underline(font: XmlElement | undefined): CellStyle["underline"] {
  const underline = font ? xmlChild(font, "u") : undefined;
  if (!underline) return undefined;
  const value = xmlAttribute(underline, "val");
  if (value === undefined || xmlBoolean(value)) return true;
  return Object.hasOwn(XLSX_UNDERLINES, value) ? XLSX_UNDERLINES[value] : undefined;
}

/** A pattern's color, or undefined for Excel's Automatic: `auto`, or system color 64 or 65. */
function pattern_color(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): string | undefined {
  if (!element || xmlBoolean(xmlAttribute(element, "auto"))) return undefined;
  const indexed = xmlAttribute(element, "indexed");
  if (indexed === "64" || indexed === "65") return undefined;
  return resolved_color(element, theme, context, warnings, part);
}

/** A `<gradientFill>`, or undefined when a stop has no color or the gradient breaks a rule. */
function imported_gradient(
  element: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): CellGradientFill | undefined {
  const degree = Number(xmlAttribute(element, "degree") ?? 0);
  const gradient: Record<string, unknown> = {
    ...(xmlAttribute(element, "type") === "path" ? { type: "path" } : {}),
    ...(degree ? { degree } : {}),
    stops: xmlChildren(element, "stop").map((stop) => ({
      position: Number(xmlAttribute(stop, "position")),
      color: resolved_color(xmlChild(stop, "color"), theme, context, warnings, part),
    })),
  };
  for (const inset of GRADIENT_INSETS) {
    const value = Number(xmlAttribute(element, inset) ?? 0);
    if (value) gradient[inset] = value;
  }
  return sanitizeGradientFill(gradient) ?? undefined;
}

/** The fill of a cell: solid, patterned or gradient. */
function imported_fill(
  fill: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): CellStyle {
  const gradient = xmlChild(fill, "gradientFill");
  if (gradient) {
    const gradient_fill = imported_gradient(gradient, theme, context, warnings, part);
    if (gradient_fill) return { gradientFill: gradient_fill };
    emitWarning(context, {
      code: "format-loss",
      message: "A gradient fill without valid stops was dropped",
      part,
    });
    return {};
  }

  const pattern = xmlChild(fill, "patternFill");
  if (!pattern) return {};
  const pattern_type = xmlAttribute(pattern, "patternType") ?? "none";
  if (pattern_type === "solid") {
    const color = resolved_color(xmlChild(pattern, "fgColor"), theme, context, warnings, part);
    return color ? { backgroundColor: color } : {};
  }

  if (!isCellPatternStyle(pattern_type)) {
    if (pattern_type !== "none") {
      emitWarning(context, {
        code: "format-loss",
        message: `Fill pattern ${pattern_type} is not one of Excel's and was dropped`,
        part,
      });
    }
    return {};
  }

  const foreground = pattern_color(xmlChild(pattern, "fgColor"), theme, context, warnings, part);
  const background = pattern_color(xmlChild(pattern, "bgColor"), theme, context, warnings, part);
  return {
    patternStyle: pattern_type,
    ...(foreground ? { patternColor: foreground } : {}),
    ...(background ? { backgroundColor: background } : {}),
  };
}

/** A border's diagonal line, drawn toward the corners `diagonalUp` and `diagonalDown` name. */
function imported_diagonal(
  border: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): CellDiagonalBorder | undefined {
  const up = xmlBoolean(xmlAttribute(border, "diagonalUp"));
  const down = xmlBoolean(xmlAttribute(border, "diagonalDown"));
  if (!up && !down) return undefined;
  const line = imported_border(xmlChild(border, "diagonal"), theme, context, warnings, part);
  return line && { ...line, ...(up ? { up } : {}), ...(down ? { down } : {}) };
}

function parsed_differential_style(
  dxf: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): CellStyle {
  const style: CellStyle = {};
  const font = xmlChild(dxf, "font");
  if (font_property_enabled(font ? xmlChild(font, "b") : undefined)) style.bold = true;
  if (font_property_enabled(font ? xmlChild(font, "i") : undefined)) style.italic = true;
  const underline = imported_underline(font);
  if (underline) style.underline = underline;
  if (font_property_enabled(font ? xmlChild(font, "strike") : undefined)) {
    style.strikethrough = true;
  }
  const font_size = Number(font ? xmlAttribute(xmlChild(font, "sz") ?? font, "val") : undefined);
  if (Number.isFinite(font_size) && font_size > 0) style.fontSize = (font_size * 96) / 72;
  const font_color = resolved_color(
    font ? xmlChild(font, "color") : undefined,
    theme,
    context,
    warnings,
    part,
  );
  if (font_color) style.color = font_color;
  const fill = xmlChild(dxf, "fill");
  const pattern = fill ? xmlChild(fill, "patternFill") : undefined;
  const pattern_type = pattern ? xmlAttribute(pattern, "patternType") : undefined;
  const differential_fill = pattern
    ? resolved_color(
        xmlChild(pattern, pattern_type === "solid" ? "fgColor" : "bgColor"),
        theme,
        context,
        warnings,
        part,
      )
    : undefined;
  if (differential_fill) {
    style.backgroundColor = differential_fill;
  } else if (pattern_type && pattern_type !== "none" && pattern_type !== "gray125") {
    emitWarning(context, {
      code: "format-loss",
      message: `Non-solid conditional-format fill pattern ${pattern_type} cannot be represented and was dropped`,
      part,
    });
  }
  const border = xmlChild(dxf, "border");
  if (border) {
    const parsed = {
      top: imported_border(xmlChild(border, "top"), theme, context, warnings, part),
      right: imported_border(xmlChild(border, "right"), theme, context, warnings, part),
      bottom: imported_border(xmlChild(border, "bottom"), theme, context, warnings, part),
      left: imported_border(xmlChild(border, "left"), theme, context, warnings, part),
    };
    if (parsed.top || parsed.right || parsed.bottom || parsed.left) {
      style.border = {};
      if (parsed.top) style.border.top = parsed.top;
      if (parsed.right) style.border.right = parsed.right;
      if (parsed.bottom) style.border.bottom = parsed.bottom;
      if (parsed.left) style.border.left = parsed.left;
    }
  }
  const alignment = xmlChild(dxf, "alignment");
  Object.assign(style, imported_alignment(alignment, true));
  return style;
}

/**
 * The font of Excel's Normal cell style (`builtinId` 0): the font of its
 * `cellStyleXfs` record. A file without one, or with a broken reference,
 * gets font 0, which Excel writes for it.
 */
function normal_font_id(root: XmlElement): number {
  const cell_styles = xmlChild(root, "cellStyles");
  const normal = cell_styles
    ? xmlChildren(cell_styles, "cellStyle").find(
        (style) => xmlAttribute(style, "builtinId") === "0",
      )
    : undefined;
  const style_xfs = xmlChild(root, "cellStyleXfs");
  const xf = style_xfs
    ? xmlChildren(style_xfs, "xf")[Number(normal ? xmlAttribute(normal, "xfId") : 0)]
    : undefined;
  const font_id = Number(xf ? xmlAttribute(xf, "fontId") : 0);
  return Number.isInteger(font_id) && font_id >= 0 ? font_id : 0;
}

export class ParsedStyles {
  readonly #styles: ParsedCellStyle[];
  readonly #differentials: CellStyle[];
  readonly #formats = new Map<number, string>();
  #theme: ReadonlyMap<number, string> = new Map();
  /** The Normal style font, when a cell style could name its family. */
  readonly defaultFont: WorkbookFont | undefined;
  /** Maximum digit width of the Normal style font: the unit of column widths. */
  readonly digitWidth: number;

  /** The format code of `numFmtId`, or undefined for an unknown id or General. */
  numberFormat(numFmtId: number): string | undefined {
    const format = this.#formats.get(numFmtId);
    return format === "General" ? undefined : format;
  }

  /** The theme's twelve colors as `#rrggbb`, or undefined when the theme lacks one. */
  get themeColors(): WorkbookThemeColors | undefined {
    const keys = [
      "light1",
      "dark1",
      "light2",
      "dark2",
      "accent1",
      "accent2",
      "accent3",
      "accent4",
      "accent5",
      "accent6",
      "hyperlink",
      "followedHyperlink",
    ] as const;
    const colors: Partial<WorkbookThemeColors> = {};
    for (const [index, key] of keys.entries()) {
      const color = this.#theme.get(index);
      if (color === undefined) return undefined;
      colors[key] = `#${color.toLowerCase()}`;
    }
    return colors as WorkbookThemeColors;
  }

  constructor(
    root: XmlElement | undefined,
    context: XlsxCodecContext,
    themeRoot?: XmlElement,
    part = "xl/styles.xml",
    themePart = "xl/theme/theme1.xml",
  ) {
    if (!root) {
      this.#styles = [{ date: false, style: { verticalAlign: "bottom" } }];
      this.#differentials = [];
      this.digitWidth = defaultFontMetrics(FALLBACK_DEFAULT_FONT).digitWidth;
      return;
    }
    assertXmlRoot(root, "styleSheet", MAIN_NAMESPACES, part);
    const theme = parsed_theme_colors(themeRoot, themePart);
    this.#theme = theme;
    const formats = this.#formats;
    for (const [id, value] of Object.entries(BUILTIN_NUMBER_FORMATS)) {
      formats.set(Number(id), value);
    }
    const number_formats = xmlChildren(
      xmlChild(root, "numFmts") ?? { attributes: {}, children: [], name: "", text: "" },
      "numFmt",
    );
    assertResource(context, "maxStyles", number_formats.length);
    for (const format of number_formats) {
      const id = integer_attribute(format, "numFmtId", -1);
      const code = xmlAttribute(format, "formatCode");
      if (id < 0 || code === undefined) {
        readerFailure("a custom number format has no valid numFmtId or formatCode");
      }
      formats.set(id, code);
    }
    const fonts = xmlChildren(
      xmlChild(root, "fonts") ?? { attributes: {}, children: [], name: "", text: "" },
      "font",
    );
    // Every XLSX font names a family and size, usually the Normal style's.
    // Only a different family or size becomes a cell style, so ordinary text
    // keeps the workbook default font.
    const normal_font = fonts[normal_font_id(root)] ?? fonts[0];
    const default_name_element = normal_font ? xmlChild(normal_font, "name") : undefined;
    const default_font_name = default_name_element
      ? xmlAttribute(default_name_element, "val")
      : undefined;
    const default_size_element = normal_font ? xmlChild(normal_font, "sz") : undefined;
    const default_font_size = default_size_element
      ? Number(xmlAttribute(default_size_element, "val"))
      : undefined;
    const default_font_px =
      default_font_size !== undefined && Number.isFinite(default_font_size) && default_font_size > 0
        ? (default_font_size * 96) / 72
        : undefined;
    this.defaultFont =
      default_font_name !== undefined &&
      isCellFontFamily(default_font_name) &&
      default_font_px !== undefined
        ? { fontFamily: default_font_name, fontSize: default_font_px }
        : undefined;
    this.digitWidth = defaultFontMetrics({
      fontFamily: default_font_name ?? FALLBACK_DEFAULT_FONT.fontFamily,
      fontSize: default_font_px ?? FALLBACK_DEFAULT_FONT.fontSize,
    }).digitWidth;
    const fills = xmlChildren(
      xmlChild(root, "fills") ?? { attributes: {}, children: [], name: "", text: "" },
      "fill",
    );
    const borders = xmlChildren(
      xmlChild(root, "borders") ?? { attributes: {}, children: [], name: "", text: "" },
      "border",
    );
    const xfs = xmlChildren(
      xmlChild(root, "cellXfs") ?? { attributes: {}, children: [], name: "", text: "" },
      "xf",
    );
    const differentials = xmlChildren(
      xmlChild(root, "dxfs") ?? { attributes: {}, children: [], name: "", text: "" },
      "dxf",
    );
    assertResource(context, "maxStyles", xfs.length + differentials.length);
    assertResource(
      context,
      "maxStyles",
      Math.max(fonts.length, fills.length, borders.length, xfs.length),
    );
    const color_warnings = new Set<string>();
    for (const [index, expected] of ["none", "gray125"].entries()) {
      const fill = fills[index];
      const pattern = fill ? xmlChild(fill, "patternFill") : undefined;
      const actual = pattern ? (xmlAttribute(pattern, "patternType") ?? "none") : undefined;
      if (actual !== undefined && actual !== expected) {
        emitWarning(context, {
          code: "format-loss",
          message: `Reserved Excel fill ${index} had pattern ${actual}; it was treated as ${expected}`,
          part,
        });
      }
    }
    this.#styles = xfs.map((xf, style_index) => {
      const font_id = integer_attribute(xf, "fontId");
      const fill_id = integer_attribute(xf, "fillId");
      const border_id = integer_attribute(xf, "borderId");
      const num_fmt_id = integer_attribute(xf, "numFmtId");
      const font = fonts[font_id];
      const fill = fills[fill_id];
      const border = borders[border_id];
      if (!font || !fill || !border) {
        return readerFailure(
          `style ${style_index} references font ${font_id}, fill ${fill_id}, or border ${border_id}, which does not exist`,
        );
      }
      const style: ColumnCellStyle = {};
      if (font_property_enabled(xmlChild(font, "b"))) style.bold = true;
      if (font_property_enabled(xmlChild(font, "i"))) style.italic = true;
      const underline = imported_underline(font);
      if (underline) style.underline = underline;
      if (font_property_enabled(xmlChild(font, "strike"))) style.strikethrough = true;
      const size = Number(
        xmlAttribute(
          xmlChild(font, "sz") ?? { attributes: {}, children: [], name: "", text: "" },
          "val",
        ),
      );
      if (Number.isFinite(size) && size > 0 && size !== default_font_size) {
        style.fontSize = (size * 96) / 72;
      }
      const font_color = resolved_color(
        xmlChild(font, "color"),
        theme,
        context,
        color_warnings,
        part,
      );
      if (font_color) style.color = font_color;
      const name_element = xmlChild(font, "name");
      const font_name = name_element ? xmlAttribute(name_element, "val") : undefined;
      if (font_name !== undefined && font_name !== default_font_name) {
        if (isCellFontFamily(font_name)) {
          style.fontFamily = font_name;
        } else if (!color_warnings.has(`font-name:${font_id}`)) {
          color_warnings.add(`font-name:${font_id}`);
          emitWarning(context, {
            code: "format-loss",
            message: `Font "${font_name.slice(0, 64)}" cannot be represented and was dropped`,
            part,
          });
        }
      }

      if (fill_id > 1)
        Object.assign(style, imported_fill(fill, theme, context, color_warnings, part));

      const parsed = {
        top: imported_border(xmlChild(border, "top"), theme, context, color_warnings, part),
        right: imported_border(xmlChild(border, "right"), theme, context, color_warnings, part),
        bottom: imported_border(xmlChild(border, "bottom"), theme, context, color_warnings, part),
        left: imported_border(xmlChild(border, "left"), theme, context, color_warnings, part),
        diagonal: imported_diagonal(border, theme, context, color_warnings, part),
      };
      if (parsed.top || parsed.right || parsed.bottom || parsed.left || parsed.diagonal) {
        style.border = {};
        if (parsed.top) style.border.top = parsed.top;
        if (parsed.right) style.border.right = parsed.right;
        if (parsed.bottom) style.border.bottom = parsed.bottom;
        if (parsed.left) style.border.left = parsed.left;
        if (parsed.diagonal) style.border.diagonal = parsed.diagonal;
      }
      Object.assign(style, imported_alignment(xmlChild(xf, "alignment")));
      const number_format = formats.get(num_fmt_id);
      return {
        ...(Object.keys(style).length > 0 ? { style } : {}),
        ...(number_format && number_format !== "General" ? { numberFormat: number_format } : {}),
        date: date_number_format(number_format),
      };
    });
    this.#differentials = differentials.map((dxf) =>
      parsed_differential_style(dxf, theme, context, color_warnings, part),
    );
    if (this.#styles.length === 0) {
      this.#styles.push({ date: false, style: { verticalAlign: "bottom" } });
    }
  }

  at(index: number): ParsedCellStyle {
    const style = this.#styles[index];
    if (!style) return readerFailure(`cell style index ${index} is out of range`);
    return style;
  }

  /** The differential style at `index`, or undefined when the file has none there. */
  differentialAt(index: number): CellStyle | undefined {
    return this.#differentials[index];
  }

  /**
   * The `#RRGGBB` colour of a `<color>`-shaped element (rgb, theme with
   * tint, or indexed), such as a conditional format's scale or bar colour;
   * undefined, with a warning, when it names none.
   */
  colorOf(
    element: XmlElement | undefined,
    context: XlsxCodecContext,
    part: string,
  ): string | undefined {
    return resolved_color(element, this.#theme, context, new Set(), part);
  }
}
