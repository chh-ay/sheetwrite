/**
 * Excel's built-in table styles, drawn from the grid's theme: the Light,
 * Medium and Dark families (TableStyleLight1 to 21, Medium1 to 28, Dark1 to
 * 11). Each style is one of Excel's patterns in one colour, Text 1 or an
 * Office accent. Tints mix toward the grid's background and shades toward
 * its text colour, so a style reads in a light and a dark theme alike; on a
 * white background the tints are Excel's ("Lighter 80%").
 */

import { OFFICE_ACCENT_1, type StyledRegion, themeTint } from "./region-styles.js";
import type { CellBorder, CellStyle } from "./types/cell.js";
import type { Theme } from "./types/render.js";
import type { WorkbookTable } from "./types/table.js";
import { TABLE_STYLE_FAMILIES } from "./workbook-table.js";

/** The Office theme's accents 1 to 6, as Excel's table styles use them. */
const ACCENTS = [OFFICE_ACCENT_1, "#ed7d31", "#a5a5a5", "#ffc000", "#5b9bd5", "#70ad47"] as const;

type Family = (typeof TABLE_STYLE_FAMILIES)[number][0];

/**
 * A colour: 0 is Text 1 (the grid's text colour) and 1 to 6 the accents;
 * `tint` above 0 mixes toward the background, below 0 toward the text
 * colour. `"on"` is the text that reads on a fill of the pattern's colour.
 */
type Tone = { readonly color: number; readonly tint?: number } | "background" | "on";

interface Part {
  readonly fill?: Tone;
  readonly text?: Tone;
  readonly bold?: boolean;
  /** Lines at the table's outer edges (whole table) or the part's edges. */
  readonly outer?: Tone;
  /** Lines between the rows inside the part. */
  readonly rows?: Tone;
  /** Lines between the columns inside the part. */
  readonly columns?: Tone;
  /** The line under a header row or over a total row, heavier as Excel's double line. */
  readonly edge?: Tone;
}

/** One of Excel's patterns; parts later in this list draw over earlier ones. */
interface Pattern {
  readonly whole?: Part;
  readonly columnStripe?: Part;
  readonly rowStripe?: Part;
  readonly lastColumn?: Part;
  readonly firstColumn?: Part;
  readonly header?: Part;
  readonly total?: Part;
}

const tone = (color: number, tint?: number): Tone =>
  tint === undefined ? { color } : { color, tint };

/** Excel's patterns, seven styles each, in `c`, the style's colour, and `second`, a pair's other colour. */
function pattern(family: Family, block: number, c: number, second: number): Pattern {
  const band = c === 0 ? 0.85 : 0.8;
  if (family === "Light") {
    if (block === 0)
      return {
        whole: { text: c === 0 ? tone(0) : tone(c, -0.25), outer: tone(c) },
        rowStripe: { fill: tone(c, band) },
        header: { bold: true, edge: tone(c) },
        total: { bold: true, edge: tone(c) },
        firstColumn: { bold: true },
        lastColumn: { bold: true },
      };
    if (block === 1)
      return {
        whole: { outer: tone(c) },
        rowStripe: { outer: tone(c) },
        header: { fill: tone(c), text: "on", bold: true },
        total: { bold: true, edge: tone(c) },
        firstColumn: { bold: true },
        lastColumn: { bold: true },
      };
    return {
      whole: { outer: tone(c), rows: tone(c), columns: tone(c) },
      rowStripe: { fill: tone(c, band) },
      header: { bold: true, edge: tone(c) },
      total: { bold: true, edge: tone(c) },
      firstColumn: { bold: true },
      lastColumn: { bold: true },
    };
  }
  if (family === "Medium") {
    if (block === 0)
      return {
        whole: { outer: tone(c, 0.4), rows: tone(c, 0.4) },
        rowStripe: { fill: tone(c, band) },
        header: { fill: tone(c), text: "on", bold: true },
        total: { bold: true, edge: tone(c) },
        firstColumn: { bold: true },
        lastColumn: { bold: true },
      };
    if (block === 1)
      return {
        whole: { fill: tone(c, band), rows: "background", columns: "background" },
        columnStripe: { fill: tone(c, 0.6) },
        rowStripe: { fill: tone(c, 0.6) },
        lastColumn: { fill: tone(c), text: "on", bold: true },
        firstColumn: { fill: tone(c), text: "on", bold: true },
        header: { fill: tone(c), text: "on", bold: true, edge: "background" },
        total: { fill: tone(c), text: "on", bold: true, edge: "background" },
      };
    if (block === 2)
      return {
        whole: { outer: tone(0), rows: tone(0, 0.65) },
        rowStripe: { fill: tone(0, 0.85) },
        header: { fill: tone(c), text: "on", bold: true, edge: tone(0) },
        total: { bold: true, edge: tone(0) },
        firstColumn: { bold: true },
        lastColumn: { bold: true },
      };
    return {
      whole: {
        fill: tone(c, band),
        outer: tone(c, 0.4),
        rows: tone(c, 0.4),
        columns: tone(c, 0.4),
      },
      columnStripe: { fill: tone(c, 0.6) },
      rowStripe: { fill: tone(c, 0.6) },
      header: { bold: true },
      total: { bold: true, edge: tone(c) },
      firstColumn: { bold: true },
      lastColumn: { bold: true },
    };
  }
  if (block === 0)
    return {
      whole: { fill: c === 0 ? tone(0, 0.45) : tone(c), text: "on" },
      columnStripe: { fill: tone(c, -0.25) },
      rowStripe: { fill: tone(c, -0.25) },
      lastColumn: { fill: tone(c, -0.25), bold: true },
      firstColumn: { fill: tone(c, -0.25), bold: true },
      header: { fill: tone(0), text: "background", bold: true, edge: "background" },
      total: { fill: tone(c, -0.5), bold: true, edge: "background" },
    };
  return {
    whole: { fill: tone(c, 0.8) },
    columnStripe: { fill: tone(c, 0.6) },
    rowStripe: { fill: tone(c, 0.6) },
    lastColumn: { fill: tone(second), text: "on", bold: true },
    firstColumn: { fill: tone(second), text: "on", bold: true },
    header: { fill: tone(0), text: "background", bold: true },
    total: { bold: true, edge: tone(0) },
  };
}

/**
 * The pattern of a built-in style name and its colour, or null for a name
 * Excel doesn't define.
 */
function style_pattern(name: string): { pattern: Pattern; color: number } | null {
  const match = /^TableStyle(Light|Medium|Dark)(\d+)$/.exec(name);
  if (!match) return null;
  const family = match[1] as Family;
  const number = Number(match[2]);
  const count = TABLE_STYLE_FAMILIES.find(([candidate]) => candidate === family)?.[1] ?? 0;
  if (number < 1 || number > count) return null;
  // Dark 8 to 11 pair Text 1, then accents 1 and 2, 3 and 4, 5 and 6.
  if (family === "Dark" && number > 7) {
    const pair = number - 8;
    const color = pair === 0 ? 0 : pair * 2 - 1;
    return { pattern: pattern(family, 1, color, pair === 0 ? 0 : pair * 2), color };
  }
  const color = (number - 1) % 7;
  return { pattern: pattern(family, Math.floor((number - 1) / 7), color, color), color };
}

/** The colours a pattern's tones take in `theme`. */
function resolver(theme: Theme, pattern_color: number): (value: Tone) => string {
  const base = (color: number) => (color === 0 ? theme.fg : (ACCENTS[color - 1] ?? theme.fg));
  // A shade mixes toward the text colour, the way a tint mixes toward the background.
  const shading = { ...theme, bg: theme.fg };
  return (value) => {
    if (value === "background") return theme.bg;
    // Text on the pattern's own colour: the background on Text 1, white on an accent.
    if (value === "on") return pattern_color === 0 ? theme.bg : "#ffffff";
    const color = base(value.color);
    const tint = value.tint ?? 0;
    if (tint > 0) return themeTint(color, theme, tint);
    if (tint < 0) return themeTint(color, shading, -tint);
    return color;
  };
}

/** The table's style options, with Excel's defaults for a style without them. */
function options(table: WorkbookTable) {
  const style = table.style;
  return {
    firstColumn: style?.showFirstColumn === true,
    lastColumn: style?.showLastColumn === true,
    rowStripes: style?.showRowStripes !== false,
    columnStripes: style?.showColumnStripes === true,
  };
}

const LINE = 1;
const HEAVY = 2;

/** One cell's place in a table, as bits, so equal places share one style. */
const HEADER = 1;
const TOTAL = 2;
const ROW_STRIPE = 4;
const COLUMN_STRIPE = 8;
const FIRST_COLUMN = 16;
const LAST_COLUMN = 32;
const TOP = 64;
const BOTTOM = 128;
const LEFT = 256;
const RIGHT = 512;
const BODY_TOP = 1024;
const BODY_BOTTOM = 2048;

/**
 * The style a cell takes at `place` in a table drawn in `pattern`: each part
 * that covers it, in Excel's order, the later over the earlier.
 */
function place_style(pattern: Pattern, place: number, color: (value: Tone) => string): CellStyle {
  const style: CellStyle = {};
  const border: NonNullable<CellStyle["border"]> = {};
  const line = (value: Tone, width = LINE): CellBorder => ({ color: color(value), width });
  const apply = (
    part: Part | undefined,
    edges: { top: boolean; bottom: boolean; left: boolean; right: boolean },
  ) => {
    if (part === undefined) return;
    if (part.fill !== undefined) style.backgroundColor = color(part.fill);
    if (part.text !== undefined) style.color = color(part.text);
    if (part.bold) style.bold = true;
    if (part.outer !== undefined) {
      if (edges.top) border.top = line(part.outer);
      if (edges.bottom) border.bottom = line(part.outer);
      if (edges.left) border.left = line(part.outer);
      if (edges.right) border.right = line(part.outer);
    }
    if (part.rows !== undefined && !edges.bottom) border.bottom = line(part.rows);
    if (part.columns !== undefined && !edges.right) border.right = line(part.columns);
  };
  const has = (bit: number) => (place & bit) !== 0;
  const table_edges = { top: has(TOP), bottom: has(BOTTOM), left: has(LEFT), right: has(RIGHT) };
  const own_cell = { top: true, bottom: true, left: false, right: false };
  const column_edges = { top: false, bottom: false, left: true, right: true };
  const body = !has(HEADER) && !has(TOTAL);

  apply(pattern.whole, table_edges);
  if (body && has(COLUMN_STRIPE)) apply(pattern.columnStripe, column_edges);
  if (body && has(ROW_STRIPE)) apply(pattern.rowStripe, own_cell);
  if (has(LAST_COLUMN)) apply(pattern.lastColumn, column_edges);
  if (has(FIRST_COLUMN)) apply(pattern.firstColumn, column_edges);
  if (has(HEADER)) {
    apply(pattern.header, table_edges);
    if (pattern.header?.edge !== undefined) border.bottom = line(pattern.header.edge, HEAVY);
  }
  if (has(TOTAL)) {
    apply(pattern.total, table_edges);
    if (pattern.total?.edge !== undefined) border.top = line(pattern.total.edge, HEAVY);
  }
  // A body row under the header, or over the total row, meets their edge line.
  if (has(BODY_TOP) && pattern.header?.edge !== undefined)
    border.top = line(pattern.header.edge, HEAVY);
  if (has(BODY_BOTTOM) && pattern.total?.edge !== undefined)
    border.bottom = line(pattern.total.edge, HEAVY);
  if (Object.keys(border).length > 0) style.border = border;
  return style;
}

/** Each table's region for the theme it was last drawn in; tables are replaced, never changed. */
const regions = new WeakMap<
  WorkbookTable,
  { readonly theme: Theme; readonly region: StyledRegion | null }
>();

/**
 * The region `table` draws in `theme`, or null when its style is none or one
 * Excel doesn't build in (a custom style from a file stays saved, undrawn).
 * The grid asks for it on every painted window, so it is kept per table.
 */
export function tableRegion(table: WorkbookTable, theme: Theme): StyledRegion | null {
  const kept = regions.get(table);
  if (kept?.theme === theme) return kept.region;
  const region = built_region(table, theme);
  regions.set(table, { theme, region });
  return region;
}

function built_region(table: WorkbookTable, theme: Theme): StyledRegion | null {
  const name = table.style?.name;
  if (name === undefined) return null;
  const built_in = style_pattern(name);
  if (built_in === null) return null;
  const { pattern } = built_in;
  const { range } = table;
  const rows = range.end.row - range.start.row + 1;
  const cols = range.end.col - range.start.col + 1;
  const first_body = table.headerRow ? 1 : 0;
  const last_body = rows - 1 - (table.totalsRow ? 1 : 0);
  const show = options(table);
  const color = resolver(theme, built_in.color);
  // One style per place bits, indexed directly: a cell costs no hashing.
  const styles: (CellStyle | undefined)[] = [];
  const row_place = (row: number): number => {
    let place = 0;
    if (table.headerRow && row === 0) place |= HEADER;
    else if (table.totalsRow && row === rows - 1) place |= TOTAL;
    else {
      if (show.rowStripes && (row - first_body) % 2 === 0) place |= ROW_STRIPE;
      if (row === first_body && table.headerRow) place |= BODY_TOP;
      if (row === last_body && table.totalsRow) place |= BODY_BOTTOM;
    }
    if (row === 0) place |= TOP;
    if (row === rows - 1) place |= BOTTOM;
    return place;
  };
  const style_at = (place: number, col: number): CellStyle => {
    if (show.columnStripes && col % 2 === 0) place |= COLUMN_STRIPE;
    if (show.firstColumn && col === 0) place |= FIRST_COLUMN;
    if (show.lastColumn && col === cols - 1) place |= LAST_COLUMN;
    if (col === 0) place |= LEFT;
    if (col === cols - 1) place |= RIGHT;
    return (styles[place] ??= place_style(pattern, place, color));
  };
  // A table has a handful of kinds of row (header, bands, edges, total):
  // each kind's cells are worked out once, for every window that shows one.
  const row_styles = new Map<number, CellStyle[]>();
  return {
    range,
    styleAt: (row, col) => style_at(row_place(row), col),
    rowAt(row) {
      const place = row_place(row);
      let cells = row_styles.get(place);
      if (cells === undefined) {
        cells = Array.from({ length: cols }, (_, col) => style_at(place, col));
        row_styles.set(place, cells);
      }
      return cells;
    },
  };
}
