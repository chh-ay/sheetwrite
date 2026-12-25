import type { MergeRect } from "./canvas-paint.js";
import { shownNumberFormat } from "./cell-look.js";
import { shownLook } from "./data-window-reads.js";
import type { AnchorCell, SelectionModel, SelRect } from "./selection.js";
import type { SheetwriteStore } from "./store.js";
import { mergesOverlap } from "./store/ranges.js";
import { dataRanges, NO_BORDERS, selectionBorderPatches } from "./style-borders.js";
import type { SheetId } from "./types/coordinates.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { BorderPreset } from "./types/grid.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Store } from "./types/store.js";
import type { Border, Borders, Style } from "./types/style.js";

const THIN: Border = { style: "thin" };
const ALL_BORDERS: Borders = { left: THIN, right: THIN, top: THIN, bottom: THIN };

export interface StyleActionsDeps {
  store: Store;
  loadable: SheetwriteStore | null;
  selection: () => SelectionModel;
  activeSheet: () => SheetId;
  sheet: () => Sheet;
  readOnly: () => boolean;
  /** In data rows. */
  merges: () => SelRect[];
  /** In view rows. */
  shownMerges: () => readonly MergeRect[];
  anchorCell: (row: number, col: number) => AnchorCell;
  toDataRow: (viewRow: number) => number;
  commit: (patches: DocumentOp[]) => void;
}

/**
 * Implements selection-scoped formatting and merge commands for toolbar and
 * context-menu actions without owning the public action surface.
 */
export class StyleActions {
  private readonly deps: StyleActionsDeps;

  constructor(deps: StyleActionsDeps) {
    this.deps = deps;
  }

  setBorders(preset: BorderPreset): void {
    const selection = this.deps.selection();
    if (this.deps.readOnly() || selection.isEmpty) return;
    if (preset === "none" || preset === "all") {
      this.applyStyle({ borders: preset === "none" ? NO_BORDERS : ALL_BORDERS });
      return;
    }

    const rects: SelRect[] = [];
    selection.forEachRect((rect) => rects.push(rect));

    this.deps.commit(selectionBorderPatches(this.deps, rects, preset));
  }

  clearAll(): void {
    const selection = this.deps.selection();
    if (this.deps.readOnly() || selection.isEmpty) return;
    const patches: DocumentOp[] = [];
    selection.forEachRect((rect) => {
      let start = this.deps.toDataRow(rect.r0);
      let previous = start;
      for (let row = rect.r0 + 1; row <= rect.r1 + 1; row++) {
        const next = row <= rect.r1 ? this.deps.toDataRow(row) : -1;
        if (row <= rect.r1 && next === previous + 1) {
          previous = next;
          continue;
        }
        patches.push({
          op: "clearRange",
          range: {
            sheet: this.deps.activeSheet(),
            start: { row: start, col: rect.c0 },
            end: { row: previous, col: rect.c1 },
          },
          contents: true,
          style: true,
        });
        start = next;
        previous = next;
      }
    });
    this.deps.commit(patches);
  }

  toggleBorder(): void {
    this.applyStyle({ borders: this.focus_look()?.border ? NO_BORDERS : ALL_BORDERS });
  }

  toggleStyle(prop: "bold" | "italic" | "underline" | "strikethrough"): void {
    const is_on = Boolean(this.focus_look()?.[prop]);
    const value = prop === "underline" ? (is_on ? "none" : "single") : !is_on;
    this.applyStyle({ font: { [prop]: value } });
  }

  /**
   * Changes what `change` sets in the look of the selected cells, or takes their own
   * formats away with `null`. As in Excel, the cells under a merged area get it too.
   */
  applyStyle(change: Style | null): void {
    const ranges = this.selected_ranges();
    if (ranges.length === 0) return;
    this.deps.commit(ranges.map((range) => ({ op: "setRangeStyle", range, style: change })));
  }

  /** Gives the selected cells the number format of their column back. */
  restoreNumberFormats(): void {
    const { columns } = this.deps.sheet();
    const code_of = (col: number): string => shownNumberFormat(null, columns[col]) ?? "General";

    const patches: DocumentOp[] = [];
    for (const { sheet, start, end } of this.selected_ranges()) {
      for (let first = start.col; first <= end.col;) {
        const code = code_of(first);
        let last = first;
        while (last < end.col && code_of(last + 1) === code) last += 1;

        const range = {
          sheet,
          start: { row: start.row, col: first },
          end: { row: end.row, col: last },
        };
        patches.push({ op: "setRangeStyle", range, style: { numberFormat: { code } } });
        first = last + 1;
      }
    }
    if (patches.length > 0) this.deps.commit(patches);
  }

  /** The selection in data rows, with the merged areas that it begins inside. */
  private selected_ranges(): Range[] {
    const selection = this.deps.selection();
    if (this.deps.readOnly() || selection.isEmpty) return [];

    const ranges: Range[] = [];
    selection.forEachRect((rect) => ranges.push(...dataRanges(this.deps, rect)));
    const rects = ranges.map(({ start, end }) => ({
      r0: start.row,
      c0: start.col,
      r1: end.row,
      c1: end.col,
    }));
    // A selection can begin inside a merged area, whose look is that of its first cell.
    const merges = this.deps
      .merges()
      .filter((merge) => rects.some((rect) => mergesOverlap(rect, merge)))
      .filter(({ r0, c0 }) => {
        const anchor = { r0, c0, r1: r0, c1: c0 };
        return !rects.some((rect) => mergesOverlap(rect, anchor));
      });

    const sheet = this.deps.activeSheet();
    for (const { r0, c0, r1, c1 } of merges) {
      ranges.push({ sheet, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } });
    }
    return ranges;
  }

  /** What the focused cell looks like. */
  private focus_look(): PaintedStyle | null {
    const focus = this.deps.selection().focusCell;
    if (focus === null) return null;

    const { dataRow: row, col } = this.deps.anchorCell(focus.row, focus.col);
    return shownLook(this.deps.store, { sheet: this.deps.activeSheet(), row, col });
  }

  unmergeSelection(): void {
    if (this.deps.readOnly()) return;
    const f = this.deps.selection().focusCell;
    const list = this.deps.merges();
    if (!f || list.length === 0) return;
    const row = this.deps.toDataRow(f.row);
    const merge = list.find(
      (candidate) =>
        row >= candidate.r0 &&
        row <= candidate.r1 &&
        f.col >= candidate.c0 &&
        f.col <= candidate.c1,
    );
    if (!merge) return;
    this.deps.commit([{ op: "removeMerge", sheet: this.deps.activeSheet(), merge }]);
  }
}
