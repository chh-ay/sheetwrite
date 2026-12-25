// Changing the formats of a range. Each cell starts from what it shows: its own format,
// that of its column, or a link's look.

import type { CellStore } from "@sheetwrite/wasm";

import type { CellHyperlink, Column } from "../types/cell.js";
import type { Range } from "../types/coordinates.js";
import type { Style } from "../types/style.js";
import { rangesIntersect } from "./ranges.js";
import { LINK_STYLE, NOT_LISTED, type StyleList } from "./style-list.js";

export interface RestyledSheet {
  readonly handle: number;
  readonly columns: readonly Column[];
  readonly hyperlinks?: readonly CellHyperlink[];
}

export class RangeStyles {
  constructor(
    private readonly wasm: () => CellStore,
    private readonly styles: StyleList,
    /** Counts a call to the engine and the formats that went with it. */
    private readonly on_call: (formats: number) => void,
  ) {}

  /** Makes `change` in the cells of `bounds`; null takes their formats away. */
  apply(sheet: RestyledSheet, bounds: Range, change: Style | null): boolean {
    const has_links = change !== null && this.format_links(sheet, bounds);

    // Cells without a format of their own start from that of their column, so columns
    // with different formats are changed one after the other.
    const { start, end } = bounds;
    for (let first = start.col; first <= end.col;) {
      const number = this.styles.ofColumn(sheet.columns[first]);
      let last = first;
      while (last < end.col && this.styles.ofColumn(sheet.columns[last + 1]) === number) last++;

      if (!this.restyle_columns(sheet, bounds, first, last, change, has_links)) return false;
      first = last + 1;
    }
    return true;
  }

  /**
   * Gives the linked cells of `bounds` that have no format the one they show, for a change
   * to start from. Returns whether there are linked cells.
   */
  private format_links({ handle, columns, hyperlinks = [] }: RestyledSheet, bounds: Range) {
    const { start, end } = bounds;
    const linked = hyperlinks.flatMap(({ ranges }) =>
      ranges.filter((range) => rangesIntersect(range, bounds)),
    );

    for (const range of linked) {
      const first_row = Math.max(range.start.row, start.row);
      const last_row = Math.min(range.end.row, end.row);
      const last_col = Math.min(range.end.col, end.col);
      for (let col = Math.max(range.start.col, start.col); col <= last_col; col++) {
        const shown = Uint32Array.of(this.styles.ofColumn(columns[col]));
        const link = this.styles.changed(shown, LINK_STYLE);
        const unlisted = Uint32Array.of(NOT_LISTED);
        this.wasm().remapRangeStyles(handle, first_row, col, last_row, col, unlisted, link);
      }
    }
    return linked.length > 0;
  }

  /**
   * Changes the formats of some columns of a range, which have the same column format.
   * With `keep_plain`, a format that becomes plain stays the cell's own: without one, a
   * linked cell would look like a link again.
   */
  private restyle_columns(
    { handle, columns }: RestyledSheet,
    { start, end }: Range,
    first: number,
    last: number,
    change: Style | null,
    keep_plain: boolean,
  ): boolean {
    const wasm = this.wasm();
    const column = columns[first];
    const own = wasm.rangeStyleIds(handle, start.row, first, end.row, last);
    this.on_call(own.length);

    let changed = new Uint32Array(own.length);
    if (change !== null) {
      const of_column = this.styles.ofColumn(column);
      const shown = own.map((number) => (number === NOT_LISTED ? of_column : number));
      changed = this.styles
        .changed(shown, change)
        .map((number, place) =>
          keep_plain && own[place] !== NOT_LISTED ? number : this.styles.stored(number, column),
        );
    }

    this.on_call(own.length);
    return wasm.remapRangeStyles(handle, start.row, first, end.row, last, own, changed);
  }
}
