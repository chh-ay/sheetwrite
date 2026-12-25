import {
  intersectingMerges,
  mergeAnchorAt,
  type MergeRect,
  prepareMergeIndex,
} from "./canvas-paint.js";
import type { AnchorCell, CellRef, SelRect } from "./selection.js";
import { NO_STRING } from "./store/wire-tags.js";
import type { VisibleWindowView } from "./types/store.js";

interface ShownLines {
  readonly rowCount: number;
  /** The columns that show, in order. */
  readonly columnIndices: readonly number[];
  toViewRow(row: number): number | null;
  toDataRow(viewRow: number): number;
}

/** The first index in `count` rising numbers whose number is at least `least`, or `count`. */
function first_at_least(count: number, number_at: (index: number) => number, least: number) {
  let low = 0;
  let high = count;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (number_at(middle) < least) low = middle + 1;
    else high = middle;
  }
  return low;
}

/**
 * The active sheet's merges in view rows. As in Excel, a merge stays one cell
 * while any part of it shows. Known limit: in a sorted view, one over several
 * rows shows as single cells.
 */
export class ShownMerges {
  all: readonly MergeRect[] = [];
  /** Those whose first cell is hidden. */
  private hidden_starts: readonly MergeRect[] = [];

  constructor(private readonly lines: ShownLines) {}

  update(
    merges: readonly Readonly<SelRect>[],
    view: { readonly hidesLines: boolean; readonly isSorted: boolean },
  ): void {
    this.all = view.hidesLines
      ? merges.flatMap((merge) => this.shown_part(merge, view.isSorted))
      : merges;
    this.hidden_starts = this.all.filter((merge) => merge.hiddenStart !== undefined);
  }

  /** The merges in a window of view rows whose first cell is hidden. */
  hiddenStartsIn(
    rows: { readonly start: number; readonly end: number },
    cols: readonly number[],
  ): readonly MergeRect[] {
    if (this.hidden_starts.length === 0) return this.hidden_starts;
    return intersectingMerges(prepareMergeIndex(this.hidden_starts), rows.start, rows.end, cols);
  }

  at(row: number, col: number): MergeRect | null {
    return mergeAnchorAt(prepareMergeIndex(this.all), row, col);
  }

  anchorCell(row: number, col: number): AnchorCell {
    const merge = this.at(row, col);
    if (merge === null) return { row, col, dataRow: this.lines.toDataRow(row) };

    const data_row = merge.hiddenStart?.dataRow ?? this.lines.toDataRow(merge.r0);
    return { row: merge.r0, col: merge.c0, dataRow: data_row };
  }

  /** The view row that shows a data cell; for a merge's first cell, the first of its rows that shows. */
  viewRowOf({ row, col }: Readonly<CellRef>): number | null {
    const shown = this.lines.toViewRow(row);
    if (shown !== null) return shown;

    const merge = this.hidden_starts.find(
      (candidate) => candidate.c0 === col && candidate.hiddenStart?.dataRow === row,
    );
    return merge?.r0 ?? null;
  }

  private shown_part(merge: Readonly<SelRect>, is_sorted: boolean): MergeRect[] {
    const { r0, c0, c1 } = merge;
    const rows = this.shown_rows(merge, is_sorted);
    const columns = this.lines.columnIndices;
    const shown_col = columns[first_at_least(columns.length, (index) => columns[index] ?? 0, c0)];
    if (rows === null || shown_col === undefined || shown_col > c1) return [];

    const rect = { r0: rows[0], c0, r1: rows[1], c1 };
    const starts_shown = shown_col === c0 && this.lines.toDataRow(rows[0]) === r0;
    return [starts_shown ? rect : { ...rect, hiddenStart: { dataRow: r0, shownCol: shown_col } }];
  }

  /** The first and last view row of a merge, or null when none shows. */
  private shown_rows({ r0, r1 }: Readonly<SelRect>, is_sorted: boolean): [number, number] | null {
    if (is_sorted) {
      const row = r0 === r1 ? this.lines.toViewRow(r0) : null;
      return row === null ? null : [row, row];
    }

    const first = this.shown_rows_above(r0);
    const last = this.shown_rows_above(r1 + 1) - 1;
    return first > last ? null : [first, last];
  }

  /** How many rows show above data row `row`, in a view that is not sorted. */
  private shown_rows_above(row: number): number {
    return first_at_least(this.lines.rowCount, (index) => this.lines.toDataRow(index), row);
  }
}

/**
 * `view` with the value and the look of each merge whose first cell is hidden, in
 * the first cell of the merge that shows.
 *
 * @param readCell - Reads a window of one cell in data rows.
 */
export function withHiddenStarts(
  view: VisibleWindowView,
  merges: readonly MergeRect[],
  readCell: (row: number, col: number) => VisibleWindowView,
): VisibleWindowView {
  const places = merges.flatMap(({ r0, c0, hiddenStart: start }) => {
    if (start === undefined || r0 < view.rows.start || r0 >= view.rows.end) return [];
    const column = view.cols.indexOf(start.shownCol);
    if (column < 0) return [];
    const index = (r0 - view.rows.start) * view.cols.length + column;
    return [{ index, row: start.dataRow, col: c0 }];
  });
  if (places.length === 0) return view;

  const values = Array.from(view.values);
  const styles = [...view.styles];
  const local_strings = [...(view.localStrings ?? [])];
  const update_ids = [...(view.stringPoolUpdateIds ?? [])];
  const update_values = [...(view.stringPoolUpdateValues ?? [])];
  const style_ids = view.styleIds.slice();
  const kinds = view.valueKinds?.slice();
  const numbers = view.numberValues?.slice();
  const pool_ids = view.stringPoolIds?.slice();
  const local_ids = view.stringLocalIds?.slice();

  for (const { index, row, col } of places) {
    const cell = readCell(row, col);
    const style = cell.styles[cell.styleIds[0] ?? 0];
    values[index] = cell.values[0] ?? null;
    if (style !== undefined) style_ids[index] = styles.push(style) - 1;
    if (kinds) kinds[index] = cell.valueKinds?.[0] ?? 0;
    if (numbers) numbers[index] = cell.numberValues?.[0] ?? 0;
    if (pool_ids) pool_ids[index] = cell.stringPoolIds?.[0] ?? NO_STRING;

    const local = cell.localStrings?.[cell.stringLocalIds?.[0] ?? -1];
    if (local_ids) local_ids[index] = local === undefined ? -1 : local_strings.push(local) - 1;
    update_ids.push(...(cell.stringPoolUpdateIds ?? []));
    update_values.push(...(cell.stringPoolUpdateValues ?? []));
  }

  return {
    ...view,
    values,
    styles,
    styleIds: style_ids,
    localStrings: local_strings,
    stringPoolUpdateIds: Uint32Array.from(update_ids),
    stringPoolUpdateValues: update_values,
    ...(kinds && { valueKinds: kinds }),
    ...(numbers && { numberValues: numbers }),
    ...(pool_ids && { stringPoolIds: pool_ids }),
    ...(local_ids && { stringLocalIds: local_ids }),
  };
}
