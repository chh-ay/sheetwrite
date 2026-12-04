// The column widths a pivot's autofit gives its output (see pivot-fit.ts).
// It loads with the pivot commands, not with the grid.
//
// A pivot edit must stay instant, so the widths are found without
// formatting and measuring every cell. A number's formatted text grows with
// its magnitude and sign, and a fraction can run longer than a whole number,
// so of each column's numbers in one style only the largest, the smallest
// and the few largest fractions are formatted and measured. Text is measured
// once per font and text, through a cache that outlives the edit, since a
// pivot's labels repeat from one edit to the next.

import { cellDisplayText } from "../cell-input.js";
import type { FitMeasure } from "../pivot-fit.js";
import type { CellStyle, Column } from "../types/cell.js";
import type { VisibleWindowView } from "../types/store.js";

/** Fractions of one style formatted and measured: enough to meet one with many digits. */
const FRACTION_SAMPLES = 4;
/** Text widths kept across edits; beyond this the cache starts again. */
const MAX_CACHED_WIDTHS = 20_000;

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
    // A CSS font has no "|", so the first one ends the font. Not a newline: a
    // minifier writes it raw into a template literal, which splits the line
    // that bundle source maps and the bundler fixtures read.
    const key = `${font}|${text}`;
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
