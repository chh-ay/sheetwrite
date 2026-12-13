// Painting one window of cells onto a canvas: `paintFrame` and the cell
// layout it shares with hit-testing (text lines, alignment, padding, filter and
// pivot buttons, merges, frozen-pane clips, scroll blits). Stateless apart from
// the installed Excel text layout. Callers: `CanvasRenderer` on the main thread
// and the paint worker (worker.ts), which run the same code; the overlay,
// editor, ARIA mirror and read-window controller use its layout helpers.

import { paintGradientFill, paintPatternFill } from "./cell-fill-paint.js";
import { EMPTY_STYLE } from "./cell-style-fields.js";
import { automaticTextColor } from "./color-contrast.js";
import { conditionalDraw } from "./conditional-draw-slot.js";
import type { ConditionalPaint } from "./conditional-draw.js";
import type { ExcelTextLayout, TextFrame, TextPaintKit } from "./excel-text-layout.js";
import { formatGeneral, GENERAL_WIDTH, isGeneralCode } from "./general-format.js";
import { formatNumber, numberFormatColor } from "./number-format.js";
import { checkBoxSize, paintRowCheck } from "./row-check-paint.js";
import { KIND_ERROR } from "./store/wire-tags.js";
import type {
  CellAlign,
  CellBorder,
  CellFormat,
  CellScalar,
  CellStyle,
  CellTextRotation,
  CellVerticalAlign,
} from "./types/cell.js";
import type { CellRenderer, RenderLayout, Theme, Viewport } from "./types/render.js";
import type { VisibleWindowView } from "./types/store.js";

/** Space between a cell's text and its left and right gridlines, in CSS pixels at zoom 1. */
const CELL_PAD = 6;

/**
 * The widest a glyph is taken to be, in ems (wide emoji are about 1.2). A text
 * run shorter than its length times this cannot spill out of its cell, so it
 * is not measured to find the gridlines it crosses.
 */
const WIDEST_GLYPH_EM = 1.25;

/**
 * Below this rendered size, in CSS pixels, glyphs cannot be read (default text
 * at 25 % zoom is about 3.7 px), so a text run paints as a mark: one 1 px line
 * in the text color, as long as the run. It looks like the faint marks the
 * glyphs would leave and skips shaping and `fillText`, which dominate a frame
 * at low zoom, where a hundred times more cells are on screen. The Excel check
 * `low-zoom-text` records what Excel shows, to tune this size.
 */
const TEXT_MARK_FONT_PX = 4;
/** The average glyph width, in ems, that a text mark takes for its length. */
const TEXT_MARK_GLYPH_EM = 0.5;
/**
 * The lowest zoom that draws cell gridlines. Below it Excel leaves them out
 * ("Setting Zoom to 39% or Less Changes Worksheet Appearance", Microsoft KB
 * 164164; Excel 16.0.20625 shows none at 10%, 25% and 30% and shows them at
 * 40%). The header separators stay.
 */
const GRIDLINE_MIN_ZOOM = 0.4;

/**
 * One indent level, in unzoomed CSS pixels: Excel moves text about one
 * character width per level, 9 pixels in its default font at 100 %.
 */
const INDENT_STEP = 9;

/** The error value of a cell whose page has not loaded, or of a formula that reads one. */
export const LOADING_VALUE = "#GETTING_DATA";
/** A paint job's value: an error, which keeps its cell. */
const JOB_ERROR = 1;
/** A paint job's value: still loading, which paints the loading bar. */
const JOB_LOADING = 2;

/**
 * Whether window cell `index` holds a value still loading, which paints a
 * bar. A typed `#GETTING_DATA` constant is an error that paints its text,
 * as Excel does: nothing it waits for will arrive.
 */
export function isLoadingCell(view: VisibleWindowView, index: number): boolean {
  return view.values[index] === LOADING_VALUE && view.valueKinds?.[index] !== KIND_ERROR;
}

/** The loading placeholder's share of the cell width. */
const LOADING_BAR_WIDTH = 0.6;
/** The loading placeholder's height in CSS pixels at zoom 1. */
const LOADING_BAR_HEIGHT = 8;
/** The `--sheetwrite-skeleton` mix: 12 % of the text colour over the cell. */
const LOADING_BAR_ALPHA = 0.12;

/**
 * Space between a cell's text and its gridlines at `zoom`. Like the text, it
 * scales with the sheet's zoom, as in Excel.
 */
export function cellPadding(zoom: number): number {
  return CELL_PAD * zoom;
}

/** Edge of an AutoFilter header cell's filter button, in CSS pixels at zoom 1. */
const FILTER_BUTTON_SIZE = 16;

/**
 * Room between an AutoFilter header cell's filter button and the cell's
 * right gridline: the text's left padding, so the header has the same room on
 * both sides. In CSS pixels at zoom 1.
 */
const FILTER_BUTTON_INSET = CELL_PAD;

/** Room between the end of a header cell's text and its filter button: the text's left padding again. */
const FILTER_TEXT_GAP = CELL_PAD;

/** Room above and below the filter button in a row too short for its full size, at zoom 1. */
const FILTER_BUTTON_MARGIN = 2;

/** The least width of the area a pointer opens the filter dropdown in, in screen pixels, for touch. */
const FILTER_BUTTON_HIT_WIDTH = 24;

type CellBox = { readonly x: number; readonly y: number; readonly w: number; readonly h: number };

/**
 * Where an AutoFilter header cell's filter button sits at `zoom`: a square
 * `FILTER_BUTTON_INSET` from the cell's right gridline, centred in the row, as
 * in Excel. Its size, inset and gap scale with the zoom, as the text does.
 * `cell` and the result share a coordinate space.
 */
export function filterButtonRect(cell: CellBox, zoom: number): CellBox {
  const inset = FILTER_BUTTON_INSET * zoom;
  const size = Math.max(
    0,
    Math.min(
      FILTER_BUTTON_SIZE * zoom,
      cell.h - 2 * FILTER_BUTTON_MARGIN * zoom,
      cell.w - 2 * inset,
    ),
  );
  return { x: cell.x + cell.w - inset - size, y: cell.y + (cell.h - size) / 2, w: size, h: size };
}

/**
 * Where a pointer opens the filter dropdown: the button and the inset to the
 * gridline, and at any zoom at least `FILTER_BUTTON_HIT_WIDTH` wide and as
 * tall, within the cell.
 */
export function filterButtonHitRect(cell: CellBox, zoom: number): CellBox {
  const button = filterButtonRect(cell, zoom);
  const right = cell.x + cell.w;
  const left = Math.max(cell.x, Math.min(button.x, right - FILTER_BUTTON_HIT_WIDTH));
  const middle = button.y + button.h / 2;
  const half = Math.max(FILTER_BUTTON_HIT_WIDTH, button.h) / 2;
  const top = Math.max(cell.y, middle - half);
  const bottom = Math.min(cell.y + cell.h, middle + half);
  return { x: left, y: top, w: right - left, h: bottom - top };
}

/** Room between a pivot item's +/- button and its label, in ems of the label's font. */
const EXPAND_BUTTON_GAP_EM = 0.3;
/** A font's digit height, in ems, where it cannot be measured. */
const FALLBACK_CAP_EM = 0.7;

/**
 * How a label's digits sit in its font: the font's size, the digits' height
 * and the offset of their middle from the text's middle origin (the
 * `"middle"` baseline the grid draws with), down positive. All in the
 * font's own pixels.
 */
export interface LabelGlyphs {
  readonly fontPx: number;
  readonly capHeight: number;
  readonly capMiddle: number;
}

const label_glyphs = new Map<string, LabelGlyphs>();
let glyph_context: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null | undefined;

/**
 * The digits of `font` as `LabelGlyphs`, measured once per font. Where no
 * canvas measures them, the digits take 0.7 em centred on the origin.
 */
export function labelGlyphs(font: string): LabelGlyphs {
  const known = label_glyphs.get(font);
  if (known !== undefined) return known;
  const font_px = Number.parseFloat(FONT_PX_RE.exec(font)?.[1] ?? "13");
  glyph_context ??=
    typeof OffscreenCanvas === "function"
      ? new OffscreenCanvas(1, 1).getContext("2d")
      : typeof document === "undefined"
        ? null
        : document.createElement("canvas").getContext("2d");
  let glyphs: LabelGlyphs = { fontPx: font_px, capHeight: FALLBACK_CAP_EM * font_px, capMiddle: 0 };
  if (glyph_context) {
    glyph_context.font = font;
    glyph_context.textBaseline = "middle";
    const digits = glyph_context.measureText("0123456789");
    const ascent = digits.actualBoundingBoxAscent;
    const descent = digits.actualBoundingBoxDescent;
    if (Number.isFinite(ascent) && Number.isFinite(descent) && ascent + descent > 0) {
      glyphs = { fontPx: font_px, capHeight: ascent + descent, capMiddle: (descent - ascent) / 2 };
    }
  }
  label_glyphs.set(font, glyphs);
  return glyphs;
}

/** A pivot item's +/- button against its label's digits, as Excel's 9 px box beside 11 pt text. */
const EXPAND_BUTTON_CAP_SCALE = 1.1;
/** The least edge of a pivot item's +/- button, in CSS pixels at zoom 1: Excel's at 100 %. */
const EXPAND_BUTTON_MIN_SIZE = 9;
/** Room a mouse may miss a pivot item's +/- button by, in CSS pixels at zoom 1. */
const EXPAND_BUTTON_HIT_MARGIN = 2;

/**
 * The line of a pivot item's +/- button, its box and sign: one CSS pixel at
 * 100 %, thickening with the zoom as the text does, as Excel's does, rounded
 * to whole device pixels (`dpr` per CSS pixel) and never under one.
 */
export function pivotExpandStroke(dpr: number, zoom = 1): number {
  return Math.max(1, Math.round(zoom * dpr)) / dpr;
}

/**
 * A pivot item's +/- button in its label cell, as Excel draws it: a square
 * about 1.1 times the height of the label's digits and never under 9 px at
 * 100 %, centred on the digits, ending `EXPAND_BUTTON_GAP_EM` before the
 * label, which the button moves one indent level in from where `indent`
 * levels put it. The label's text sits on the row's middle, as the grid
 * draws it. Its edges and size land on device pixels (`dpr` per CSS pixel),
 * its size of the same parity as `pivotExpandStroke`, so the sign's lines
 * run through its middle. `glyphs` is the label font at the zoom.
 */
export function pivotExpandButtonRect(
  cell: CellBox,
  indent: number,
  zoom: number,
  glyphs: LabelGlyphs,
  dpr = 1,
): CellBox {
  const snap = (value: number) => Math.round(value * dpr) / dpr;
  const stroke = Math.round(pivotExpandStroke(dpr, zoom) * dpr) % 2;
  const fit = Math.floor((cell.h - 2 * zoom) * dpr);
  let device_size = Math.max(
    Math.round(EXPAND_BUTTON_CAP_SCALE * glyphs.capHeight * dpr),
    Math.round(EXPAND_BUTTON_MIN_SIZE * zoom * dpr),
  );
  if (device_size % 2 !== stroke) device_size += 1;
  if (device_size > fit) device_size = fit % 2 === stroke ? fit : fit - 1;
  const size = Math.max(0, device_size) / dpr;
  const label = pivot_label_left(cell, indent, zoom);
  const right = label - snap(EXPAND_BUTTON_GAP_EM * glyphs.fontPx);
  const middle = cell.y + cell.h / 2 + glyphs.capMiddle;
  return {
    x: snap(Math.max(cell.x + zoom, right - size)),
    y: snap(middle - size / 2),
    w: size,
    h: size,
  };
}

/** Where the label of a pivot item with a +/- button starts: one indent level past `indent`. */
function pivot_label_left(cell: CellBox, indent: number, zoom: number): number {
  return cell.x + (CELL_PAD + (indent + 1) * INDENT_STEP) * zoom;
}

/**
 * Where a pointer presses a pivot item's +/- button, within its cell: with a
 * mouse, the button and a small margin around it; with a finger (`touch`),
 * the whole row's height from the cell's left gridline to the label, since
 * a box of a few pixels cannot be tapped.
 */
export function pivotExpandButtonHitRect(
  cell: CellBox,
  indent: number,
  zoom: number,
  glyphs: LabelGlyphs,
  touch = false,
): CellBox {
  const right_edge = cell.x + cell.w;
  if (touch) {
    const right = Math.min(right_edge, pivot_label_left(cell, indent, zoom));
    return { x: cell.x, y: cell.y, w: Math.max(0, right - cell.x), h: cell.h };
  }
  const button = pivotExpandButtonRect(cell, indent, zoom, glyphs);
  const margin = EXPAND_BUTTON_HIT_MARGIN * zoom;
  const left = Math.max(cell.x, button.x - margin);
  const top = Math.max(cell.y, button.y - margin);
  const right = Math.min(right_edge, button.x + button.w + margin);
  const bottom = Math.min(cell.y + cell.h, button.y + button.h + margin);
  return { x: left, y: top, w: Math.max(0, right - left), h: Math.max(0, bottom - top) };
}

/**
 * Where an AutoFilter header cell's text box ends at `zoom`:
 * `FILTER_TEXT_GAP` before the filter button, as Excel keeps header text clear
 * of the button. Text of every alignment lays out and clips in the box from
 * the cell's left edge to here, and the cell editor ends here too.
 */
export function filterTextRight(cell: CellBox, zoom: number): number {
  return filterButtonRect(cell, zoom).x - FILTER_TEXT_GAP * zoom;
}

const FONT_PX_RE = /(\d+(?:\.\d+)?)px/;
const FONT_WEIGHT_TOKEN_RE = /^(?:normal|bold|bolder|lighter|[1-9]\d{0,2}|1000)$/;
const FONT_STYLE_TOKEN_RE = /^(?:normal|italic|oblique)$/;
const FONT_ANGLE_TOKEN_RE = /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)(?:deg|grad|rad|turn)$/;

/** Gap between a top- or bottom-aligned text block and the cell edge, unzoomed. */
const VERTICAL_TEXT_PAD = 2;

/** A text line's height, in ems of its font size. */
const LINE_HEIGHT_EM = 1.2;

// Border dash patterns, hoisted so paint_borders allocates no array per cell.
const SOLID_DASH: number[] = [];
const DASHED_DASH: number[] = [4, 2];
const DOTTED_DASH: number[] = [1, 2];

/** Composite key stride for the per-frame merge map; column indices are < 2^20. */
export const MERGE_KEY_STRIDE = 0x100000;

/** Works against a main-thread or worker (OffscreenCanvas) 2D context. */
type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

/**
 * Build the per-frame merge lookup. Every covered cell of every merge that
 * intersects the painted window maps to its `MergeRect`, keyed
 * `row * MERGE_KEY_STRIDE + col`. Populating only the window bounds the map to
 * `merges × visible-cells`, so each painted cell finds its merge with one
 * `Map.get`. Returns `undefined` when there is nothing to cover (the fast path).
 */
function build_merge_map(
  merges: ReadonlyArray<MergeRect>,
  row_start: number,
  row_end: number,
  cols: readonly number[],
): Map<number, MergeRect> | undefined {
  if (merges.length === 0 || cols.length === 0) return undefined;

  const map = new Map<number, MergeRect>();
  for (const m of merges) {
    const r0 = Math.max(m.r0, row_start);
    const r1 = Math.min(m.r1, row_end - 1);
    if (r0 > r1) continue;

    for (let r = r0; r <= r1; r++) {
      const base = r * MERGE_KEY_STRIDE;
      for (const c of cols) {
        if (c >= m.c0 && c <= m.c1) map.set(base + c, m);
      }
    }
  }
  return map.size === 0 ? undefined : map;
}

/**
 * Total pixel height of a merged region's vertical span. With per-row geometry
 * the heights of the spanned rows are summed (rows outside the painted window
 * fall back to the uniform height); without geometry it is the uniform height
 * times the spanned row count.
 */
function merge_row_span_height(
  merge: MergeRect,
  window_start: number,
  window_row_count: number,
  row_heights: Float64Array | undefined,
  row_height: number,
): number {
  if (row_heights === undefined) {
    return (merge.r1 - merge.r0 + 1) * row_height;
  }

  let total = 0;
  for (let row = merge.r0; row <= merge.r1; row++) {
    const index = row - window_start;
    const inside_window = index >= 0 && index < window_row_count;
    total += inside_window ? row_heights[index]! : row_height;
  }
  return total;
}

/** Cached cumulative edges keyed by columns-array identity (see `column_edges`). */
const column_edges_cache = new WeakMap<RenderLayout["columns"], number[]>();

/** Cumulative left edges per visible column; `colX[c+1] - colX[c]` is its width. */
function column_edges(layout: RenderLayout): number[] {
  const columns = layout.columns;
  const cached = column_edges_cache.get(columns);
  if (cached !== undefined) return cached;

  const col_x: number[] = new Array(columns.length + 1);
  col_x[0] = 0;
  for (let c = 0; c < columns.length; c++) {
    col_x[c + 1] = col_x[c]! + columns[c]!.width;
  }
  column_edges_cache.set(columns, col_x);
  return col_x;
}

/**
 * Put `family` in front of the font string's family list. The theme families
 * stay as fallbacks, so a family the browser lacks renders in the theme font.
 * `family` is validated (see cell-style-fields.ts) to need only quoting.
 */
function with_font_family(font: string, family: string): string {
  const size_match = FONT_PX_RE.exec(font);
  if (!size_match || size_match.index === undefined) return font;
  const from_size = font.slice(size_match.index);
  const size_token = /^\S+/.exec(from_size)?.[0] ?? from_size;
  const theme_families = from_size.slice(size_token.length).trim();
  const families = theme_families ? `"${family}", ${theme_families}` : `"${family}"`;
  return `${font.slice(0, size_match.index)}${size_token} ${families}`;
}

/**
 * Text whose first letter is in a right-to-left script. Excel's Context
 * reading order takes a cell's direction from its first strong character;
 * digits, spaces and punctuation are weak and skipped.
 */
const RIGHT_TO_LEFT_START =
  /^\P{L}*[\p{Script=Hebrew}\p{Script=Arabic}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}\p{Script=Samaritan}\p{Script=Mandaic}\p{Script=Adlam}]/u;

/**
 * The alignment that shows at the same screen side once a frame is mirrored.
 * The others are laid out by excel-text-layout.ts, which paints in the
 * cell's own unmirrored space.
 */
const MIRRORED_ALIGN: Readonly<Record<CellAlign, CellAlign>> = {
  left: "right",
  center: "center",
  right: "left",
  fill: "fill",
  justify: "justify",
  centerAcrossSelection: "centerAcrossSelection",
  distributed: "distributed",
};

/**
 * The screen side a cell's text sits at, the same on a right-to-left sheet:
 * its own alignment, else Excel's General rule. General centres logical
 * values, puts numbers (dates included, whatever the column type, and every
 * value of a number or currency column) at the right, and aligns text by its
 * own direction: left-to-right text left, right-to-left text right
 * (verified in Excel 16.0.20625).
 */
export function cellAlign(
  style: Pick<CellStyle, "align">,
  value: CellScalar,
  type: CellFormat | undefined,
): CellAlign {
  if (style.align !== undefined) return style.align;
  if (typeof value === "boolean") return "center";
  if (typeof value === "number" || type === "number" || type === "currency") return "right";
  return typeof value === "string" && RIGHT_TO_LEFT_START.test(value) ? "right" : "left";
}

/**
 * The canvas font of a cell style: the theme font with the style's weight,
 * slant, size (times `zoom`) and family. A style that sets none of them gets
 * `theme.font` itself. `cache` keeps one result per distinct style.
 */
export function fontFor(
  theme: Theme,
  style: Pick<CellStyle, "bold" | "italic" | "fontSize" | "fontFamily">,
  zoom = 1,
  cache?: Map<string, string>,
): string {
  if (
    !style.bold &&
    !style.italic &&
    style.fontSize === undefined &&
    style.fontFamily === undefined
  ) {
    return theme.font;
  }

  const size = style.fontSize === undefined ? undefined : style.fontSize * zoom;
  const key = `${style.italic ? 1 : 0}:${style.bold ? 1 : 0}:${size ?? ""}:${style.fontFamily ?? ""}`;
  const cached = cache?.get(key);
  if (cached !== undefined) return cached;

  const sized = size === undefined ? theme.font : theme.font.replace(FONT_PX_RE, `${size}px`);
  const base = style.fontFamily === undefined ? sized : with_font_family(sized, style.fontFamily);
  const size_match = FONT_PX_RE.exec(base);
  if (!size_match || size_match.index === undefined) return base;

  const prefix = base.slice(0, size_match.index).trim().split(/\s+/).filter(Boolean);
  const theme_weight = prefix.find(
    (token) => FONT_WEIGHT_TOKEN_RE.test(token) && token !== "normal",
  );
  const theme_style = prefix.find((token) => FONT_STYLE_TOKEN_RE.test(token) && token !== "normal");
  const theme_style_index = theme_style === undefined ? -1 : prefix.indexOf(theme_style);
  const retained_prefix = prefix.filter(
    (token, index) =>
      !FONT_WEIGHT_TOKEN_RE.test(token) &&
      !FONT_STYLE_TOKEN_RE.test(token) &&
      !(
        style.italic &&
        theme_style === "oblique" &&
        index === theme_style_index + 1 &&
        FONT_ANGLE_TOKEN_RE.test(token)
      ),
  );

  const font = [
    ...(style.italic ? ["italic"] : theme_style ? [theme_style] : []),
    ...retained_prefix,
    ...(style.bold ? ["bold"] : theme_weight && theme_weight !== "normal" ? [theme_weight] : []),
    base.slice(size_match.index),
  ].join(" ");
  cache?.set(key, font);
  return font;
}

/** First probe length for a paragraph's first line; later lines start from the previous line's length. */
const FIRST_LINE_GUESS = 16;
const WHITESPACE = /\s/;
/**
 * Below U+0300 every code unit is a whole grapheme. From there on, combining
 * marks, surrogate pairs, ZWJ sequences and Indic clusters span several.
 */
const MAY_HAVE_CLUSTERS = /[\u0300-\uffff]/;
let grapheme_segmenter: Intl.Segmenter | undefined;

/**
 * Break units of one paragraph: graphemes, or plain code units when they
 * coincide (no segmentation, no allocation). Graphemes are segmented only as
 * far as the layout has asked, plus one, so a cell that draws a few lines of a
 * long paragraph never segments the rest of it.
 */
class BreakUnits {
  /** End offset of each grapheme segmented so far; unused for plain code units. */
  private readonly ends: number[] = [];
  private segments: Iterator<Intl.SegmentData> | undefined;
  private is_clustered = false;
  /** Units known to exist. Exact once `segments` is undefined. */
  private known = 0;

  /** Starts on `paragraph`, reusing the offset buffer of the previous one. */
  reset(paragraph: string): void {
    this.ends.length = 0;
    this.is_clustered = MAY_HAVE_CLUSTERS.test(paragraph);
    if (this.is_clustered) {
      grapheme_segmenter ??= new Intl.Segmenter(undefined, { granularity: "grapheme" });
      this.segments = grapheme_segmenter.segment(paragraph)[Symbol.iterator]();
      this.known = 0;
    } else {
      this.segments = undefined;
      this.known = paragraph.length;
    }
  }

  /**
   * `unit`, or the last unit when the paragraph has fewer. Segments one unit
   * past it, so {@link isLast} is exact for the result.
   */
  clamp(unit: number): number {
    while (this.segments !== undefined && this.known <= unit + 1) {
      const next = this.segments.next();
      if (next.done === true) {
        this.segments = undefined;
        break;
      }
      this.ends.push(next.value.index + next.value.segment.length);
      this.known += 1;
    }
    return Math.min(unit, this.known - 1);
  }

  /** Whether the paragraph has `unit`; segments up to it. */
  has(unit: number): boolean {
    return this.clamp(unit) === unit;
  }

  /** Whether `unit`, already returned by {@link clamp}, ends the paragraph. */
  isLast(unit: number): boolean {
    return this.segments === undefined && unit === this.known - 1;
  }

  /** End offset of `unit`, already returned by {@link clamp}. */
  endOf(unit: number): number {
    return this.is_clustered ? (this.ends[unit] ?? 0) : unit + 1;
  }
}

/**
 * Wrapped-only line layout; the ordinary single-line path never calls this.
 * `max_lines` bounds the work for cells whose block cannot fit: the caller only
 * draws lines that fit the cell height, so generating more than
 * `floor(height / lineHeight) + 1` lines cannot change the pixels. A result
 * whose length reaches `max_lines` therefore means "more lines exist".
 *
 * Lines break between graphemes, never inside an emoji or a cluster. Inside
 * a cluster a prefix can be wider than the whole (a half-built ZWJ sequence),
 * but across graphemes width grows with length, so each break is found by
 * search instead of measuring every prefix, which would cost L measurements
 * of growing strings for a line of L characters. Joining scripts such as Arabic can
 * shrink slightly when a letter takes its final form; there the search may
 * pick a different break than a scan would, but every line it picks fits.
 * The search gallops forward from the previous line's length, then bisects,
 * so measured text stays close to one line long however long the paragraph is.
 */
function layout_text_lines_into(
  ctx: Ctx,
  text: string,
  width: number,
  max_lines: number,
  lines: string[],
): string[] {
  const limit = Math.max(1, max_lines);
  const units = new BreakUnits();

  for (const paragraph of text.split("\n")) {
    if (lines.length >= limit) break;
    if (paragraph === "") {
      lines.push("");
      continue;
    }

    units.reset(paragraph);
    let first = 0;
    let start = 0;
    let guess = FIRST_LINE_GUESS;
    const overflows = (unit: number): boolean =>
      ctx.measureText(paragraph.slice(start, units.endOf(unit))).width > width;

    while (lines.length < limit && units.has(first)) {
      // Gallop: grow the probe until it overflows or the paragraph ends.
      let fits = first - 1;
      let over = -1;
      for (let step = guess; ; step *= 2) {
        const probe = units.clamp(fits + step);
        if (overflows(probe)) {
          over = probe;
          break;
        }
        fits = probe;
        if (units.isLast(probe)) break;
      }
      if (over === -1) {
        lines.push(paragraph.slice(start));
        break;
      }

      // Bisect for the first unit that does not fit.
      let low = fits + 1;
      let high = over;
      while (low < high) {
        const mid = (low + high) >>> 1;
        if (overflows(mid)) high = mid;
        else low = mid + 1;
      }
      const overflow_unit = low;

      // A first unit too wide for the cell still gets a line of its own.
      // Otherwise break after the last whitespace up to the overflowing unit
      // (it may be that whitespace), or mid-word just before it.
      let last = first;
      if (overflow_unit > first) {
        last = overflow_unit - 1;
        for (let unit = overflow_unit; unit >= first; unit--) {
          if (WHITESPACE.test(paragraph[units.endOf(unit) - 1] ?? "")) {
            last = unit;
            break;
          }
        }
      }

      const end = units.endOf(last);
      lines.push(paragraph.slice(start, end));
      guess = last - first + 1;
      first = last + 1;
      start = end;
    }
  }
  return lines;
}

/** Full wrapped layout for callers that need every line, such as auto row height. */
export function layoutTextLines(ctx: Ctx, text: string, width: number): string[] {
  return layout_text_lines_into(ctx, text, width, Number.POSITIVE_INFINITY, []);
}

/**
 * Top edge of a text block `block_height` tall inside a cell at `y` of height
 * `h`. A block taller than the cell is top-anchored whatever the alignment, so
 * its first lines stay readable.
 */
function text_block_top(
  vertical_align: CellVerticalAlign | undefined,
  y: number,
  h: number,
  block_height: number,
  zoom: number,
): number {
  const free = h - block_height;
  if (free <= 0) return y;
  const pad = Math.min(VERTICAL_TEXT_PAD * zoom, free / 2);
  if (vertical_align === "top") return y + pad;
  if (vertical_align === "bottom") return y + free - pad;
  return y + free / 2;
}

/**
 * Draw horizontally-aligned text inside a cell or header rect. `cy` is the
 * vertical center (baseline is "middle"). Deliberately omit Canvas's
 * `maxWidth`: browsers satisfy it by horizontally distorting glyphs.
 */
function fill_aligned_text(
  ctx: Ctx,
  text: string,
  align: CellAlign,
  x: number,
  w: number,
  cy: number,
  pad: number,
  mirror_dpr: number,
): void {
  const side = align === "right" ? "right" : align === "center" ? "center" : "left";
  const anchor = side === "right" ? x + w - pad : side === "center" ? x + w / 2 : x + pad;
  if (mirror_dpr === 0) {
    ctx.textAlign = side;
    ctx.fillText(text, anchor, cy);
    return;
  }

  // A frame the screen mirrors draws its text mirrored about the anchor, so
  // it reads as usual over the same box.
  ctx.textAlign = side === "right" ? "left" : side === "left" ? "right" : "center";
  ctx.setTransform(-mirror_dpr, 0, 0, mirror_dpr, 2 * anchor * mirror_dpr, 0);
  ctx.fillText(text, anchor, cy);
  ctx.setTransform(mirror_dpr, 0, 0, mirror_dpr, 0, 0);
}

/** Below the "middle" text origin, in ems: Excel's underline, and its lower accounting underline. */
const UNDERLINE_EM = 0.4;
const ACCOUNTING_UNDERLINE_EM = 0.6;
/** From one line of a double underline to the other, in CSS pixels. */
const DOUBLE_UNDERLINE_GAP = 2;

/**
 * Draw underline and/or strikethrough for a drawn text run. Called only when the
 * resolved style requests a decoration, so the `measureText` and regex cost stay
 * off the undecorated hot path. Each line is a 1px filled rect spanning the glyph
 * run and reuses the current fill (already set to the text color by the caller).
 * Excel's accounting underlines sit lower and span the cell's width between its
 * paddings, or only the run under a number (`numeric`, verified in Excel
 * 16.0.20625); the double ones draw two lines.
 */
function paint_text_decoration(
  ctx: Ctx,
  style: CellStyle,
  text: string,
  align: CellAlign,
  x: number,
  w: number,
  cy: number,
  font_px: number,
  pad: number,
  numeric = false,
): void {
  const run_width = ctx.measureText(text).width;
  if (run_width <= 0) return;
  let left: number;
  if (align === "right") left = x + w - pad - run_width;
  else if (align === "center") left = x + w / 2 - run_width / 2;
  else left = x + pad;
  const span = numeric ? { left, width: run_width } : { left: x + pad, width: w - pad * 2 };
  paint_decoration_run(ctx, style, left, run_width, cy, font_px, span);
}

/**
 * Underline and strikethrough of a run `run_width` wide from `left`, on the line
 * at `cy`. Accounting underlines span the cell's text area, `span`, not the run.
 */
function paint_decoration_run(
  ctx: Ctx,
  style: CellStyle,
  left: number,
  run_width: number,
  cy: number,
  font_px: number,
  span: { left: number; width: number },
): void {
  const effective_font_px = font_px || 12;

  const underline = style.underline;
  if (underline) {
    const accounting = underline === "singleAccounting" || underline === "doubleAccounting";
    const line_left = accounting ? span.left : left;
    const line_width = accounting ? span.width : run_width;
    // Just under the baseline, which sits ~0.4em below the "middle" text origin.
    const line_y = Math.round(
      cy + effective_font_px * (accounting ? ACCOUNTING_UNDERLINE_EM : UNDERLINE_EM),
    );
    ctx.fillRect(line_left, line_y, line_width, 1);
    if (underline === "double" || underline === "doubleAccounting") {
      ctx.fillRect(line_left, line_y + DOUBLE_UNDERLINE_GAP, line_width, 1);
    }
  }

  if (style.strikethrough) {
    // Through the run's visual middle (≈ the "middle" baseline origin at `cy`).
    ctx.fillRect(left, Math.round(cy), run_width, 1);
  }
}

/** Where a cell's single-line text spills into its neighbours, in canvas px. */
interface TextSpan {
  readonly top: number;
  readonly bottom: number;
  readonly left: number;
  readonly right: number;
}

/**
 * Per-frame guard state: `ctx.font`/`ctx.fillStyle` writes are surprisingly
 * costly on canvas backends, so paint routines assign only when the string
 * actually changes and record the last applied value here.
 */
interface PaintState {
  lastFont: string;
  lastFill: string;
  measuredFont: string;
  digitWidth: number;
  hashWidth: number;
  fontCache: Map<string, string>;
  /** Automatic text colour per explicit cell fill, for this frame's theme. */
  cellTextOnFill: Map<string, string>;
  /** Automatic text colour per explicit header fill, for this frame's theme. */
  headerTextOnFill: Map<string, string>;
  /** Text that spills across column edges this frame; no gridline is drawn under it. */
  textSpans: TextSpan[];
  /**
   * The frame's border lines, as x0, y0, x1, y1 runs per border side; equal
   * sides share one object, so a frame strokes each kind of line once.
   */
  borders: Map<CellBorder, number[]>;
  /** What excel-text-layout.ts needs from this frame; made by the first cell that uses it. */
  textFrame: TextFrame | undefined;
  /** The device pixel ratio when the screen mirrors this frame (a right-to-left sheet), else 0. */
  mirrorDpr: number;
}

function apply_font(ctx: Ctx, state: PaintState, font: string): void {
  if (state.lastFont !== font) {
    ctx.font = font;
    state.lastFont = font;
  }
}

function apply_fill(ctx: Ctx, state: PaintState, fill: string): void {
  if (state.lastFill !== fill) {
    ctx.fillStyle = fill;
    state.lastFill = fill;
  }
}

/**
 * Automatic text colour on an explicit fill, chosen by contrast against it and
 * computed once per distinct fill a frame paints. Resolving a named colour
 * goes through `ctx.fillStyle`, so the applied fill is forgotten afterwards.
 */
function text_on_fill(
  ctx: Ctx,
  state: PaintState,
  cache: Map<string, string>,
  fill: string,
  foreground: string,
  background: string,
): string {
  let color = cache.get(fill);
  if (color === undefined) {
    color = automaticTextColor(fill, foreground, background, ctx);
    state.lastFill = "";
    cache.set(fill, color);
  }
  return color;
}

export interface PaintDamage {
  x: number;
  y: number;
  w: number;
  h: number;
  /**
   * The side of a scroll blit's exposed strip that meets the shifted pixels.
   * A border on a cell edge at that seam is a stroke the shift cut in half,
   * so a frame with borders grows the strip past it (`grown_strip`).
   */
  seam?: "left" | "right" | "top" | "bottom";
}

/** Whether `value` is an empty cell, through which text spills. */
function empty_value(value: CellScalar | undefined): boolean {
  return value === null || value === "" || value === undefined;
}

/**
 * Whether a frame of `view` can be shifted sideways and still match a full
 * repaint. Text spills only through the empty cells of the painted window, so
 * a text cell beside an empty one may paint differently once the window has
 * moved, as may text centered across a selection; such frames repaint in
 * full. Borders shift with their cells; the strip a shift exposes grows past
 * its seam to repaint the strokes on it.
 */
export function sidewaysBlitSafe(view: VisibleWindowView, layout: RenderLayout): boolean {
  for (const style of view.styles) if (style.align === "centerAcrossSelection") return false;
  for (const col of view.cols) {
    if (layout.columns[col]?.cellStyle?.align === "centerAcrossSelection") return false;
  }
  const n_cols = view.cols.length;
  for (let index = 0; index < view.values.length; index++) {
    const value = view.values[index];
    if (typeof value !== "string" || value === "") continue;
    const cj = index % n_cols;
    const col = view.cols[cj] ?? -1;
    const left_spill =
      cj > 0 && view.cols[cj - 1] === col - 1 && empty_value(view.values[index - 1]);
    const right_spill =
      cj < n_cols - 1 && view.cols[cj + 1] === col + 1 && empty_value(view.values[index + 1]);
    if (left_spill || right_spill) return false;
  }
  return true;
}

/**
 * Shift the last frame's pixels by a scroll along one axis and return the
 * strip the scroll exposed, which is all the frame then has to paint. A
 * vertical scroll moves the body below the header; a sideways scroll moves
 * the header and the body right of the row gutter, and only when
 * `sidewaysSafe` ({@link sidewaysBlitSafe}) holds for both frames. `pane`
 * keeps the shift inside one pane's clip, for a pane that scrolls on its own.
 * `undefined` when nothing can be reused: the first frame, changed content or
 * size, a scroll on both axes, or a shift of a fraction of a device pixel.
 */
export function blitScroll(
  ctx: Ctx,
  canvas: HTMLCanvasElement | OffscreenCanvas,
  theme: Theme,
  prev: Viewport | null,
  viewport: Viewport,
  dpr: number,
  lastDpr: number,
  sidewaysSafe: boolean,
  pane?: PaintDamage,
): PaintDamage | undefined {
  if (!prev) return undefined;
  if (prev.contentRevision === undefined || viewport.contentRevision === undefined)
    return undefined;
  if (prev.contentRevision !== viewport.contentRevision) return undefined;
  if (prev.width !== viewport.width || prev.height !== viewport.height) return undefined;
  if (lastDpr !== dpr) return undefined;
  const rows_moved = prev.scrollTop !== viewport.scrollTop;
  const columns_moved = prev.scrollLeft !== viewport.scrollLeft;
  if (rows_moved === columns_moved) return undefined;
  if (columns_moved && !sidewaysSafe) return undefined;

  // Blit only exact device-pixel shifts. A fractional shift would copy pixels
  // rounded to the nearest device pixel while the exposed strip repaints at
  // the true offset - each touchpad scroll then strands sub-pixel-shifted
  // stale glyph slices that accumulate into visible ghosting.
  const delta_device = rows_moved
    ? (viewport.scrollTop - prev.scrollTop) * dpr
    : (viewport.scrollLeft - prev.scrollLeft) * dpr;
  const delta_px = Math.round(delta_device);
  if (Math.abs(delta_device - delta_px) > 0.001) return undefined;
  const shift = { deltaPx: delta_px, dpr };
  const left = pane?.x ?? 0;
  const top = pane?.y ?? 0;
  const right = pane ? pane.x + pane.w : viewport.width;
  const bottom = pane ? pane.y + pane.h : viewport.height;
  return rows_moved
    ? blit_rows(ctx, canvas, { left, top: Math.max(top, theme.headerHeight), right, bottom }, shift)
    : blit_columns(
        ctx,
        canvas,
        { left: Math.max(left, theme.rowHeaderWidth), top, right, bottom },
        shift,
      );
}

/** A whole device-pixel scroll shift, and the canvas's device pixel ratio. */
interface PixelShift {
  deltaPx: number;
  dpr: number;
}

/** The part of the canvas a scroll moves, by its edges in CSS pixels. */
interface BlitRegion {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** {@link blitScroll} along the rows: the body below the header moves. */
function blit_rows(
  ctx: Ctx,
  canvas: HTMLCanvasElement | OffscreenCanvas,
  region: BlitRegion,
  { deltaPx: delta_px, dpr }: PixelShift,
): PaintDamage | undefined {
  if (region.bottom - region.top <= 0) return undefined;
  const top_px = Math.round(region.top * dpr);
  const left_px = Math.round(region.left * dpr);
  const width_px = Math.round(region.right * dpr) - left_px;
  const body_h_px = Math.round(region.bottom * dpr) - top_px;
  const shift_px = Math.abs(delta_px);
  if (shift_px === 0 || shift_px >= body_h_px) return undefined;

  const copy_h = body_h_px - shift_px;
  const width = region.right - region.left;
  ctx.setTransform(1, 0, 0, 1, 0, 0);

  if (delta_px > 0) {
    ctx.drawImage(
      canvas,
      left_px,
      top_px + shift_px,
      width_px,
      copy_h,
      left_px,
      top_px,
      width_px,
      copy_h,
    );
    return {
      x: region.left,
      y: region.bottom - shift_px / dpr,
      w: width,
      h: shift_px / dpr,
      seam: "top",
    };
  }

  ctx.drawImage(
    canvas,
    left_px,
    top_px,
    width_px,
    copy_h,
    left_px,
    top_px + shift_px,
    width_px,
    copy_h,
  );
  return { x: region.left, y: region.top, w: width, h: shift_px / dpr, seam: "bottom" };
}

/** {@link blitScroll} along the columns: the header and body right of the gutter move. */
function blit_columns(
  ctx: Ctx,
  canvas: HTMLCanvasElement | OffscreenCanvas,
  region: BlitRegion,
  { deltaPx: delta_px, dpr }: PixelShift,
): PaintDamage | undefined {
  if (region.right - region.left <= 0) return undefined;
  const left_px = Math.round(region.left * dpr);
  const top_px = Math.round(region.top * dpr);
  const height_px = Math.round(region.bottom * dpr) - top_px;
  const body_w_px = Math.round(region.right * dpr) - left_px;
  const shift_px = Math.abs(delta_px);
  if (shift_px === 0 || shift_px >= body_w_px) return undefined;

  const copy_w = body_w_px - shift_px;
  const height = region.bottom - region.top;
  ctx.setTransform(1, 0, 0, 1, 0, 0);

  if (delta_px > 0) {
    ctx.drawImage(
      canvas,
      left_px + shift_px,
      top_px,
      copy_w,
      height_px,
      left_px,
      top_px,
      copy_w,
      height_px,
    );
    return {
      x: region.right - shift_px / dpr,
      y: region.top,
      w: shift_px / dpr,
      h: height,
      seam: "left",
    };
  }

  ctx.drawImage(
    canvas,
    left_px,
    top_px,
    copy_w,
    height_px,
    left_px + shift_px,
    top_px,
    copy_w,
    height_px,
  );
  return { x: region.left, y: region.top, w: shift_px / dpr, h: height, seam: "right" };
}

/** What one pane painted last: its scrolls and clip, and the frame's content and size. */
export interface PaneFrame {
  readonly viewport: Viewport;
  readonly clip: PaintDamage;
  readonly dpr: number;
  readonly sidewaysSafe: boolean;
}

/**
 * The strip a pane must paint now (`viewport`, `clip`), and whether it must
 * paint at all: `null` when the pane would paint the pixels it painted last
 * (`last`: same content, size, clip and scroll), else what it must paint, a
 * strip once its pixels moved with a scroll on one axis (see
 * {@link blitScroll}) or `undefined` for the whole pane. Panes move pixels
 * only when `canMove`: lines drawn over the boundaries of frozen panes
 * overlap the panes' edges, and a shift would carry them into the cells.
 */
export function paneDamage(
  ctx: Ctx,
  canvas: HTMLCanvasElement | OffscreenCanvas,
  theme: Theme,
  last: PaneFrame | undefined,
  next: PaneFrame,
  canMove: boolean,
): PaintDamage | undefined | null {
  if (!last) return undefined;
  const { clip } = next;
  const same_frame =
    last.dpr === next.dpr &&
    last.clip.x === clip.x &&
    last.clip.y === clip.y &&
    last.clip.w === clip.w &&
    last.clip.h === clip.h &&
    last.viewport.width === next.viewport.width &&
    last.viewport.height === next.viewport.height &&
    last.viewport.contentRevision !== undefined &&
    last.viewport.contentRevision === next.viewport.contentRevision;
  if (!same_frame) return undefined;
  if (
    last.viewport.scrollTop === next.viewport.scrollTop &&
    last.viewport.scrollLeft === next.viewport.scrollLeft
  ) {
    return null;
  }
  if (!canMove) return undefined;
  return blitScroll(
    ctx,
    canvas,
    theme,
    last.viewport,
    next.viewport,
    next.dpr,
    last.dpr,
    last.sidewaysSafe && next.sidewaysSafe,
    clip,
  );
}

/** Solid lines on the freeze boundaries, drawn over the pane seams (Sheets-style). */
export function paintFreezeDivider(
  ctx: Ctx,
  theme: Theme,
  viewport: { width: number; height: number },
  dpr: number,
  divider: { x: number | null; y: number | null },
): void {
  if (divider.x === null && divider.y === null) return;

  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.strokeStyle = theme.headerFg;
  ctx.lineWidth = 2;
  ctx.beginPath();
  if (divider.y !== null) {
    ctx.moveTo(0, divider.y);
    ctx.lineTo(viewport.width, divider.y);
  }
  if (divider.x !== null) {
    ctx.moveTo(divider.x, 0);
    ctx.lineTo(divider.x, viewport.height);
  }
  ctx.stroke();
}

/**
 * How far a border stroke reaches past the cell edge it is drawn on: half of
 * the widest border (3 px) and a pixel of anti-aliasing, rounded up.
 */
const BORDER_REACH = 2;

/** Whether any cell of `view` draws a border. */
function frame_has_borders(view: VisibleWindowView, layout: RenderLayout): boolean {
  for (const style of view.styles) if (style.border) return true;
  for (const col of view.cols) if (layout.columns[col]?.cellStyle?.border) return true;
  return false;
}

/** The frame geometry `grown_strip` places cell edges with. */
interface StripGeometry {
  view: VisibleWindowView;
  col_x: readonly number[];
  scroll_left: number;
  scroll_top: number;
  g: number;
  header_height: number;
  row_height: number;
  row_tops: ArrayLike<number> | undefined;
  row_heights: ArrayLike<number> | undefined;
  width: number;
  height: number;
}

/**
 * A scroll blit's strip grown past its seam to a cell edge that no stroke on
 * the seam reaches, with `BORDER_REACH` to spare on both sides. The shift
 * copied pixels that the last frame painted with the seam at the canvas or
 * gutter edge, where a border on it was half clipped; the grown strip
 * repaints those strokes whole, and every cell it crosses, so it matches a
 * full repaint. Without such an edge the strip grows to the whole body.
 */
function grown_strip(
  strip: PaintDamage,
  seam: NonNullable<PaintDamage["seam"]>,
  geometry: StripGeometry,
): PaintDamage {
  const { view, col_x, scroll_left, scroll_top, g, header_height, row_height } = geometry;
  const edges: number[] = [];
  if (seam === "left" || seam === "right") {
    for (const col of view.cols) {
      edges.push(col_x[col]! - scroll_left + g, col_x[col + 1]! - scroll_left + g);
    }
  } else {
    for (let ri = 0; ri < view.rows.end - view.rows.start; ri++) {
      const row = view.rows.start + ri;
      const top =
        header_height +
        (geometry.row_tops !== undefined ? geometry.row_tops[ri]! : row * row_height) -
        scroll_top;
      edges.push(top, top + (geometry.row_heights?.[ri] ?? row_height));
    }
  }
  switch (seam) {
    case "left": {
      let x = g;
      for (const edge of edges) {
        if (edge + BORDER_REACH <= strip.x - BORDER_REACH) x = Math.max(x, edge + BORDER_REACH);
      }
      return { ...strip, x, w: strip.x + strip.w - x };
    }
    case "right": {
      let right = geometry.width;
      for (const edge of edges) {
        if (edge - BORDER_REACH >= strip.x + strip.w + BORDER_REACH) {
          right = Math.min(right, edge - BORDER_REACH);
        }
      }
      return { ...strip, w: right - strip.x };
    }
    case "top": {
      let y = header_height;
      for (const edge of edges) {
        if (edge + BORDER_REACH <= strip.y - BORDER_REACH) y = Math.max(y, edge + BORDER_REACH);
      }
      return { ...strip, y, h: strip.y + strip.h - y };
    }
    case "bottom": {
      let bottom = geometry.height;
      for (const edge of edges) {
        if (edge - BORDER_REACH >= strip.y + strip.h + BORDER_REACH) {
          bottom = Math.min(bottom, edge - BORDER_REACH);
        }
      }
      return { ...strip, h: bottom - strip.y };
    }
  }
}

/**
 * Paint one visible window. Shared by the main-thread `CanvasRenderer` and the
 * worker backend. `renderers` is empty in the worker (custom cell renderers are
 * functions and cannot cross the worker boundary).
 *
 * `pane` clips the whole pass to one frozen-pane rectangle: the same code path
 * paints the corner/top/left/body panes of a frozen sheet, each with its own
 * scroll offsets in `viewport`, and the clip discards everything outside its
 * slice (including the header band/gutter segments other panes own).
 */
export function paintFrame(
  ctx: Ctx,
  view: VisibleWindowView,
  layout: RenderLayout,
  theme: Theme,
  viewport: Viewport,
  dpr: number,
  renderers: ReadonlyMap<string, CellRenderer>,
  blit_damage?: PaintDamage,
  pane?: PaintDamage,
): void {
  const {
    width,
    height,
    scrollTop: scroll_top,
    scrollLeft: scroll_left,
    rowTops: row_tops,
    rowHeights: row_heights,
    rowNumbers: row_numbers,
    filteredRows: filtered_rows,
    filterHeaders: filter_headers,
  } = viewport;
  const { rowHeight: row_height, headerHeight: header_height } = theme;
  const col_x = column_edges(layout);
  const g = theme.rowHeaderWidth;
  const damage =
    blit_damage?.seam !== undefined && frame_has_borders(view, layout)
      ? grown_strip(blit_damage, blit_damage.seam, {
          view,
          col_x,
          scroll_left,
          scroll_top,
          g,
          header_height,
          row_height,
          row_tops,
          row_heights,
          width,
          height,
        })
      : blit_damage;

  const state: PaintState = {
    lastFont: "",
    lastFill: "",
    measuredFont: "",
    digitWidth: 0,
    hashWidth: 0,
    fontCache: new Map(),
    cellTextOnFill: new Map(),
    headerTextOnFill: new Map(),
    textSpans: [],
    borders: new Map(),
    textFrame: undefined,
    mirrorDpr: layout.rightToLeft ? dpr : 0,
  };

  const style_cache = new Map<number, CellStyle>();
  const style_stride = view.styles.length || 1;
  const merges = layout.merges;
  const merge_index = merges === undefined ? undefined : prepareMergeIndex(merges);
  const visible_merges =
    merge_index === undefined
      ? undefined
      : intersectingMerges(merge_index, view.rows.start, view.rows.end, view.cols);
  let minimum_visible_column = view.cols[0] ?? 0;
  let maximum_visible_column = view.cols[0] ?? -1;
  for (let index = 1; index < view.cols.length; index++) {
    minimum_visible_column = Math.min(minimum_visible_column, view.cols[index]!);
    maximum_visible_column = Math.max(maximum_visible_column, view.cols[index]!);
  }

  const merge_map =
    visible_merges === undefined
      ? undefined
      : build_merge_map(visible_merges, view.rows.start, view.rows.end, view.cols);

  // Center Across Selection is rare, so the cells look for it only in a frame
  // whose styles have it.
  let centers_across = view.styles.some((style) => style.align === "centerAcrossSelection");
  for (const col of view.cols) {
    if (layout.columns[col]?.cellStyle?.align === "centerAcrossSelection") centers_across = true;
  }

  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.save();
  if (pane) {
    ctx.beginPath();
    ctx.rect(pane.x, pane.y, pane.w, pane.h);
    ctx.clip();
  }

  if (damage) {
    ctx.beginPath();
    ctx.rect(damage.x, damage.y, damage.w, damage.h);
    ctx.clip();
  }

  ctx.textBaseline = "middle";
  apply_font(ctx, state, theme.font);

  apply_fill(ctx, state, theme.bg);
  if (damage) ctx.fillRect(damage.x, damage.y, damage.w, damage.h);
  else if (pane) ctx.fillRect(pane.x, pane.y, pane.w, pane.h);
  else ctx.fillRect(0, 0, width, height);

  const n_cols = view.cols.length;
  const n_rows = view.rows.end - view.rows.start;
  const clip_top = Math.max(damage ? damage.y : 0, pane ? pane.y : 0);
  const clip_bottom = Math.min(
    damage ? damage.y + damage.h : height,
    pane ? pane.y + pane.h : height,
  );
  const paint_top = Math.max(header_height, clip_top);
  const paint_bottom = Math.min(height, clip_bottom);
  // A sideways blit leaves a strip of columns to paint; cells, headers and the
  // row gutter outside it are skipped, not painted under the clip.
  const paint_left = Math.max(damage ? damage.x : 0, pane ? pane.x : 0);
  const paint_right = Math.min(
    damage ? damage.x + damage.w : width,
    pane ? pane.x + pane.w : width,
  );

  // Each row paints in two passes: the fills of its cells, a run of equal
  // fills side by side as one rectangle, and then their text. A frame then
  // switches the fill colour once a run, not twice a cell.
  const job_value: CellScalar[] = new Array(n_cols);
  const job_style: CellStyle[] = new Array(n_cols);
  const job_text_right: (number | undefined)[] = new Array(n_cols);
  const job_col = new Int32Array(n_cols);
  const job_error = new Uint8Array(n_cols);
  const job_geometry = new Float64Array(n_cols * 6);
  ctx.save();
  ctx.beginPath();
  ctx.rect(g, header_height, Math.max(0, width - g), Math.max(0, height - header_height));
  ctx.clip();
  for (let ri = 0; ri < n_rows; ri++) {
    const row = view.rows.start + ri;
    const row_top = row_tops !== undefined ? row_tops[ri]! : row * row_height;
    const row_h = row_heights !== undefined ? row_heights[ri]! : row_height;
    const y = header_height + row_top - scroll_top;
    if (y + row_h <= paint_top || y >= paint_bottom) continue;
    let jobs = 0;
    for (let cj = 0; cj < n_cols; cj++) {
      const col = view.cols[cj]!;
      const x = col_x[col]! - scroll_left + g;
      const w = col_x[col + 1]! - col_x[col]!;
      if (x + w <= g || x >= width) continue;
      const merge =
        merge_map !== undefined ? merge_map.get(row * MERGE_KEY_STRIDE + col) : undefined;
      if (merge && (merge.r0 !== row || merge.c0 !== col)) continue; // covered by a merge
      const cw = merge ? col_x[merge.c1 + 1]! - col_x[merge.c0]! : w;
      const ch = merge
        ? merge_row_span_height(merge, view.rows.start, n_rows, row_heights, row_height)
        : row_h;
      const i = ri * n_cols + cj;
      const value = view.values[i] ?? null;
      // An error value keeps its cell, as a number does (Excel 16.0.20625).
      const error = (view.stringLocalIds?.[i] ?? -1) >= 0;
      const style_id = view.styleIds[i]!;
      const style = view.styles[style_id] ?? EMPTY_STYLE;
      // A header cell with a filter button (an AutoFilter's or a pivot
      // field's) lays out its text in a box that ends a gap before the
      // button, for every alignment, as in Excel.
      const text_right = filter_headers?.some(
        (header) => row === header.row && col >= header.start && col <= header.end,
      )
        ? filterTextRight({ x, y, w: cw, h: ch }, layout.zoom ?? 1)
        : undefined;

      // Sheets lets text spill through adjacent empty cells, but never through
      // occupied cells. Compute the contiguous empty run around this cell; the
      // painter chooses the relevant side after resolving alignment. Numbers
      // and custom renderers deliberately keep their own cell bounds, and a
      // filter header cell keeps its text in its box. Text centered across a
      // selection, a number too, covers the blank cells to its right that have
      // that alignment, as in Excel; a cell holding empty text is not blank
      // and ends the run (verified in Excel 16.0.20625).
      let spill_x = x;
      let spill_right = x + cw;
      if (
        centers_across &&
        !merge &&
        text_right === undefined &&
        !empty_value(value) &&
        (style.align ?? layout.columns[col]?.cellStyle?.align) === "centerAcrossSelection"
      ) {
        for (let k = cj + 1; k < n_cols; k++) {
          const next_col = view.cols[k]!;
          const next = ri * n_cols + k;
          const next_align =
            view.styles[view.styleIds[next]!]?.align ?? layout.columns[next_col]?.cellStyle?.align;
          if (
            next_col !== view.cols[k - 1]! + 1 ||
            view.values[next] != null ||
            next_align !== "centerAcrossSelection"
          )
            break;
          spill_right = col_x[next_col + 1]! - scroll_left + g;
        }
      } else if (
        !merge &&
        text_right === undefined &&
        typeof value === "string" &&
        value !== "" &&
        !error
      ) {
        for (let k = cj - 1; k >= 0; k--) {
          const adjacent = view.cols[k]! + 1 === view.cols[k + 1]!;
          const neighbour = view.values[ri * n_cols + k];
          if (!adjacent || (neighbour !== null && neighbour !== "" && neighbour !== undefined))
            break;
          spill_x = col_x[view.cols[k]!]! - scroll_left + g;
        }

        for (let k = cj + 1; k < n_cols; k++) {
          const adjacent = view.cols[k - 1]! + 1 === view.cols[k]!;
          const neighbour = view.values[ri * n_cols + k];
          if (!adjacent || (neighbour !== null && neighbour !== "" && neighbour !== undefined))
            break;
          spill_right = col_x[view.cols[k]! + 1]! - scroll_left + g;
        }
      }
      if (Math.max(x + cw, spill_right) <= paint_left || Math.min(x, spill_x) >= paint_right)
        continue;

      job_value[jobs] = value;
      job_style[jobs] = effective_style(
        layout,
        col,
        style,
        col * style_stride + style_id,
        style_cache,
      );
      job_text_right[jobs] = text_right;
      job_col[jobs] = col;
      job_error[jobs] = isLoadingCell(view, i) ? JOB_LOADING : error ? JOB_ERROR : 0;
      const at = jobs * 6;
      job_geometry[at] = x;
      job_geometry[at + 1] = y;
      job_geometry[at + 2] = cw;
      job_geometry[at + 3] = ch;
      job_geometry[at + 4] = spill_x;
      job_geometry[at + 5] = spill_right - spill_x;
      jobs++;
    }

    // The fills, as runs of one colour.
    let run_fill: string | undefined;
    let run_x = 0;
    let run_right = 0;
    let run_y = 0;
    let run_h = 0;
    for (let job = 0; job < jobs; job++) {
      const style = job_style[job]!;
      const at = job * 6;
      const x = job_geometry[at]!;
      const cell_y = job_geometry[at + 1]!;
      const w = job_geometry[at + 2]!;
      const h = job_geometry[at + 3]!;
      const fill = style.backgroundColor;
      const gradient = style.gradientFill;
      const pattern = style.patternStyle;
      // A gradient or pattern cell paints its own fill and leaves a non-string
      // fillStyle, so the next colour is set again.
      if (gradient) {
        paintGradientFill(ctx, gradient, x, cell_y, w, h);
        state.lastFill = "";
      } else if (
        pattern &&
        paintPatternFill(ctx, pattern, style.patternColor ?? theme.fg, fill, x, cell_y, w, h)
      ) {
        state.lastFill = "";
      } else if (fill) {
        if (fill === run_fill && x === run_right && cell_y === run_y && h === run_h) {
          run_right = x + w;
        } else {
          if (run_fill !== undefined) {
            apply_fill(ctx, state, run_fill);
            ctx.fillRect(run_x, run_y, run_right - run_x, run_h);
          }
          run_fill = fill;
          run_x = x;
          run_right = x + w;
          run_y = cell_y;
          run_h = h;
        }
      }
      queue_borders(state, style, x, cell_y, w, h);
    }
    if (run_fill !== undefined) {
      apply_fill(ctx, state, run_fill);
      ctx.fillRect(run_x, run_y, run_right - run_x, run_h);
    }

    // Then their content, over every fill of the row.
    for (let job = 0; job < jobs; job++) {
      const at = job * 6;
      paint_cell_content(
        ctx,
        theme,
        layout,
        job_col[job]!,
        job_value[job]!,
        job_style[job]!,
        job_geometry[at]!,
        job_geometry[at + 1]!,
        job_geometry[at + 2]!,
        job_geometry[at + 3]!,
        job_text_right[job],
        job_geometry[at + 4]!,
        job_geometry[at + 5]!,
        renderers,
        state,
        job_error[job] !== 0,
        job_error[job] === JOB_LOADING,
      );
    }
  }
  // Over every cell's fill, as Excel draws borders.
  stroke_borders(ctx, state, theme.automaticBorder);

  // Gridlines are filled one-pixel rectangles, not stroked lines: a long
  // stroked line is not rasterized the same at every offset, so a line copied
  // by a scroll blit could differ by a pixel from the line a full repaint draws.
  ctx.fillStyle = theme.gridLine;
  const draws_cell_gridlines = (layout.zoom ?? 1) >= GRIDLINE_MIN_ZOOM;
  const gridline_rows = draws_cell_gridlines ? n_rows : 0;
  for (let ri = 0; ri < gridline_rows; ri++) {
    const row = view.rows.start + ri;
    const row_bottom =
      row_tops !== undefined && row_heights !== undefined
        ? row_tops[ri]! + row_heights[ri]!
        : (row + 1) * row_height;
    const line_y = Math.round(header_height + row_bottom - scroll_top) - 0.5;
    if (line_y < paint_top || line_y > paint_bottom) continue;
    let cursor_x = g;
    const merges_by_column =
      merge_index === undefined
        ? undefined
        : horizontal_merge_gaps(merge_index, row, minimum_visible_column, maximum_visible_column);
    if (merges_by_column) {
      for (const merge of merges_by_column) {
        if (merge.r0 > row || row >= merge.r1) continue;
        const gap_start = Math.max(g, col_x[merge.c0]! - scroll_left + g);
        const gap_end = Math.min(width, col_x[merge.c1 + 1]! - scroll_left + g);
        if (gap_end <= cursor_x || gap_start >= width) continue;
        if (gap_start > cursor_x) ctx.fillRect(cursor_x, line_y - 0.5, gap_start - cursor_x, 1);

        cursor_x = Math.max(cursor_x, gap_end);
      }
    }

    if (cursor_x < width) ctx.fillRect(cursor_x, line_y - 0.5, width - cursor_x, 1);
  }

  ctx.restore();
  state.lastFont = theme.font;

  ctx.fillStyle = theme.gridLine;
  state.lastFill = theme.gridLine;
  // Where a vertical gridline is not drawn: through a merged block, and, as in
  // Excel, under text that spills across it. Reused for every line of the frame.
  const gaps: { start: number; end: number }[] = [];
  const append_vertical_gridline = (c: number, line_x: number): void => {
    if (line_x < g || line_x > width) return;
    gaps.length = 0;
    const merges_by_row =
      merge_index === undefined
        ? undefined
        : vertical_merge_gaps(merge_index, c, view.rows.start, view.rows.end - 1);
    if (merges_by_row) {
      for (const merge of merges_by_row) {
        if (merge.c0 >= c || c > merge.c1) continue;
        const merge_index = merge.r0 - view.rows.start;
        const merge_content_top =
          row_tops !== undefined && merge_index >= 0 && merge_index < n_rows
            ? row_tops[merge_index]!
            : merge.r0 * row_height;
        const merge_top = header_height + merge_content_top - scroll_top;
        gaps.push({
          start: merge_top,
          end:
            merge_top +
            merge_row_span_height(merge, view.rows.start, n_rows, row_heights, row_height),
        });
      }
    }

    const column_edge = line_x + 0.5;
    for (const span of state.textSpans) {
      if (span.left < column_edge && column_edge < span.right) {
        gaps.push({ start: span.top, end: span.bottom });
      }
    }
    if (!draws_cell_gridlines) gaps.push({ start: header_height, end: height });
    if (gaps.length > 1) gaps.sort((earlier, later) => earlier.start - later.start);

    let cursor_y = 0;
    for (const gap of gaps) {
      const gap_start = Math.max(0, gap.start);
      const gap_end = Math.min(height, gap.end);
      if (gap_end <= cursor_y || gap_start >= height) continue;
      if (gap_start > cursor_y) ctx.fillRect(line_x - 0.5, cursor_y, 1, gap_start - cursor_y);

      cursor_y = Math.max(cursor_y, gap_end);
    }

    if (cursor_y < height) ctx.fillRect(line_x - 0.5, cursor_y, 1, height - cursor_y);
  };

  for (let cj = 0; cj < n_cols; cj++) {
    const c = view.cols[cj]!;
    append_vertical_gridline(c, Math.round(col_x[c]! - scroll_left + g) - 0.5);
  }

  if (n_cols > 0) {
    const c = view.cols[n_cols - 1]! + 1;
    append_vertical_gridline(c, Math.round(col_x[c]! - scroll_left + g) - 0.5);
  }

  if (clip_top < header_height) {
    const strip = { width, left: paint_left, right: paint_right };
    paint_header(ctx, theme, layout, col_x, view.cols, strip, scroll_left, g, state);
  }

  if (g > 0 && paint_left < g) {
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, 0, g, height);
    ctx.clip();
    apply_fill(ctx, state, theme.headerBg);
    ctx.fillRect(0, 0, g, height);

    ctx.strokeStyle = theme.gridLine;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(g - 0.5, 0);
    ctx.lineTo(g - 0.5, height);
    ctx.stroke();

    // The row selection column: its select-all box in the corner, then each
    // row's box beside its number, which centres in the rest of the gutter.
    const checks = viewport.rowChecks;
    const number_left = checks?.width ?? 0;
    if (checks !== undefined) {
      const box = checkBoxSize(checks.width, row_height);
      paintRowCheck(
        ctx,
        theme,
        checks.width / 2,
        header_height / 2,
        box,
        checks.all,
        checks.allFocused,
      );
    }

    // Row numbers stay below the column header, like the cell body: a row
    // scrolled half under the header must not paint its number in the corner.
    ctx.beginPath();
    ctx.rect(0, header_height, g, Math.max(0, height - header_height));
    ctx.clip();
    apply_font(ctx, state, theme.font);
    ctx.textBaseline = "middle";

    for (let ri = 0; ri < n_rows; ri++) {
      const row = view.rows.start + ri;
      const band_top =
        row_tops !== undefined
          ? header_height + row_tops[ri]! - scroll_top
          : header_height + row * row_height - scroll_top;
      const band_height = row_heights !== undefined ? row_heights[ri]! : row_height;
      // Cull by row band, not center: a damage strip can cover half a row's
      // glyphs while the center sits outside it - skipping the row would let
      // the strip's background erase that half and slice the digits.
      if (band_top + band_height < paint_top || band_top > paint_bottom) continue;
      const cy = band_top + band_height / 2;
      const number = row_numbers?.[ri] ?? row + 1;
      const listed =
        filtered_rows !== undefined &&
        number - 1 >= filtered_rows.start &&
        number - 1 <= filtered_rows.end;
      apply_fill(ctx, state, listed ? theme.selectionBorder : theme.headerFg);
      fill_aligned_text(
        ctx,
        String(number),
        "center",
        number_left,
        g - number_left,
        cy,
        0,
        state.mirrorDpr,
      );
      const check = checks?.states[ri] ?? 2;
      if (checks !== undefined && check !== 2) {
        const box = checkBoxSize(checks.width, band_height);
        paintRowCheck(ctx, theme, checks.width / 2, cy, box, check, checks.focus === ri);
        // The next number's fill.
        state.lastFill = "";
      }
    }

    ctx.restore();
  }

  ctx.restore();
}

/**
 * Clip cell content without using fillText's `maxWidth`, which scales and
 * visibly squeezes glyphs. Text may receive a wider Sheets-style spill rect;
 * its height always remains locked to the owning row.
 */
function clip_cell(ctx: Ctx, x: number, y: number, w: number, h: number): void {
  ctx.beginPath();
  ctx.rect(x, y, Math.max(0, w), Math.max(0, h));
  ctx.clip();
}

/**
 * The text a cell shows before it is fitted to its width: TRUE or FALSE, a
 * number in its format (General when it has none), or the text itself. The
 * canvas paints it and the screen-reader mirror reads it, so both say the
 * same. Numbers come from the formatted-text cache.
 *
 * @param value - The cell's resolved value.
 * @param format - The cell's number-format code, from its style or its column.
 * @param locale - The column's number locale.
 */
export function cellDisplayText(
  value: string | number | boolean,
  format: string | undefined,
  locale: string | undefined,
): string {
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  return typeof value === "number" ? formatNumber(value, format, locale) : value;
}

/**
 * A General number narrowed to fit `available` pixels, as Excel narrows it in
 * a narrow column: fewer decimals, then scientific notation. Null when the
 * format is not General or no form fits, where Excel shows `####`. Only a
 * number that overflows its cell gets here.
 */
function narrow_general(
  ctx: Ctx,
  value: number,
  format: string | undefined,
  locale: string | undefined,
  available: number,
): string | null {
  if (!isGeneralCode(format)) return null;
  for (let width = GENERAL_WIDTH - 1; width > 0; width--) {
    const text = formatGeneral(value, width, locale);
    if (text === null) return null;
    if (ctx.measureText(text).width <= available) return text;
  }
  return null;
}

/**
 * Share of the available width a number's digit-width estimate must pass
 * before its run is measured: below it, the run surely fits.
 */
const OVERFLOW_ESTIMATE_SHARE = 0.8;

/**
 * A number's text as it fits `available` pixels: as formatted when it fits,
 * else narrowed as Excel narrows a General number, else `#` marks.
 */
function fitted_number_text(
  ctx: Ctx,
  state: PaintState,
  value: number,
  text: string,
  format: string | undefined,
  locale: string | undefined,
  available: number,
): string {
  measure_font_digits(ctx, state);

  // Most numeric cells are comfortably wider than their formatted value.
  // Only pay for exact measurement when a cached digit-width estimate says
  // the run is close enough to the edge to plausibly overflow.
  const may_overflow = text.length * state.digitWidth > available * OVERFLOW_ESTIMATE_SHARE;
  if (!may_overflow || ctx.measureText(text).width <= available) return text;

  return narrow_general(ctx, value, format, locale, available) ?? hash_run(state, available);
}

/**
 * An error value as it fits its cell: as written, else a run of `#` that
 * fills the cell, as Excel shows `#########` for `#GETTING_DATA` in a
 * column of the default width.
 */
function fitted_error_text(ctx: Ctx, state: PaintState, text: string, available: number): string {
  measure_font_digits(ctx, state);
  return ctx.measureText(text).width <= available ? text : hash_run(state, available);
}

/** Measures the digit and `#` widths of the current font once per font. */
function measure_font_digits(ctx: Ctx, state: PaintState): void {
  if (state.measuredFont === state.lastFont) return;
  state.measuredFont = state.lastFont;
  state.digitWidth = ctx.measureText("0").width;
  state.hashWidth = ctx.measureText("#").width || 1;
}

/** As many `#` as fit `available` canvas px, at least one. */
function hash_run(state: PaintState, available: number): string {
  return "#".repeat(Math.max(1, Math.floor(available / state.hashWidth)));
}

/** How far a style's indent moves its text, in canvas px at `zoom`. */
function indent_width(style: CellStyle, zoom: number): number {
  return style.indent ? style.indent * INDENT_STEP * zoom : 0;
}

/** The cell a text mark paints in, in canvas px. */
interface MarkBox {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

/**
 * Text too small to read (see `TEXT_MARK_FONT_PX`) as one 1 px line in the
 * current fill color: the run's estimated width at its alignment, within the
 * cell's padding, on the line's middle, where the x-height sits. The width is
 * estimated from the text's length, so no glyph is shaped or measured.
 */
function paint_text_mark(
  ctx: Ctx,
  style: CellStyle,
  align: CellAlign,
  text: string,
  font_px: number,
  box: MarkBox,
  zoom: number,
): void {
  const pad = cellPadding(zoom);
  const indent_px = align === "center" ? 0 : indent_width(style, zoom);
  const room = box.w - pad * 2 - indent_px;
  const width = Math.min(room, text.length * font_px * TEXT_MARK_GLYPH_EM);
  if (width <= 0) return;

  const left =
    align === "right"
      ? box.x + box.w - pad - indent_px - width
      : align === "center"
        ? box.x + (box.w - width) / 2
        : box.x + pad + indent_px;
  const line_height = font_px * LINE_HEIGHT_EM;
  const cy =
    style.verticalAlign === undefined || style.verticalAlign === "middle"
      ? box.y + box.h / 2
      : text_block_top(style.verticalAlign, box.y, box.h, line_height, zoom) + line_height / 2;
  ctx.fillRect(left, Math.round(cy), width, 1);
}

/**
 * The style a cell paints in: the column's `cellStyle` under the cell's own,
 * which wins on any shared property. Without a column style there is no
 * merge (and no allocation); otherwise one merge is kept per (column,
 * view-local style id) in `style_cache`.
 */
function effective_style(
  layout: RenderLayout,
  col: number,
  style: CellStyle,
  style_key: number,
  style_cache: Map<number, CellStyle>,
): CellStyle {
  const column_style = layout.columns[col]?.cellStyle;
  if (column_style === undefined) return style;
  let effective = style_cache.get(style_key);
  if (effective === undefined) {
    effective = { ...column_style, ...style };
    style_cache.set(style_key, effective);
  }
  return effective;
}

/** A cell's content: a custom renderer's drawing, or its text. Its fill and borders are painted already. */
function paint_cell_content(
  ctx: Ctx,
  theme: Theme,
  layout: RenderLayout,
  col: number,
  value: CellScalar,
  effective: CellStyle & ConditionalPaint,
  x: number,
  y: number,
  w: number,
  h: number,
  /** Where a filter header's text box ends, before its button; undefined for other cells. */
  text_right: number | undefined,
  spill_x: number,
  spill_w: number,
  renderers: ReadonlyMap<string, CellRenderer>,
  state: PaintState,
  /** Whether the value is an error, which keeps its cell as a number does. */
  error: boolean,
  /** Whether the value is still loading, which paints the loading bar. */
  loading: boolean,
): void {
  const column = layout.columns[col];

  const zoom = layout.zoom ?? 1;
  // Data bars and icons: a window style carries them only once this thread
  // has their drawing (`conditional-draw-slot.ts`). A bar lies over the
  // fills and under the borders, which are stroked last.
  const painter =
    effective.conditionalBar || effective.conditionalIcon ? conditionalDraw.current : undefined;
  if (effective.conditionalBar && painter) {
    painter.paintDataBar(ctx, effective.conditionalBar, [x, y, w, h], { zoom, fade: theme.bg });
  }

  const custom = column?.renderer ? renderers.get(column.renderer) : undefined;
  if (custom?.dom || layout.domRendererColumns?.[col] === 1) return;
  if (custom?.canvas) {
    ctx.save();
    clip_cell(ctx, x, y, w, h);
    // A host renderer draws its cell as on any sheet: a mirrored frame mirrors the cell back.
    const mirror = state.mirrorDpr;
    if (mirror !== 0) ctx.setTransform(-mirror, 0, 0, mirror, (2 * x + w) * mirror, 0);
    custom.canvas(ctx as CanvasRenderingContext2D, { value, x, y, w, h, theme, style: effective });
    ctx.restore();
    return;
  }

  if (value === null || value === "") return;

  // An icon set's icon sits at the cell's left; the text keeps the rest.
  if (effective.conditionalIcon && painter) {
    painter.paintConditionalIcon(ctx, effective.conditionalIcon, [x, y, h], zoom);
    const icon_w = painter.iconWidth(h, zoom);
    x += icon_w;
    w -= icon_w;
  }
  if (effective.hideValue) return;

  const effective_font = fontFor(theme, effective, layout.zoom ?? 1, state.fontCache);
  apply_font(ctx, state, effective_font);
  const numeric = typeof value === "number";
  const number_format = effective.numberFormat ?? column?.numberFormat;
  // Excel paints a number in its format section's color, such as `[Red]`, over the font color.
  const format_color =
    numeric && number_format !== undefined ? numberFormatColor(value, number_format) : undefined;
  // Automatic text keeps its contrast with the fill: a gradient's first color, else the cell color.
  const fill_color = effective.gradientFill?.stops[0]?.color ?? effective.backgroundColor;
  apply_fill(
    ctx,
    state,
    format_color ??
      effective.color ??
      (fill_color
        ? text_on_fill(ctx, state, state.cellTextOnFill, fill_color, theme.fg, theme.bg)
        : theme.fg),
  );

  if (loading) {
    paint_loading_placeholder(ctx, x, y, w, h, layout.zoom ?? 1);
    return;
  }

  // The frame lays out left to right, so on a mirrored one each side swaps.
  const screen_align = cellAlign(effective, value, column?.type);
  const align = state.mirrorDpr === 0 ? screen_align : MIRRORED_ALIGN[screen_align];
  let text = cellDisplayText(value, number_format, column?.numberLocale);
  const font_px =
    effective.fontSize === undefined
      ? Number.parseFloat(FONT_PX_RE.exec(theme.font)?.[1] ?? "") || 12
      : effective.fontSize * zoom;
  // Text too small to read paints as a mark, before any layout or shaping.
  if (font_px < TEXT_MARK_FONT_PX) {
    paint_text_mark(ctx, effective, align, text, font_px, { x, y, w, h }, zoom);
    return;
  }

  // A rotation, Shrink to fit, or an alignment other than left, center and
  // right goes to the Excel alignment painter (excel-text-layout.ts). The
  // paths below handle every other cell, so this check is all those options
  // cost them. Until the painter has loaded, such a cell paints as level
  // text below, and the grid repaints it once the painter is in.
  if (
    Boolean(effective.textRotation) ||
    effective.shrinkToFit === true ||
    (align !== "left" && align !== "right" && align !== "center") ||
    effective.verticalAlign === "justify" ||
    effective.verticalAlign === "distributed"
  ) {
    if (excel_text_layout !== undefined) {
      state.textFrame ??= text_frame(ctx, state, theme, zoom);
      const mirror = state.mirrorDpr;
      if (mirror === 0) {
        excel_text_layout.paint(ctx, TEXT_PAINT_KIT, state.textFrame, {
          style: effective,
          align,
          value,
          text,
          numberFormat: number_format,
          numberLocale: column?.numberLocale,
          x,
          y,
          w,
          h,
          textRight: text_right,
          spillX: spill_x,
          spillW: spill_w,
          zoom,
          fontPx: font_px,
        });
        return;
      }

      // A mirrored frame mirrors the cell back about its middle, so the
      // painter lays out the cell as on any sheet. A filter header's text
      // box, which ends before the button on the layout's right, then
      // starts after it.
      const axis = 2 * x + w;
      const box_x = text_right === undefined ? x : axis - text_right - cellPadding(zoom);
      const frame = state.textFrame;
      ctx.save();
      ctx.setTransform(-mirror, 0, 0, mirror, axis * mirror, 0);
      excel_text_layout.paint(
        ctx,
        TEXT_PAINT_KIT,
        {
          ...frame,
          hideGridlines: (top, bottom, left, right) =>
            frame.hideGridlines(top, bottom, axis - right, axis - left),
        },
        {
          style: effective,
          align: screen_align,
          value,
          text,
          numberFormat: number_format,
          numberLocale: column?.numberLocale,
          x: box_x,
          y,
          w: x + w - box_x,
          h,
          textRight: undefined,
          spillX: axis - spill_x - spill_w,
          spillW: spill_w,
          zoom,
          fontPx: font_px,
        },
      );
      ctx.restore();
      return;
    }

    load_excel_text_layout();
  }

  // A filter header's text pads on the left as usual and ends at its text box.
  // An indent moves left-aligned text right and right-aligned text left.
  const pad = cellPadding(zoom);
  const indent_px = align === "center" ? 0 : indent_width(effective, zoom);
  const text_x = align === "left" ? x + indent_px : x;
  const text_w = (text_right === undefined ? w : text_right + pad - x) - indent_px;
  const available_text_width = Math.max(0, text_w - pad * 2);
  if (numeric) {
    text = fitted_number_text(
      ctx,
      state,
      value,
      text,
      number_format,
      column?.numberLocale,
      available_text_width,
    );
  } else if (error) {
    text = fitted_error_text(ctx, state, text, available_text_width);
  }

  const line_height = font_px * LINE_HEIGHT_EM;

  ctx.save();
  if (effective.wrap && !numeric && !error) {
    clip_cell(ctx, x, y, (text_right ?? x + w) - x, h);

    // The draw loop below never paints a line whose band starts past the cell,
    // and a block taller than the cell is top-anchored either way, so laying
    // out one line past the last drawable one changes no pixel.
    const max_lines = Math.floor(h / line_height) + 1;
    const lines = layout_text_lines_into(ctx, text, available_text_width, max_lines, []);
    const block_height = lines.length * line_height;
    const first_cy =
      text_block_top(effective.verticalAlign, y, h, block_height, zoom) + line_height / 2;

    for (let line = 0; line < lines.length; line++) {
      const cy = first_cy + line * line_height;
      if (cy - line_height / 2 >= y + h) break;
      const line_text = lines[line]!;
      fill_aligned_text(ctx, line_text, align, text_x, text_w, cy, pad, state.mirrorDpr);
      if (effective.underline || effective.strikethrough) {
        paint_text_decoration(ctx, effective, line_text, align, text_x, text_w, cy, font_px, pad);
      }
    }
  } else {
    // Left-aligned strings spill right, right-aligned strings spill left, and
    // centered strings can use both sides. Numeric output never spills.
    let text_clip_x = x;
    let text_clip_w = text_w;
    if (!numeric) {
      if (align === "left") text_clip_w = spill_x + spill_w - x;
      else if (align === "right") {
        text_clip_x = spill_x;
        text_clip_w = x + text_w - spill_x;
      } else {
        text_clip_x = spill_x;
        text_clip_w = spill_w;
      }
    }

    // Unset or "middle" puts the line on the cell's exact middle; top and bottom
    // place it as a one-line block, as wrapped text does.
    const cy =
      effective.verticalAlign === undefined || effective.verticalAlign === "middle"
        ? y + h / 2
        : text_block_top(effective.verticalAlign, y, h, line_height, zoom) + line_height / 2;
    // A filter header's text clips at its text box, the gap before the button.
    if (text_right !== undefined) text_clip_w = Math.min(text_clip_w, text_right - text_clip_x);
    clip_cell(ctx, text_clip_x, y, text_clip_w, h);
    fill_aligned_text(ctx, text, align, text_x, text_w, cy, pad, state.mirrorDpr);
    // Record where the run spills past its cell, so no gridline is drawn
    // through it. A run too short to leave its cell is not measured.
    const may_spill = text_clip_x < x || text_clip_x + text_clip_w > x + w;
    if (!numeric && may_spill && text.length * font_px * WIDEST_GLYPH_EM > available_text_width) {
      const run_width = ctx.measureText(text).width;
      const run_left =
        align === "right"
          ? x + text_w - pad - run_width
          : align === "center"
            ? x + (text_w - run_width) / 2
            : text_x + pad;
      const left = Math.max(text_clip_x, run_left);
      const right = Math.min(text_clip_x + text_clip_w, run_left + run_width);
      if (left < x || right > x + w) state.textSpans.push({ top: y, bottom: y + h, left, right });
    }
    if (effective.underline || effective.strikethrough) {
      paint_text_decoration(ctx, effective, text, align, text_x, text_w, cy, font_px, pad, numeric);
    }
  }

  ctx.restore();
}

const DEGREES_PER_HALF_TURN = 180;

/** The Excel alignment painter (excel-text-layout.ts), once loaded. */
let excel_text_layout: ExcelTextLayout | undefined;
let excel_text_layout_loading = false;
const excel_text_layout_listeners = new Set<() => void>();

/**
 * Installs the Excel alignment painter. The worker installs it as it starts;
 * on the main thread the first cell that needs it loads it.
 */
export function installExcelTextLayout(layout: ExcelTextLayout): void {
  excel_text_layout = layout;
  for (const listener of excel_text_layout_listeners) listener();
}

/**
 * Calls `listener` when the Excel alignment painter is installed, so a grid
 * repaints the cells it painted as level text until then.
 *
 * @returns A function that removes the listener.
 */
export function onExcelTextLayoutInstalled(listener: () => void): () => void {
  excel_text_layout_listeners.add(listener);
  return () => excel_text_layout_listeners.delete(listener);
}

function load_excel_text_layout(): void {
  if (excel_text_layout_loading) return;
  excel_text_layout_loading = true;
  void import("./excel-text-layout.js").then(
    (module) => installExcelTextLayout(module.EXCEL_TEXT_LAYOUT),
    (error: unknown) => {
      // A chunk that fails to load (offline, a deploy in between) is asked
      // for again by the next frame that needs it; the cells meanwhile paint
      // as level text.
      excel_text_layout_loading = false;
      throw error;
    },
  );
}

export function resetExcelTextLayoutForTest(): void {
  excel_text_layout = undefined;
  excel_text_layout_loading = false;
}

/**
 * Whether a cell's text wraps onto lines: Wrap text, or Justify or
 * Distributed alignment, which Excel always lays out in lines.
 */
export function cellWrapsText(style: CellStyle): boolean {
  return (
    style.wrap === true ||
    style.align === "justify" ||
    style.align === "distributed" ||
    style.verticalAlign === "justify" ||
    style.verticalAlign === "distributed"
  );
}

/**
 * The box rotated or stacked cell text takes at the context's font, which
 * row and column auto-fit make room for: a run turned by its angle, or the
 * widest letter by one line per letter.
 */
export function turnedTextSize(
  ctx: Ctx,
  text: string,
  rotation: CellTextRotation,
  font_px: number,
): { readonly width: number; readonly height: number } {
  const line_height = font_px * LINE_HEIGHT_EM;
  if (rotation === "vertical") {
    let width = 0;
    let count = 0;
    for (const letter of text) {
      width = Math.max(width, ctx.measureText(letter).width);
      count += 1;
    }
    return { width, height: count * line_height };
  }

  let run = 0;
  for (const line of text.split("\n")) run = Math.max(run, ctx.measureText(line).width);
  const radians = (rotation * Math.PI) / DEGREES_PER_HALF_TURN;
  const cos = Math.abs(Math.cos(radians));
  const sin = Math.abs(Math.sin(radians));
  return { width: run * cos + line_height * sin, height: run * sin + line_height * cos };
}

/** The text primitives excel-text-layout.ts draws with; one object for every cell. */
const TEXT_PAINT_KIT: TextPaintKit = {
  lineHeightEm: LINE_HEIGHT_EM,
  verticalTextPad: VERTICAL_TEXT_PAD,
  padding: cellPadding,
  indentWidth: indent_width,
  wrapsText: cellWrapsText,
  clip: clip_cell,
  layoutLines: (ctx, text, width, max_lines) =>
    layout_text_lines_into(ctx, text, width, max_lines, []),
  blockTop: text_block_top,
  // The painter draws in a cell's unmirrored space (see paint_cell_content).
  fillAligned: (ctx, text, align, x, w, cy, pad) =>
    fill_aligned_text(ctx, text, align, x, w, cy, pad, 0),
  decorate: paint_text_decoration,
  decorateRun: paint_decoration_run,
};

/** The frame's side of excel-text-layout.ts, made once per frame that needs it. */
function text_frame(ctx: Ctx, state: PaintState, theme: Theme, zoom: number): TextFrame {
  return {
    fontAt: (style, font_px) =>
      fontFor(theme, { ...style, fontSize: font_px / zoom }, zoom, state.fontCache),
    fitNumber: (value, text, format, locale, width) =>
      fitted_number_text(ctx, state, value, text, format, locale, width),
    hideGridlines: (top, bottom, left, right) => {
      state.textSpans.push({ top, bottom, left, right });
    },
  };
}

/**
 * Paints a static bar where a loading cell's `#GETTING_DATA` would be, in the
 * fill already applied for its text, at the `--sheetwrite-skeleton` mix. It
 * is about 60 % of the cell wide, starts at the text's left padding and is
 * centred on the cell's middle line. It is drawn in frames that happen
 * anyway; nothing animates the canvas.
 */
function paint_loading_placeholder(
  ctx: Ctx,
  x: number,
  y: number,
  w: number,
  h: number,
  zoom: number,
): void {
  const pad = cellPadding(zoom);
  const bar_w = Math.min(w * LOADING_BAR_WIDTH, w - pad * 2);
  const bar_h = Math.min(h / 2, LOADING_BAR_HEIGHT * zoom);
  if (bar_w <= 0 || bar_h <= 0) return;

  ctx.globalAlpha = LOADING_BAR_ALPHA;
  ctx.beginPath();
  ctx.roundRect(x + pad, y + (h - bar_h) / 2, bar_w, bar_h, bar_h / 2);
  ctx.fill();
  ctx.globalAlpha = 1;
}

/** Queue the borders of the cell at `x`, `y`, `w`, `h` for `stroke_borders`. */
function queue_borders(
  state: PaintState,
  style: CellStyle,
  x: number,
  y: number,
  w: number,
  h: number,
): void {
  const b = style.border;
  if (!b) return;
  queue_line(state, b.top ?? b.all, x, y, x + w, y);
  queue_line(state, b.bottom ?? b.all, x, y + h, x + w, y + h);
  queue_line(state, b.left ?? b.all, x, y, x, y + h);
  queue_line(state, b.right ?? b.all, x + w, y, x + w, y + h);
  // Excel's diagonals run corner to corner in their one line.
  const diagonal = b.diagonal;
  if (diagonal?.down) queue_line(state, diagonal, x, y, x + w, y + h);
  if (diagonal?.up) queue_line(state, diagonal, x, y + h, x + w, y);
}

function queue_line(
  state: PaintState,
  side: CellBorder | undefined,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): void {
  if (!side) return;
  const lines = state.borders.get(side);
  if (lines === undefined) state.borders.set(side, [x0, y0, x1, y1]);
  else lines.push(x0, y0, x1, y1);
}

/**
 * Stroke the frame's queued border lines: one path per kind of line, by
 * colour, width and dash, however many style objects describe that kind.
 */
function stroke_borders(ctx: Ctx, state: PaintState, automatic: string): void {
  if (state.borders.size === 0) return;
  const kinds = new Map<string, { side: CellBorder; runs: number[][] }>();
  for (const [side, lines] of state.borders) {
    const key = `${side.color ?? automatic} ${side.width ?? 1} ${side.style ?? "solid"}`;
    const kind = kinds.get(key);
    if (kind === undefined) kinds.set(key, { side, runs: [lines] });
    else kind.runs.push(lines);
  }
  for (const { side, runs } of kinds.values()) {
    ctx.strokeStyle = side.color ?? automatic;
    ctx.lineWidth = side.width ?? 1;
    if (side.style === "dashed") ctx.setLineDash(DASHED_DASH);
    else if (side.style === "dotted") ctx.setLineDash(DOTTED_DASH);
    else ctx.setLineDash(SOLID_DASH);
    ctx.beginPath();
    for (const lines of runs) {
      for (let index = 0; index < lines.length; index += 4) {
        ctx.moveTo(lines[index]!, lines[index + 1]!);
        ctx.lineTo(lines[index + 2]!, lines[index + 3]!);
      }
    }
    ctx.stroke();
  }
  ctx.setLineDash(SOLID_DASH);
  state.borders.clear();
}

/** The canvas width, and the band from `left` to `right` that a frame paints. */
interface PaintStrip {
  width: number;
  left: number;
  right: number;
}

function paint_header(
  ctx: Ctx,
  theme: Theme,
  layout: RenderLayout,
  col_x: number[],
  cols: readonly number[],
  strip: PaintStrip,
  scroll_left: number,
  g: number,
  state: PaintState,
): void {
  const h = theme.headerHeight;

  // Default header bar; any per-column `headerStyle` background paints over it.
  apply_fill(ctx, state, theme.headerBg);
  ctx.fillRect(0, 0, strip.width, h);

  const cy = h / 2;
  const left = Math.max(g, strip.left);
  const right = Math.min(strip.width, strip.right);
  for (const c of cols) {
    const column = layout.columns[c]!;
    const x = col_x[c]! - scroll_left + g;
    const w = col_x[c + 1]! - col_x[c]!;
    if (x + w <= left || x >= right) continue;

    const header_style = column.headerStyle;

    if (header_style?.backgroundColor) {
      apply_fill(ctx, state, header_style.backgroundColor);
      ctx.fillRect(x, 0, w, h);
    }

    // Theme header defaults are bold and centered; `header_style` overrides where set.
    const bold = header_style?.bold ?? true;
    apply_font(
      ctx,
      state,
      fontFor(
        theme,
        { bold, italic: header_style?.italic, fontSize: header_style?.fontSize },
        layout.zoom ?? 1,
        state.fontCache,
      ),
    );
    apply_fill(
      ctx,
      state,
      header_style?.color ??
        (header_style?.backgroundColor
          ? text_on_fill(
              ctx,
              state,
              state.headerTextOnFill,
              header_style.backgroundColor,
              theme.headerFg,
              theme.headerBg,
            )
          : theme.headerFg),
    );

    const screen_align = header_style?.align ?? "center";
    const align = state.mirrorDpr === 0 ? screen_align : MIRRORED_ALIGN[screen_align];
    ctx.save();
    clip_cell(ctx, x, 0, w, h);
    const pad = cellPadding(layout.zoom ?? 1);
    fill_aligned_text(ctx, column.header, align, x, w, cy, pad, state.mirrorDpr);
    ctx.restore();
  }

  apply_fill(ctx, state, theme.gridLine);
  ctx.fillRect(0, h - 1, strip.width, 1);
}

export interface MergeRect {
  readonly r0: number;
  readonly c0: number;
  readonly r1: number;
  readonly c1: number;
}

type MergeAxisIndex = readonly [
  entries: readonly MergeRect[],
  prefixMaxEnd: readonly number[],
  rows: boolean,
];

export interface MergeIndexResourceStats {
  readonly indexConstructions: number;
  readonly candidatesExamined: number;
}

let merge_resource_stats: [indexConstructions: number, candidatesExamined: number] | undefined;
const merge_index_cache = new WeakMap<ReadonlyArray<MergeRect>, PreparedMergeIndex>();
const axis_start = (merge: MergeRect, rows: boolean): number => (rows ? merge.r0 : merge.c0);
const axis_end = (merge: MergeRect, rows: boolean): number => (rows ? merge.r1 : merge.c1);

function build_merge_axis(merges: ReadonlyArray<MergeRect>, rows: boolean): MergeAxisIndex {
  const entries = [...merges].sort(
    (a, b) => axis_start(a, rows) - axis_start(b, rows) || axis_end(a, rows) - axis_end(b, rows),
  );
  const prefix_max_end = new Array<number>(entries.length);
  let maximum = Number.NEGATIVE_INFINITY;
  for (let index = 0; index < entries.length; index++) {
    maximum = Math.max(maximum, axis_end(entries[index]!, rows));
    prefix_max_end[index] = maximum;
  }
  return [entries, prefix_max_end, rows];
}

function merge_candidate_range(
  index: MergeAxisIndex,
  minimum: number,
  maximum: number,
): readonly [number, number] {
  let first = 0;
  let last = index[0].length;
  while (first < last) {
    const middle = (first + last) >>> 1;
    if (index[1][middle]! < minimum) first = middle + 1;
    else last = middle;
  }
  let end = first;
  last = index[0].length;
  while (end < last) {
    const middle = (end + last) >>> 1;
    if (axis_start(index[0][middle]!, index[2]) <= maximum) end = middle + 1;
    else last = middle;
  }
  return [first, end];
}

/** Prepared interval projections shared by interaction, clipboard, and paint paths. */
export type PreparedMergeIndex = readonly [rows: MergeAxisIndex, columns: MergeAxisIndex];

function query_merges(
  prepared: PreparedMergeIndex,
  row_minimum: number,
  row_maximum: number,
  column_minimum: number,
  column_maximum: number,
): MergeRect[] {
  const row_range = merge_candidate_range(prepared[0], row_minimum, row_maximum);
  const column_range = merge_candidate_range(prepared[1], column_minimum, column_maximum);
  const rows = row_range[1] - row_range[0] <= column_range[1] - column_range[0];
  const index = prepared[rows ? 0 : 1];
  const range = rows ? row_range : column_range;
  const minimum = rows ? row_minimum : column_minimum;
  const matches: MergeRect[] = [];
  for (let position = range[0]; position < range[1]; position++) {
    const merge = index[0][position]!;
    if (merge_resource_stats) merge_resource_stats[1] += 1;
    if (
      axis_end(merge, index[2]) >= minimum &&
      (rows
        ? merge.c1 >= column_minimum && merge.c0 <= column_maximum
        : merge.r1 >= row_minimum && merge.r0 <= row_maximum)
    ) {
      matches.push(merge);
    }
  }
  return matches;
}

export function mergeAnchorAt(
  prepared: PreparedMergeIndex,
  row: number,
  column: number,
): MergeRect | null {
  return query_merges(prepared, row, row, column, column)[0] ?? null;
}

export function intersectingMerges(
  prepared: PreparedMergeIndex,
  rowStart: number,
  rowEnd: number,
  columns: readonly number[],
): readonly MergeRect[] {
  if (rowStart >= rowEnd || columns.length === 0) return [];
  let minimum_column = columns[0]!;
  let maximum_column = minimum_column;
  for (let index = 1; index < columns.length; index++) {
    minimum_column = Math.min(minimum_column, columns[index]!);
    maximum_column = Math.max(maximum_column, columns[index]!);
  }
  return query_merges(prepared, rowStart, rowEnd - 1, minimum_column, maximum_column);
}

function horizontal_merge_gaps(
  prepared: PreparedMergeIndex,
  row: number,
  column_minimum = Number.NEGATIVE_INFINITY,
  column_maximum = Number.POSITIVE_INFINITY,
): readonly MergeRect[] {
  return query_merges(prepared, row, row, column_minimum, column_maximum)
    .filter((merge) => row < merge.r1)
    .sort((a, b) => a.c0 - b.c0 || a.c1 - b.c1);
}

function vertical_merge_gaps(
  prepared: PreparedMergeIndex,
  column: number,
  row_minimum = Number.NEGATIVE_INFINITY,
  row_maximum = Number.POSITIVE_INFINITY,
): readonly MergeRect[] {
  return query_merges(prepared, row_minimum, row_maximum, column, column)
    .filter((merge) => merge.c0 < column)
    .sort((a, b) => a.r0 - b.r0 || a.r1 - b.r1);
}

export function prepareMergeIndex(merges: ReadonlyArray<MergeRect>): PreparedMergeIndex {
  let prepared = merge_index_cache.get(merges);
  if (!prepared) {
    prepared = [build_merge_axis(merges, true), build_merge_axis(merges, false)];
    merge_index_cache.set(merges, prepared);
    if (merge_resource_stats) merge_resource_stats[0] += 1;
  }
  return prepared;
}

export function getMergeIndexResourceStatsForTest(): MergeIndexResourceStats {
  return {
    indexConstructions: merge_resource_stats?.[0] ?? 0,
    candidatesExamined: merge_resource_stats?.[1] ?? 0,
  };
}

export function resetMergeIndexResourceStatsForTest(): void {
  merge_resource_stats = [0, 0];
}
