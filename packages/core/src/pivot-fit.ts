// Grid-internal: Excel's "Autofit column widths on update" for a pivot. The
// widths are measured from the pivot's new output, which exists only once
// its change has committed, so they commit next, into the same undo step
// (`DocumentController.commit`'s `join`): one undo reverts the pivot and its
// widths. Not public API; panels/pivot-update.ts is the only caller.
//
// A pivot edit must stay instant, so the widths are found without
// formatting and measuring every cell. A number's formatted text grows with
// its magnitude and sign, and a fraction can run longer than a whole number,
// so of each column's numbers in one style only the largest, the smallest
// and the few largest fractions are formatted and measured. Text is measured
// once per font and text, through a cache that outlives the edit, since a
// pivot's labels repeat from one edit to the next.

import { cellDisplayText } from "./cell-input.js";
import type { CellStyle, Column } from "./types/cell.js";
import type { Range } from "./types/coordinates.js";
import type { Grid } from "./types/grid.js";
import type { VisibleWindowView } from "./types/store.js";

export interface PivotFitHost {
  /** The token of the undo step the last local commit made; null once anything else changed history. */
  joinToken(): object | null;
  /**
   * Fit the columns of `range`, on the active sheet, to the cells of
   * `range`, in the undo step `join` names, or in a step of their own when
   * it cannot join. Does nothing when no width changes.
   */
  fitColumns(range: Range, join: object | null): void;
}

const hosts = new WeakMap<Grid, PivotFitHost>();

export function registerPivotFitHost(grid: Grid, host: PivotFitHost): void {
  hosts.set(grid, host);
}

/** `grid`'s host; undefined for a grid that registered none. */
export function pivotFitHostOf(grid: Grid): PivotFitHost | undefined {
  return hosts.get(grid);
}

/** Fractions of one style formatted and measured: enough to meet one with many digits. */
const FRACTION_SAMPLES = 4;
/** Text widths kept across edits; beyond this the cache starts again. */
const MAX_CACHED_WIDTHS = 20_000;

/** What `fittedWidths` measures with. */
export interface FitMeasure {
  readonly context: CanvasRenderingContext2D;
  /** The canvas font of a cell in `style`. */
  readonly fontOf: (style: CellStyle) => string;
  /** Pixels added to a text's width, as the grid pads a cell. */
  readonly padding: number;
  /** Text widths by font and text, kept by the caller across edits. */
  readonly cache: Map<string, number>;
}

/**
 * The width each column of `view` needs for its cells: the widest
 * formatted text, padded. `columns[i]` is the sheet column of `view.cols[i]`.
 */
export function fittedWidths(
  view: VisibleWindowView,
  columns: readonly Column[],
  measure: FitMeasure,
): Float64Array {
  const { context, cache, padding } = measure;
  if (cache.size > MAX_CACHED_WIDTHS) cache.clear();
  const width_of = (font: string, text: string): number => {
    const key = `${font}\n${text}`;
    let width = cache.get(key);
    if (width === undefined) {
      context.font = font;
      width = 0;
      for (const line of text.split("\n")) width = Math.max(width, context.measureText(line).width);
      cache.set(key, width);
    }
    return width + padding;
  };

  const count = view.cols.length;
  const rows = view.rows.end - view.rows.start;
  const widths = new Float64Array(count);
  for (let index = 0; index < count; index++) {
    const column = columns[index];
    if (column === undefined) continue;
    // Each style id's merged style, font and format, worked out once per column.
    const styles = new Map<number, { style: CellStyle; font: string }>();
    const style_at = (id: number) => {
      let entry = styles.get(id);
      if (entry === undefined) {
        const own = view.styles[id] ?? {};
        const style = column.cellStyle ? { ...column.cellStyle, ...own } : own;
        entry = { style, font: measure.fontOf(style) };
        styles.set(id, entry);
      }
      return entry;
    };
    // The numbers worth formatting, by style id: the largest, the smallest
    // and the largest fractions.
    const candidates = new Map<number, NumberCandidates>();
    let last_id = -1;
    let last: NumberCandidates | undefined;
    let width = 0;
    for (let row = 0; row < rows; row++) {
      const at = row * count + index;
      const value = view.values[at];
      if (value === null || value === undefined || value === "") continue;
      const id = view.styleIds[at] ?? 0;
      if (typeof value !== "number") {
        const { style, font } = style_at(id);
        const text = cellDisplayText(
          value,
          style.numberFormat ?? column.numberFormat,
          column.numberLocale,
        );
        width = Math.max(width, width_of(font, text));
        continue;
      }
      if (id !== last_id || last === undefined) {
        last_id = id;
        last = candidates.get(id);
        if (last === undefined) {
          last = { max: value, min: value, fractions: [] };
          candidates.set(id, last);
        }
      }
      if (value > last.max) last.max = value;
      if (value < last.min) last.min = value;
      if (!Number.isInteger(value)) keep_fraction(last.fractions, value);
    }
    for (const [id, { max, min, fractions }] of candidates) {
      const { style, font } = style_at(id);
      const format = style.numberFormat ?? column.numberFormat;
      for (const value of [max, min, ...fractions]) {
        width = Math.max(
          width,
          width_of(font, cellDisplayText(value, format, column.numberLocale)),
        );
      }
    }
    widths[index] = width;
  }
  return widths;
}

/** The numbers of one column and style whose formatted text can be the widest. */
interface NumberCandidates {
  max: number;
  min: number;
  /** The largest fractions by magnitude, at most {@link FRACTION_SAMPLES}. */
  readonly fractions: number[];
}

/** Keep `value` among `fractions` when it is larger in magnitude than the smallest kept. */
function keep_fraction(fractions: number[], value: number): void {
  const magnitude = Math.abs(value);
  if (fractions.length < FRACTION_SAMPLES) {
    fractions.push(value);
    return;
  }
  let smallest = 0;
  for (let at = 1; at < fractions.length; at++) {
    if (Math.abs(fractions[at]!) < Math.abs(fractions[smallest]!)) smallest = at;
  }
  if (magnitude > Math.abs(fractions[smallest]!)) fractions[smallest] = value;
}
