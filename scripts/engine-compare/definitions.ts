import {
  deleteRemap,
  insertRemap,
  rangesIntersect,
  rebaseMovedRange,
  rebaseRangeSpan,
} from "../../packages/core/src/store/ranges.js";
import type { Range } from "../../packages/core/src/types/coordinates.js";
import type { DataModel } from "../../packages/core/src/types/data-model.js";
import type { PivotDefinition } from "../../packages/core/src/types/pivot.js";
import type { Axis, Rect } from "./types.js";

/** The names, tables, pivots and settings of a workbook, which the host sends and keeps. */

export interface DefinedName {
  name: string;
  scope: number | null;
  target: { formula: string } | { range: Range };
}

export interface DefinedTable {
  id: string;
  name: string;
  range: Range;
  header: boolean;
  totals: boolean;
  columns: string[];
}

export function sheetId(index: number): string {
  return `s${index}`;
}

export function sheetIndex(id: string): number {
  return Number(id.slice(1));
}

export function rangeOf(sheet: number, rect: Rect): Range {
  return {
    sheet: sheetId(sheet),
    start: { row: rect.row, col: rect.col },
    end: { row: rect.row + rect.rows - 1, col: rect.col + rect.cols - 1 },
  };
}

function name_key(name: string, scope: number | null): string {
  return `${scope ?? "workbook"}!${name.toLowerCase()}`;
}

function inside(inner: Range, outer: Range): boolean {
  return (
    inner.sheet === outer.sheet &&
    inner.start.row >= outer.start.row &&
    inner.end.row <= outer.end.row &&
    inner.start.col >= outer.start.col &&
    inner.end.col <= outer.end.col
  );
}

export class Definitions {
  names = new Map<string, DefinedName>();
  tables = new Map<string, DefinedTable>();
  pivots = new Map<number, PivotDefinition[]>();
  model: DataModel | undefined;

  clone(): Definitions {
    const copy = new Definitions();
    copy.names = new Map(this.names);
    copy.tables = new Map(this.tables);
    copy.pivots = new Map(this.pivots);
    copy.model = this.model;
    return copy;
  }

  setName(entry: DefinedName): void {
    this.names.set(name_key(entry.name, entry.scope), entry);
  }

  removeName(name: string, scope: number | null): void {
    this.names.delete(name_key(name, scope));
  }

  /** Takes over what the engine made of each name's formula, which it rewrites with the sheets. */
  refreshFormulas(source: (entry: DefinedName) => string | undefined): void {
    for (const [key, entry] of this.names) {
      if (!("formula" in entry.target)) continue;
      const formula = source(entry);
      if (formula !== undefined) this.names.set(key, { ...entry, target: { formula } });
    }
  }

  private range_names(): [string, DefinedName & { target: { range: Range } }][] {
    return [...this.names].filter(
      (entry): entry is [string, DefinedName & { target: { range: Range } }] =>
        "range" in entry[1].target,
    );
  }

  /** Carries every range through an insert (`delta` above 0) or a delete; gives the tables to send. */
  shift(axis: Axis, sheet: number, at: number, delta: number): { sent: string[]; gone: string[] } {
    const remap = delta > 0 ? insertRemap(at, delta) : deleteRemap(at, -delta);
    const core_axis = axis === "rows" ? "row" : "column";
    const id = sheetId(sheet);

    for (const [key, entry] of this.range_names()) {
      if (entry.target.range.sheet !== id) continue;
      const range = rebaseRangeSpan(entry.target.range, core_axis, remap);
      if (range) this.names.set(key, { ...entry, target: { range } });
      else this.names.delete(key);
    }

    const sent: string[] = [];
    const gone: string[] = [];

    for (const table of [...this.tables.values()]) {
      if (table.range.sheet !== id) continue;
      const range = rebaseRangeSpan(table.range, core_axis, remap);

      if (!range) {
        this.tables.delete(table.id);
        gone.push(table.id);
        continue;
      }

      const columns =
        axis === "cols" ? this.shifted_columns(table, remap, at, delta) : table.columns;
      this.tables.set(table.id, { ...table, range, columns });
      sent.push(table.id);
    }

    return { sent, gone };
  }

  private shifted_columns(
    table: DefinedTable,
    remap: (index: number) => number | null,
    at: number,
    delta: number,
  ): string[] {
    const { start, end } = table.range;
    if (delta < 0) return table.columns.filter((_, offset) => remap(start.col + offset) !== null);
    if (at <= start.col || at > end.col) return table.columns;
    const offset = at - start.col;
    const taken = new Set(table.columns);
    const added: string[] = [];

    for (let number = 1; added.length < delta; number++) {
      if (!taken.has(`Column${number}`)) added.push(`Column${number}`);
    }

    return [...table.columns.slice(0, offset), ...added, ...table.columns.slice(offset)];
  }

  /**
   * Carries every range through a move of whole rows or columns; null when
   * the move cuts a table, which Excel and the grid refuse.
   */
  move(axis: Axis, sheet: number, from: number, count: number, to: number): Definitions | null {
    const next = this.clone();
    const edit = { sheet: sheetId(sheet), from, count, to };
    const core_axis = axis === "rows" ? "row" : "column";

    for (const [key, entry] of next.range_names()) {
      const range = rebaseMovedRange(entry.target.range, core_axis, edit);
      next.names.set(key, { ...entry, target: { range } });
    }

    for (const table of next.tables.values()) {
      const { range } = table;
      if (range.sheet !== edit.sheet) continue;
      const [start, end] =
        axis === "rows" ? [range.start.row, range.end.row] : [range.start.col, range.end.col];
      const whole = from <= start && from + count > end;
      const landed = to > from ? to + count - 1 : to;
      const apart =
        (from + count <= start || from > end) && (landed < start || landed > end || to === end + 1);
      if (!whole && !apart) return null;
      next.tables.set(table.id, { ...table, range: rebaseMovedRange(range, core_axis, edit) });
    }

    return next;
  }

  /** Carries names inside a moved block; null when the block meets a table or cuts a name. */
  moveBlock(from: Range, to: Range): Definitions | null {
    for (const { range } of this.tables.values()) {
      if (rangesIntersect(range, from) || rangesIntersect(range, to)) return null;
    }

    const next = this.clone();
    for (const [key, entry] of next.range_names()) {
      const { range } = entry.target;
      if (inside(range, from) && !rangesIntersect(range, to)) {
        const down = to.start.row - from.start.row;
        const right = to.start.col - from.start.col;
        next.names.set(key, {
          ...entry,
          target: {
            range: {
              sheet: to.sheet,
              start: { row: range.start.row + down, col: range.start.col + right },
              end: { row: range.end.row + down, col: range.end.col + right },
            },
          },
        });
      } else if (rangesIntersect(range, from) || rangesIntersect(range, to)) return null;
    }

    return next;
  }

  /** Whether a table holds only part of the rectangle's rows, so its rows cannot be reordered. */
  refusesSort(rect: Range): boolean {
    return [...this.tables.values()].some(({ range, header, totals }) => {
      if (!rangesIntersect(range, rect)) return false;
      const body: Range = {
        sheet: range.sheet,
        start: { row: range.start.row + (header ? 1 : 0), col: range.start.col },
        end: { row: range.end.row - (totals ? 1 : 0), col: range.end.col },
      };

      return !inside(rect, body);
    });
  }

  /** Drops what a removed sheet held, and the names of its ranges. */
  dropSheet(sheet: number): void {
    const id = sheetId(sheet);
    for (const [key, { scope, target }] of [...this.names]) {
      if (scope === sheet || ("range" in target && target.range.sheet === id)) {
        this.names.delete(key);
      }
    }

    for (const table of [...this.tables.values()]) {
      if (table.range.sheet === id) this.tables.delete(table.id);
    }

    this.pivots.delete(sheet);
  }
}
