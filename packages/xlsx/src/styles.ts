import type {
  Alignment,
  Border,
  Borders,
  CellProtection,
  Color,
  Column,
  ColumnCellStyle,
  DiagonalBorder,
  Fill,
  FontStyle,
  Gradient,
  LineStyle,
  PatternStyle,
  Style,
  TextRotation,
  ThemeColor,
  WorkbookFont,
  WorkbookThemeColors,
} from "@sheetwrite/core";
import {
  formatCode,
  isWorkbookFontFamily,
  shownFormat,
  type XlsxFile,
} from "@sheetwrite/core/codec";

import {
  type DefaultFontMetrics,
  defaultFontMetrics,
  DRAWINGML_NAMESPACES,
  FALLBACK_DEFAULT_FONT,
  MAIN_NAMESPACES,
} from "./format.js";
import { readerFailure } from "./reader-values.js";
import { assertResource, emitWarning, type XlsxCodecContext } from "./resources.js";
import {
  assertXmlRoot,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
} from "./xml.js";

/** What Excel shows for the first two fills of a file, whatever the file has there. */
const RESERVED_FILLS: readonly Style["fill"][] = [undefined, { pattern: { style: "gray125" } }];

/** The last built-in number format that has a code in English (US). */
const LAST_BUILT_IN_FORMAT = 58;
/** From here on, a file's number formats are its own. */
const FIRST_OWN_FORMAT = 164;

/** Whether the code of a built-in number format depends on the language of Excel. */
// Really wanted: the engine reads the formats of the file, and keeps their numbers by itself.
function slop_has_local_code(id: number): boolean {
  return (id >= 27 && id <= 36) || (id >= 50 && id <= 58);
}

/** The code of each built-in number format by its number, as the engine knows them. */
function built_in_formats(): Map<number, string> {
  const codes = new Map<number, string>();
  for (let id = 0; id <= LAST_BUILT_IN_FORMAT; id += 1) {
    const code = formatCode({ builtIn: id });
    if (code !== undefined) codes.set(id, code);
  }
  return codes;
}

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

/** Excel's names for the lines of a border, by our own: they are the same. */
const LINES: Readonly<Record<LineStyle, true>> = {
  hair: true,
  thin: true,
  medium: true,
  thick: true,
  double: true,
  dotted: true,
  dashed: true,
  dashDot: true,
  dashDotDot: true,
  mediumDashed: true,
  mediumDashDot: true,
  mediumDashDotDot: true,
  slantDashDot: true,
};

const PATTERNS: Readonly<Record<PatternStyle, true>> = {
  darkGray: true,
  mediumGray: true,
  lightGray: true,
  gray125: true,
  gray0625: true,
  darkHorizontal: true,
  darkVertical: true,
  darkDown: true,
  darkUp: true,
  darkGrid: true,
  darkTrellis: true,
  lightHorizontal: true,
  lightVertical: true,
  lightDown: true,
  lightUp: true,
  lightGrid: true,
  lightTrellis: true,
};

const UNDERLINES: Readonly<Record<NonNullable<FontStyle["underline"]>, true>> = {
  none: true,
  single: true,
  double: true,
  singleAccounting: true,
  doubleAccounting: true,
};

/** The theme's colors by their number in a file. */
const THEME_COLORS: readonly ThemeColor[] = [
  "background1",
  "text1",
  "background2",
  "text2",
  "accent1",
  "accent2",
  "accent3",
  "accent4",
  "accent5",
  "accent6",
  "hyperlink",
  "followedHyperlink",
];

function is_key<Key extends string>(record: Readonly<Record<Key, true>>, key: string): key is Key {
  return Object.hasOwn(record, key);
}

export interface ParsedCellStyle {
  /** The whole format except for its number format. */
  readonly style: ColumnCellStyle;
  /** The code of its number format, as English (US) Excel shows it. */
  readonly numberFormat?: string;
  /** Excel's number for it, if a file must keep that because the code says less. */
  readonly builtInFormat?: number;
}

/** `fields` without the ones that have no value, or nothing when none has one. */
function given<Fields extends object>(fields: Fields): Fields | undefined {
  const entries = Object.entries(fields).filter(([, value]) => value !== undefined);
  return entries.length > 0 ? (Object.fromEntries(entries) as Fields) : undefined;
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

/** The tint of a color, from -1 to 1, or nothing for none. */
function imported_tint(
  element: XmlElement,
  context: XlsxCodecContext,
  part: string,
): number | undefined {
  const raw_tint = xmlAttribute(element, "tint");
  if (raw_tint === undefined) return undefined;

  const tint = Number(raw_tint);
  if (Number.isFinite(tint) && Math.abs(tint) <= 1) return tint || undefined;
  emitWarning(context, {
    code: "format-loss",
    message: `Invalid style color tint ${raw_tint} was ignored`,
    part,
  });
  return undefined;
}

/** A color as `#RRGGBB`, for what can't follow the theme. */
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
  const tint = imported_tint(element, context, part);
  return `#${tint === undefined ? six_digit : tint_color(six_digit, tint)}`;
}

/** A cell's color as the file says it, so that a theme color still follows the theme. */
function imported_color(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Color | undefined {
  if (!element) return undefined;

  const rgb = sheetwrite_color(xmlAttribute(element, "rgb"));
  const theme_color = THEME_COLORS[Number(xmlAttribute(element, "theme") ?? -1)];
  const indexed = Number(xmlAttribute(element, "indexed") ?? -1);
  // A file without a theme has Office's. The workbook takes one only with all of its colors.
  const follows_theme = theme.size === 0 || theme.size === THEME_COLORS.length;

  let color: { rgb: string } | { theme: ThemeColor } | { indexed: number };
  if (rgb) color = { rgb };
  else if (theme_color && follows_theme) color = { theme: theme_color };
  else if (!theme_color && INDEXED_COLORS[indexed]) color = { indexed };
  else return resolved_color(element, theme, context, warnings, part);

  const tint = imported_tint(element, context, part);
  if (tint !== undefined) return { ...color, tint };
  return "rgb" in color ? color.rgb : color;
}

/** Text in the theme's first color is ordinary text, if the file has no theme that says another. */
function imported_font_color(
  font: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Color | undefined {
  const color = imported_color(font && xmlChild(font, "color"), theme, context, warnings, part);
  const is_ordinary =
    theme.size === 0 &&
    typeof color === "object" &&
    "theme" in color &&
    color.theme === "text1" &&
    color.tint === undefined;
  return is_ordinary ? undefined : color;
}

function imported_border(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Border | undefined {
  const style = element && xmlAttribute(element, "style");
  if (!style || !is_key(LINES, style)) return undefined;

  const color = imported_color(xmlChild(element, "color"), theme, context, warnings, part);
  return color ? { style, color } : { style };
}

/** XLSX spells Center Across Selection `centerContinuous`; the other names are the same. */
const XLSX_HORIZONTAL: Readonly<Record<NonNullable<Alignment["horizontal"]>, string>> = {
  general: "general",
  left: "left",
  center: "center",
  right: "right",
  fill: "fill",
  justify: "justify",
  centerAcrossSelection: "centerContinuous",
  distributed: "distributed",
};

const IMPORTED_HORIZONTAL: ReadonlyMap<string, NonNullable<Alignment["horizontal"]>> = new Map(
  Object.entries(XLSX_HORIZONTAL).map(([align, xlsx]) => [
    xlsx,
    align as NonNullable<Alignment["horizontal"]>,
  ]),
);

const VERTICALS: Readonly<Record<NonNullable<Alignment["vertical"]>, true>> = {
  top: true,
  center: true,
  bottom: true,
  justify: true,
  distributed: true,
};

/** `textRotation="255"` stacks the letters, Excel's Vertical Text. */
const XLSX_VERTICAL_TEXT = 255;
const MAX_INDENT = 250;
const MAX_RELATIVE_INDENT = 15;
/** Each at the number that XLSX has for it. */
const READING_ORDERS: readonly NonNullable<Alignment["readingOrder"]>[] = [
  "byContext",
  "leftToRight",
  "rightToLeft",
];
/** Excel's own limits for a font. */
const MAX_FONT_NAME_LENGTH = 31;
const MAX_FONT_SIZE = 409.55;

function imported_text_rotation(raw: string | undefined): TextRotation | undefined {
  const value = Number(raw ?? 0);
  if (value === XLSX_VERTICAL_TEXT) return { stacked: true };
  if (!Number.isInteger(value) || value <= 0 || value > 180) return undefined;
  return { degrees: value > 90 ? 90 - value : value };
}

function imported_protection(element: XmlElement | undefined): CellProtection | undefined {
  if (!element) return undefined;

  const flag = (name: string): boolean | undefined => {
    const value = xmlAttribute(element, name);
    return value === undefined ? undefined : xmlBoolean(value);
  };
  return given<CellProtection>({ locked: flag("locked"), formulaHidden: flag("hidden") });
}

function imported_alignment(alignment: XmlElement | undefined): Alignment | undefined {
  if (!alignment) return undefined;

  const horizontal = IMPORTED_HORIZONTAL.get(xmlAttribute(alignment, "horizontal") ?? "");
  const vertical = xmlAttribute(alignment, "vertical");
  const indent = Number(xmlAttribute(alignment, "indent") ?? 0);
  const has_indent = Number.isInteger(indent) && indent > 0 && indent <= MAX_INDENT;
  const relative = Number(xmlAttribute(alignment, "relativeIndent") ?? 0);
  const has_relative = Number.isInteger(relative) && Math.abs(relative) <= MAX_RELATIVE_INDENT;
  const order = Number(xmlAttribute(alignment, "readingOrder") ?? 0);
  return given<Alignment>({
    horizontal: horizontal === "general" ? undefined : horizontal,
    vertical: vertical !== undefined && is_key(VERTICALS, vertical) ? vertical : undefined,
    rotation: imported_text_rotation(xmlAttribute(alignment, "textRotation")),
    wrapText: xmlBoolean(xmlAttribute(alignment, "wrapText")) || undefined,
    shrinkToFit: xmlBoolean(xmlAttribute(alignment, "shrinkToFit")) || undefined,
    indent: has_indent ? indent : undefined,
    relativeIndent: (has_relative && relative) || undefined,
    justifyLastLine: xmlBoolean(xmlAttribute(alignment, "justifyLastLine")) || undefined,
    readingOrder: order === 0 ? undefined : READING_ORDERS[order],
  });
}

/** A whole format doesn't say that its text is at the bottom, where it is anyway. */
function without_defaults(alignment: Alignment | undefined): Alignment | undefined {
  if (alignment?.vertical !== "bottom") return alignment;
  return given<Alignment>({ ...alignment, vertical: undefined });
}

/** Nor that a cell is locked and shows its formula. */
function without_default_protection(
  protection: CellProtection | undefined,
): CellProtection | undefined {
  return given<CellProtection>({
    locked: protection?.locked === false ? false : undefined,
    formulaHidden: protection?.formulaHidden || undefined,
  });
}

/** Each at the number that XLSX has for it. */
const FONT_FAMILIES: readonly NonNullable<FontStyle["family"]>[] = [
  "notApplicable",
  "roman",
  "swiss",
  "modern",
  "script",
  "decorative",
];

/** One column's cell style ids: without a cell style, and by cell style object. */
interface ColumnStyleIds {
  plain?: number;
  readonly styled: WeakMap<Style, number>;
}

/** The formats of a file on its way out. */
type FileFormats = Pick<
  XlsxFile,
  "setUsualFormat" | "placeOfFormat" | "placeOfChange" | "numberFormatId"
>;

/** Asks the file once for the place of each format. */
export class StylesRegistry {
  readonly #context: XlsxCodecContext;
  readonly #file: FileFormats;
  readonly #plain: Style;
  /** Excel's metrics of the default font: the units of column widths and the default row height. */
  readonly metrics: DefaultFontMetrics;
  readonly #places = new Map<string, number>();
  readonly #change_places = new Map<string, number>();
  readonly #column_style_ids = new WeakMap<Column, ColumnStyleIds>();
  #uses_theme = false;

  /**
   * `defaultFont` and `plainStyle` are the workbook's. Without a font of its own, a
   * workbook is written in Calibri 11.
   */
  constructor(
    context: XlsxCodecContext,
    file: FileFormats,
    defaultFont: WorkbookFont = FALLBACK_DEFAULT_FONT,
    plainStyle: Style = {},
  ) {
    this.#context = context;
    this.#file = file;
    this.#plain = plainStyle;
    this.metrics = defaultFontMetrics(defaultFont);
    const { fontFamily: name, fontSize: pixels } = defaultFont;
    file.setUsualFormat({
      ...plainStyle,
      font: { name, size: (pixels * 72) / 96, ...plainStyle.font },
    });
    this.#places.set(JSON.stringify(plainStyle), 0);
    this.#uses_theme = JSON.stringify(plainStyle).includes('"theme":');
  }

  /** The `numFmtId` of `format`. Cells and pivot value fields share the ids. */
  numberFormatId(format: string): number {
    return this.#file.numberFormatId({ code: format });
  }

  /** Whether a format has a color of the theme, so the file needs one. */
  get usesTheme(): boolean {
    return this.#uses_theme;
  }

  /** The id of a whole format. */
  register(style: Style): number {
    return this.#place_in(this.#places, style, () => this.#file.placeOfFormat(style));
  }

  /**
   * The style id of a cell in `column`: that of its own format, else of its column's.
   * Snapshots share style objects between cells, so each one is registered once.
   */
  cellStyleId(column: Column, style: Style | null | undefined): number {
    let ids = this.#column_style_ids.get(column);
    if (ids === undefined) {
      ids = { styled: new WeakMap() };
      this.#column_style_ids.set(column, ids);
    }
    if (style == null) return (ids.plain ??= this.register(this.shown(null, column)));

    let id = ids.styled.get(style);
    if (id === undefined) {
      id = this.register(style);
      ids.styled.set(style, id);
    }
    return id;
  }

  /** The whole format that a cell in `column` shows. */
  shown(own: Style | null, column: Column | undefined): Style {
    return shownFormat(own, column, this.#plain);
  }

  registerDifferential(style: Style): number {
    return this.#place_in(this.#change_places, style, () => this.#file.placeOfChange(style));
  }

  #place_in(places: Map<string, number>, style: Style, ask: () => number): number {
    const key = JSON.stringify(style);
    const known = places.get(key);
    if (known !== undefined) return known;

    this.#uses_theme ||= key.includes('"theme":');
    const place = ask();
    assertResource(this.#context, "maxStyles", place + 1);
    places.set(key, place);
    return place;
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

/** `undefined` where the font doesn't say. */
function font_flag(font: XmlElement | undefined, name: string): boolean | undefined {
  const element = font && xmlChild(font, name);
  if (!element) return undefined;
  const value = xmlAttribute(element, "val");
  return value === undefined || xmlBoolean(value);
}

/** A font's `<u>`: without `val` it is Single, and a false flag is none. */
function imported_underline(font: XmlElement | undefined): FontStyle["underline"] {
  const underline = font && xmlChild(font, "u");
  if (!underline) return undefined;
  const value = xmlAttribute(underline, "val");
  if (value === undefined || xmlBoolean(value)) return "single";
  return is_key(UNDERLINES, value) ? value : "none";
}

function imported_position(font: XmlElement | undefined): FontStyle["position"] {
  const element = font && xmlChild(font, "vertAlign");
  const value = element && xmlAttribute(element, "val");
  return value === "superscript" || value === "subscript" ? value : undefined;
}

/** What a font says about its typeface besides the name. */
function imported_typeface(
  font: XmlElement | undefined,
): Pick<FontStyle, "family" | "characterSet" | "themeFont"> {
  const value_of = (name: string): string | undefined => {
    const element = font && xmlChild(font, name);
    return element && xmlAttribute(element, "val");
  };
  const character_set = Number(value_of("charset") ?? -1);
  const scheme = value_of("scheme");
  return {
    family: FONT_FAMILIES[Number(value_of("family") ?? -1)],
    characterSet:
      Number.isInteger(character_set) && character_set >= 0 && character_set <= 255
        ? character_set
        : undefined,
    themeFont: scheme === "major" ? "headings" : scheme === "minor" ? "body" : undefined,
  };
}

/** The typeface details of `font`, without those of the workbook's own font when it has its name. */
function own_typeface(
  font: XmlElement,
  workbook_font: XmlElement | undefined,
): ReturnType<typeof imported_typeface> {
  const name_of = (element: XmlElement | undefined): string | undefined => {
    const name = element && xmlChild(element, "name");
    return name && xmlAttribute(name, "val");
  };
  const typeface = imported_typeface(font);
  if (name_of(font) !== name_of(workbook_font)) return typeface;

  const usual = imported_typeface(workbook_font);
  return {
    family: typeface.family === usual.family ? undefined : typeface.family,
    characterSet: typeface.characterSet === usual.characterSet ? undefined : typeface.characterSet,
    themeFont: typeface.themeFont === usual.themeFont ? undefined : typeface.themeFont,
  };
}

/** What a font says besides its typeface and size. */
function imported_font(font: XmlElement | undefined, color: Color | undefined): FontStyle {
  return {
    color,
    bold: font_flag(font, "b"),
    italic: font_flag(font, "i"),
    underline: imported_underline(font),
    strikethrough: font_flag(font, "strike"),
    position: imported_position(font),
    condense: font_flag(font, "condense"),
    extend: font_flag(font, "extend"),
    outline: font_flag(font, "outline"),
    shadow: font_flag(font, "shadow"),
  };
}

/** A whole format doesn't say what it doesn't have. */
function without_off(font: FontStyle): FontStyle | undefined {
  return given<FontStyle>(
    Object.fromEntries(
      Object.entries(font).filter(([, value]) => value !== false && value !== "none"),
    ),
  );
}

function imported_size(font: XmlElement | undefined): number | undefined {
  const element = font && xmlChild(font, "sz");
  const size = Number(element && xmlAttribute(element, "val"));
  return size >= 1 && size <= MAX_FONT_SIZE ? size : undefined;
}

/** A pattern's color, or undefined for Excel's Automatic: `auto`, or system color 64 or 65. */
function pattern_color(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Color | undefined {
  if (!element || xmlBoolean(xmlAttribute(element, "auto"))) return undefined;
  const indexed = xmlAttribute(element, "indexed");
  if (indexed === "64" || indexed === "65") return undefined;
  return imported_color(element, theme, context, warnings, part);
}

/** A `<gradientFill>`, or undefined when a stop has no color or the gradient breaks a rule. */
function imported_gradient(
  element: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Gradient | undefined {
  const at = (name: string): number => Number(xmlAttribute(element, name) ?? 0);
  const is_part = (value: number): boolean => value >= 0 && value <= 1;
  const stops = xmlChildren(element, "stop").map((stop) => ({
    position: Number(xmlAttribute(stop, "position")),
    color: imported_color(xmlChild(stop, "color"), theme, context, warnings, part) ?? "",
  }));
  const from = { left: at("left"), right: at("right"), top: at("top"), bottom: at("bottom") };
  const angle = at("degree");
  const is_valid =
    stops.length > 0 &&
    stops.every(({ position, color }) => is_part(position) && color !== "") &&
    Object.values(from).every(is_part) &&
    Number.isFinite(angle);
  if (!is_valid) return undefined;

  return { shape: xmlAttribute(element, "type") === "path" ? { from } : { angle }, stops };
}

/** The fill of a cell: solid, patterned or gradient. */
function imported_fill(
  fill: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Fill | undefined {
  const gradient_element = xmlChild(fill, "gradientFill");
  if (gradient_element) {
    const gradient = imported_gradient(gradient_element, theme, context, warnings, part);
    if (gradient) return { gradient };
    emitWarning(context, {
      code: "format-loss",
      message: "A gradient fill without valid stops was dropped",
      part,
    });
    return undefined;
  }

  const pattern = xmlChild(fill, "patternFill");
  if (!pattern) return undefined;
  const type = xmlAttribute(pattern, "patternType") ?? "none";
  if (type === "solid") {
    const solid = imported_color(xmlChild(pattern, "fgColor"), theme, context, warnings, part);
    return solid ? { solid } : undefined;
  }

  if (!is_key(PATTERNS, type)) {
    if (type !== "none") {
      emitWarning(context, {
        code: "format-loss",
        message: `Fill pattern ${type} is not one of Excel's and was dropped`,
        part,
      });
    }
    return undefined;
  }

  const line = pattern_color(xmlChild(pattern, "fgColor"), theme, context, warnings, part);
  const background = pattern_color(xmlChild(pattern, "bgColor"), theme, context, warnings, part);
  return {
    pattern: {
      style: type,
      ...(line ? { lineColor: line } : {}),
      ...(background ? { backgroundColor: background } : {}),
    },
  };
}

function imported_borders(
  element: XmlElement | undefined,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Borders | undefined {
  if (!element) return undefined;

  const line = (name: string): Border | undefined =>
    imported_border(xmlChild(element, name), theme, context, warnings, part);
  const up = xmlBoolean(xmlAttribute(element, "diagonalUp"));
  const down = xmlBoolean(xmlAttribute(element, "diagonalDown"));
  const crossing = up || down ? line("diagonal") : undefined;
  const diagonal: DiagonalBorder | undefined = crossing && {
    line: crossing,
    ...(up ? { up } : {}),
    ...(down ? { down } : {}),
  };
  return given<Borders>({
    left: line("left"),
    right: line("right"),
    top: line("top"),
    bottom: line("bottom"),
    diagonal,
  });
}

/** The format of a rule or a filter: a change, so it also says what it turns off. */
function parsed_differential_style(
  dxf: XmlElement,
  theme: ReadonlyMap<number, string>,
  context: XlsxCodecContext,
  warnings: Set<string>,
  part: string,
): Style {
  const color_of = (element: XmlElement | undefined): Color | undefined =>
    imported_color(element, theme, context, warnings, part);

  const font = xmlChild(dxf, "font");
  const fill = xmlChild(dxf, "fill");
  const pattern = fill && xmlChild(fill, "patternFill");
  const pattern_type = pattern && xmlAttribute(pattern, "patternType");
  const solid =
    pattern && color_of(xmlChild(pattern, pattern_type === "solid" ? "fgColor" : "bgColor"));
  if (!solid && pattern_type && pattern_type !== "none" && pattern_type !== "gray125") {
    emitWarning(context, {
      code: "format-loss",
      message: `Non-solid conditional-format fill pattern ${pattern_type} cannot be represented and was dropped`,
      part,
    });
  }

  const font_color = color_of(font && xmlChild(font, "color"));
  return (
    given<Style>({
      font: given({ size: imported_size(font), ...imported_font(font, font_color) }),
      fill: solid ? { solid } : undefined,
      borders: imported_borders(xmlChild(dxf, "border"), theme, context, warnings, part),
      alignment: imported_alignment(xmlChild(dxf, "alignment")),
      protection: imported_protection(xmlChild(dxf, "protection")),
    }) ?? {}
  );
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
  readonly #differentials: Style[];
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
      this.#styles = [{ style: {} }];
      this.#differentials = [];
      this.digitWidth = defaultFontMetrics(FALLBACK_DEFAULT_FONT).digitWidth;
      return;
    }
    assertXmlRoot(root, "styleSheet", MAIN_NAMESPACES, part);
    const theme = parsed_theme_colors(themeRoot, themePart);
    this.#theme = theme;
    const formats = this.#formats;
    for (const [id, code] of built_in_formats()) formats.set(id, code);
    const number_formats = xmlChildren(
      xmlChild(root, "numFmts") ?? { attributes: {}, children: [], name: "", text: "" },
      "numFmt",
    );
    assertResource(context, "maxStyles", number_formats.length);
    const own_formats = new Set<number>();
    for (const format of number_formats) {
      const id = integer_attribute(format, "numFmtId", -1);
      const code = xmlAttribute(format, "formatCode");
      if (id < 0 || code === undefined) {
        readerFailure("a custom number format has no valid numFmtId or formatCode");
      }
      formats.set(id, code);
      own_formats.add(id);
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
      isWorkbookFontFamily(default_font_name) &&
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
    const unknown_formats = new Set<number>();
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
      const size = imported_size(font);
      const name_element = xmlChild(font, "name");
      const name = name_element && xmlAttribute(name_element, "val");
      const has_valid_name = !!name && name.length <= MAX_FONT_NAME_LENGTH;
      if (name !== undefined && !has_valid_name && !color_warnings.has(`font-name:${font_id}`)) {
        color_warnings.add(`font-name:${font_id}`);
        emitWarning(context, {
          code: "format-loss",
          message: `Font "${name.slice(0, 64)}" cannot be represented and was dropped`,
          part,
        });
      }

      const color = imported_font_color(font, theme, context, color_warnings, part);
      const style =
        given<ColumnCellStyle>({
          font: without_off({
            name: has_valid_name && name !== default_font_name ? name : undefined,
            size: size === default_font_size ? undefined : size,
            ...own_typeface(font, normal_font),
            ...imported_font(font, color),
          }),
          fill:
            fill_id < RESERVED_FILLS.length
              ? RESERVED_FILLS[fill_id]
              : imported_fill(fill, theme, context, color_warnings, part),
          borders: imported_borders(border, theme, context, color_warnings, part),
          alignment: without_defaults(imported_alignment(xmlChild(xf, "alignment"))),
          protection: without_default_protection(imported_protection(xmlChild(xf, "protection"))),
        }) ?? {};
      const number_format = formats.get(num_fmt_id);
      if (number_format === undefined && !unknown_formats.has(num_fmt_id)) {
        unknown_formats.add(num_fmt_id);
        emitWarning(context, {
          code: "unsupported-feature",
          message: `The file doesn't say what its number format ${num_fmt_id} is. The cells show plain numbers.`,
          part,
        });
      }
      const keeps_number =
        num_fmt_id < FIRST_OWN_FORMAT &&
        !own_formats.has(num_fmt_id) &&
        (number_format === undefined || slop_has_local_code(num_fmt_id));
      return {
        style,
        ...(number_format && number_format !== "General" ? { numberFormat: number_format } : {}),
        ...(keeps_number ? { builtInFormat: num_fmt_id } : {}),
      };
    });
    this.#differentials = differentials.map((dxf) =>
      parsed_differential_style(dxf, theme, context, color_warnings, part),
    );
    if (this.#styles.length === 0) {
      this.#styles.push({ style: {} });
    }
  }

  at(index: number): ParsedCellStyle {
    const style = this.#styles[index];
    if (!style) return readerFailure(`cell style index ${index} is out of range`);
    return style;
  }

  /** The whole format at `index`, with its number format. */
  formatAt(index: number): Style {
    const { style, numberFormat: code, builtInFormat: number } = this.at(index);
    if (number !== undefined) return { ...style, numberFormat: { builtIn: number } };

    return code === undefined ? style : { ...style, numberFormat: { code } };
  }

  /** The differential style at `index`, or undefined when the file has none there. */
  differentialAt(index: number): Style | undefined {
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
