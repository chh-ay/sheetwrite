import type { CellStore } from "@sheetwrite/wasm";

import { errorMessage } from "../error-text.js";
import { SheetwriteError } from "../errors.js";
import { cloneColumnFilter } from "../plain-data.js";
import type { CellScalar, ColumnFilter } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { RowGroup, Sheet, SortKey } from "../types/document.js";
import type { ResourceOwnerBytes } from "../types/store.js";
import {
  type EditOrigin,
  keptAfterEdit,
  keptWithRestored,
  type RemovedRows,
  removedRows,
  type RowEdit,
  rowsCarried,
  sortedAfterEdit,
  sortedWithRestored,
  withRowsBack,
} from "./applied-rows.js";
import {
  conditionCriterion,
  dynamicDateSpan,
  type FilterScope,
  filterScopes,
  keepOutsideAutoFilter,
  keepOutsideScopes,
} from "./autofilter.js";
import { EngineHiddenRows } from "./engine-hidden-rows.js";
import type { SheetRegistry } from "./sheet-registry.js";
import { sortKeyArguments } from "./sort-key-arguments.js";
import {
  FILTER_COMPARE,
  FILTER_CONTAINS,
  FILTER_CUSTOM,
  FILTER_EMPTY,
  FILTER_MONTHS,
  FILTER_NON_EMPTY,
  FILTER_VALUES,
  KIND_BOOL,
  KIND_NUMBER,
  KIND_STRING,
} from "./wire-tags.js";

const EMPTY_U32 = new Uint32Array(0);
const EMPTY_FILTERS: ReadonlyMap<number, ColumnFilter> = new Map();
const EMPTY_GROUPS: readonly RowGroup[] = [];
const ABSENT_VIEW_ROW = 0xffff_ffff;

/** The sheet's filter scopes that filter a column, with `filters` as the worksheet's. */
function active_scopes(meta: Sheet, filters: ReadonlyMap<number, ColumnFilter>): FilterScope[] {
  return filterScopes(meta, filters).filter((scope) => scope.filters.size > 0);
}

/** More removals than this are undone by applying the view to the rows that come back. */
const MAX_REMOVED = 100;

/**
 * Takes the record of the rows that an undo inserts. Undo goes back step by
 * step, so the rows have the numbers from right after their removal, and later
 * records are used up. There is no record from before someone else's row edit.
 */
function take_removed(
  removed: RemovedRows[],
  { at, count }: { readonly at: number; readonly count: number },
): RemovedRows | undefined {
  for (let index = removed.length - 1; index >= 0; index--) {
    const rows = removed[index]!;
    if (rows.at === at && rows.count === count) {
      removed.length = index;
      return rows;
    }
  }

  return undefined;
}

function filters_of(scopes: readonly FilterScope[]): AppliedView["filters"] {
  return scopes.flatMap((scope) => [...scope.filters]);
}

type PackedRowIndexKind = "empty" | "sparse" | "dense";

interface PackedRowIndex {
  readonly kind: PackedRowIndexKind;
  readonly storage: Uint32Array;
  logicalRows: number;
  valid: boolean;
}

interface PackedRowIndexShape {
  readonly kind: PackedRowIndexKind;
  readonly storageLength: number;
}

function packed_index_shape(logical_rows: number, survivors: number): PackedRowIndexShape {
  if (survivors === 0) return { kind: "empty", storageLength: 0 };

  const required_slots = survivors * 2;

  if (required_slots < 0x8000_0000) {
    let capacity = 1;
    while (capacity < required_slots) capacity *= 2;
    const storage_length = capacity * 2;
    if (storage_length < logical_rows) return { kind: "sparse", storageLength: storage_length };
  }

  return { kind: "dense", storageLength: logical_rows };
}

function hash_data_row(row: number): number {
  return Math.imul(row ^ (row >>> 16), 0x045d_9f3b) >>> 0;
}

const COMPARE_OP: Record<"gt" | "gte" | "lt" | "lte" | "eq" | "neq", number> = {
  gt: 0,
  gte: 1,
  lt: 2,
  lte: 3,
  eq: 4,
  neq: 5,
};

/**
 * What the filters and the sort gave when they last ran. As in Excel, an edit
 * doesn't run them again, so a row that no longer matches stays until the user
 * applies the view again.
 */
interface AppliedView {
  /** The rows that the filters keep, ascending; `null` without a filter. */
  readonly kept: Uint32Array | null;

  /** The kept rows in the order of the sort; `null` without one. */
  readonly sorted: Uint32Array | null;

  /** What gave these rows: each filtered column, of the sheet and its tables, and the sort. */
  readonly filters: readonly (readonly [col: number, filter: ColumnFilter])[];
  readonly sortKeys: readonly SortKey[];
}

const NOTHING_APPLIED: AppliedView = { kept: null, sorted: null, filters: [], sortKeys: [] };

interface ViewState {
  sortKeys: SortKey[];
  filters: Map<number, ColumnFilter>;
  hiddenRows: Set<number>;
  groups: RowGroup[];
  applied: AppliedView;

  /** Rows removed since the view was applied, the latest last, for an undo to put back. */
  removed: RemovedRows[];
}

/** Owns the mutable view permutation and its query configuration. */
export class StoreViewState {
  private readonly order_by_sheet = new Map<SheetId, Uint32Array>();
  private readonly row_index_by_sheet = new Map<SheetId, PackedRowIndex>();
  private readonly state_by_sheet = new Map<SheetId, ViewState>();
  private readonly engine_hidden_rows: EngineHiddenRows;

  private origin: EditOrigin = "own";

  /**
   * While an undo runs: each sheet whose rows or columns it changed, with the
   * rows that it brought back, ascending.
   */
  private rows_undone: Map<SheetId, Uint32Array> | null = null;

  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
  ) {
    this.engine_hidden_rows = new EngineHiddenRows(wasm, sheets);
  }

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
    this.engine_hidden_rows.replaceEngine(wasm);
  }

  /** Queue a sheet that was loaded or added with hidden rows of its own. */
  queueHiddenRows(sheet: SheetId): void {
    this.engine_hidden_rows.queue(sheet);
  }

  /** Whether a sheet waits for {@link flushHiddenRows}. */
  hasQueuedHiddenRows(): boolean {
    return this.engine_hidden_rows.hasQueued();
  }

  /** Send the hidden rows of the sheets changed since the last flush to the engine. */
  flushHiddenRows(): void {
    this.engine_hidden_rows.flush();
  }

  /** {@link flushHiddenRows} once a formula may read hidden rows; until then they stay queued. */
  flushHiddenRowsWhenRead(): void {
    this.engine_hidden_rows.flushWhenRead();
  }

  order(sheet: SheetId): Uint32Array | undefined {
    return this.order_by_sheet.get(sheet);
  }

  dataRowAt(sheet: SheetId, viewRow: number): number {
    const order = this.order_by_sheet.get(sheet);
    return order ? (order[viewRow] ?? viewRow) : viewRow;
  }

  viewRowOf(sheet: SheetId, dataRow: number): number | null {
    if (!Number.isInteger(dataRow) || dataRow < 0) return null;

    // A sheet keeps a valid index only while it has an order (`drop_order`).
    let index = this.row_index_by_sheet.get(sheet);
    if (!index?.valid) {
      const order = this.order_by_sheet.get(sheet);
      if (!order) {
        const meta = this.sheets.find(sheet);
        return meta !== undefined && dataRow < meta.rowCount ? dataRow : null;
      }

      const meta = this.sheets.sheetMeta(sheet);
      if (dataRow >= meta.rowCount) return null;
      index = this.rebuild_row_index(sheet, order, meta.rowCount, index);
    }

    if (dataRow >= index.logicalRows || index.kind === "empty") return null;

    if (index.kind === "dense") {
      const view_row = index.storage[dataRow]!;
      return view_row === ABSENT_VIEW_ROW ? null : view_row;
    }

    const capacity = index.storage.length / 2;
    const mask = capacity - 1;
    let slot = hash_data_row(dataRow) & mask;

    for (;;) {
      const at = slot * 2;
      const stored_data_row = index.storage[at]!;
      if (stored_data_row === ABSENT_VIEW_ROW) return null;
      if (stored_data_row === dataRow) return index.storage[at + 1]!;
      slot = (slot + 1) & mask;
    }
  }

  /** Bytes of the sheet's packed data-row-to-view-row index, for memory reports. */
  inverseIndexByteLength(sheet: SheetId): number {
    return this.row_index_by_sheet.get(sheet)?.storage.byteLength ?? 0;
  }

  columnFilters(sheet: SheetId): ReadonlyMap<number, ColumnFilter> {
    return this.state_by_sheet.get(sheet)?.filters ?? EMPTY_FILTERS;
  }

  rowGroups(sheet: SheetId): readonly RowGroup[] {
    return this.sheets.sheetMeta(sheet).rowGroups ?? EMPTY_GROUPS;
  }

  dataEdge(sheet: SheetId, row: number, col: number, dRow: number, dCol: number): number {
    const handle = this.sheets.handleOf(sheet);
    const order = this.order_by_sheet.get(sheet);
    if (order) return this.wasm.dataEdgeOrdered(handle, order, row, col, dRow, dCol);
    return this.wasm.dataEdge(handle, row, col, dRow, dCol);
  }

  viewRowCount(sheet: SheetId): number {
    return this.order_by_sheet.get(sheet)?.length ?? this.sheets.sheetMeta(sheet).rowCount;
  }

  hasView(sheet: SheetId): boolean {
    return this.order_by_sheet.has(sheet);
  }

  /** The sheet has other filters or sort keys, or the same ones again to apply them again. */
  filtersChanged(sheet: SheetId): void {
    const meta = this.sheets.sheetMeta(sheet);
    const state = this.ensure_state(sheet);
    state.sortKeys = meta.sortKeys?.map((key) => ({ ...key })) ?? [];
    state.filters = new Map(
      meta.filters?.map(([col, filter]) => [col, cloneColumnFilter(filter)]) ?? [],
    );
    this.take_hidden_rows(state, meta);

    // The undo of a row or column edit also puts back the filters, which didn't change.
    if (this.rows_undone?.has(sheet) && this.is_applied(state, meta)) this.show(sheet, state);
    else this.apply(sheet, state);
  }

  /** Rows were hidden or shown by hand, or a row group changed. */
  hiddenRowsChanged(sheet: SheetId): void {
    const state = this.ensure_state(sheet);
    this.take_hidden_rows(state, this.sheets.sheetMeta(sheet));
    this.show(sheet, state);
  }

  /**
   * Build the view of a sheet that was loaded with saved hidden rows, row
   * groups, filters (its own or its tables') or sort keys, as
   * {@link filtersChanged} does for a live edit. A sheet without them keeps
   * no view state.
   */
  sheetLoaded(sheet: SheetId): void {
    const meta = this.sheets.sheetMeta(sheet);
    if (
      (meta.hiddenRows?.size ?? 0) > 0 ||
      (meta.rowGroups?.length ?? 0) > 0 ||
      active_scopes(meta, new Map(meta.filters ?? [])).length > 0 ||
      (meta.sortKeys?.length ?? 0) > 0
    ) {
      this.filtersChanged(sheet);
    }
  }

  /** Filters and sort keys read cell values, so cells loaded after the sheet change the view. */
  cellsLoaded(sheet: SheetId): void {
    const state = this.state_by_sheet.get(sheet);
    if (state && (state.applied.kept !== null || state.applied.sorted !== null)) {
      this.apply(sheet, state);
    }
  }

  /**
   * The row edit already moved the hidden rows, row groups and tables in the
   * workbook. The rows shown stay where they are, and inserted rows show beside
   * their neighbour.
   */
  rowsChanged(sheet: SheetId, edit: RowEdit): void {
    const state = this.state_by_sheet.get(sheet);
    if (state === undefined) {
      this.engine_hidden_rows.viewChanged(sheet, null);
      return;
    }

    this.take_hidden_rows(state, this.sheets.sheetMeta(sheet));
    // Their edit moves rows, so a place no longer says which removal it was.
    if (this.origin === "someone-else") state.removed = [];

    const { kept, sorted } = state.applied;
    const undone = this.rows_undone;
    const removed =
      undone && edit.kind === "insert" ? take_removed(state.removed, edit) : undefined;
    if (removed) {
      state.applied = { ...state.applied, ...withRowsBack(kept, sorted, removed) };
      undone!.set(sheet, rowsCarried(undone!.get(sheet) ?? EMPTY_U32, edit));
    } else {
      // An undo takes records in turn; one of its own would stand in the way.
      if (edit.kind === "remove" && this.origin === "own" && (kept || sorted)) {
        state.removed.push(removedRows(kept, sorted, edit.at, edit.count));
        if (state.removed.length > MAX_REMOVED) state.removed.shift();
      }

      state.applied = {
        ...state.applied,
        kept: kept && keptAfterEdit(kept, edit),
        sorted: sorted && sortedAfterEdit(sorted, edit),
      };
      undone?.set(sheet, keptAfterEdit(undone.get(sheet) ?? EMPTY_U32, edit));
    }

    this.show_or_apply(sheet, state);
  }

  /** Says whose the operations up to the next transaction are; an undo ends with {@link finishUndo}. */
  startTransaction(origin: EditOrigin): void {
    this.origin = origin;
    this.rows_undone = origin === "undo" ? new Map() : null;
  }

  /** The filters and the sort decide on the rows that the undo brought back; the others stay. */
  finishUndo(): void {
    const undone = this.rows_undone;
    this.rows_undone = null;
    if (undone === null) return;

    for (const [sheet, rows] of undone) {
      const state = this.state_by_sheet.get(sheet);
      if (state && rows.length > 0) this.apply_to_restored(sheet, state, rows);
    }
  }

  /** Filters and sort keys go with their columns; those of a removed column go. */
  columnsChanged(sheet: SheetId, remap: (col: number) => number | null): void {
    const state = this.state_by_sheet.get(sheet);
    if (state === undefined) return;

    const meta = this.sheets.sheetMeta(sheet);
    const filters: Array<[number, ColumnFilter]> = [];
    for (const [col, filter] of meta.filters ?? []) {
      const moved = remap(col);
      if (moved !== null) filters.push([moved, filter]);
    }

    const sort_keys = state.sortKeys.flatMap((key) => {
      const moved = remap(key.col);
      return moved === null ? [] : [{ ...key, col: moved }];
    });

    meta.filters = filters;
    state.filters = new Map(filters);
    meta.sortKeys = sort_keys;
    state.sortKeys = sort_keys.map((key) => ({ ...key }));

    const undone = this.rows_undone;
    if (undone && !undone.has(sheet)) undone.set(sheet, EMPTY_U32);

    this.show_or_apply(sheet, state);
  }

  removeSheet(sheet: SheetId): void {
    this.state_by_sheet.delete(sheet);
    this.order_by_sheet.delete(sheet);
    this.row_index_by_sheet.delete(sheet);
    this.engine_hidden_rows.removeSheet(sheet);
  }

  resourceOwners(): ResourceOwnerBytes[] {
    let order_bytes = 0;
    let order_entries = 0;

    // The shown rows can be the kept or the sorted ones themselves.
    const row_lists = new Set(this.order_by_sheet.values());
    for (const { applied } of this.state_by_sheet.values()) {
      if (applied.kept) row_lists.add(applied.kept);
      if (applied.sorted) row_lists.add(applied.sorted);
    }

    for (const rows of row_lists) {
      order_bytes += rows.byteLength;
      order_entries += rows.length;
    }

    let inverse_bytes = 0;
    let inverse_entries = 0;

    for (const index of this.row_index_by_sheet.values()) {
      inverse_bytes += index.storage.byteLength;
      inverse_entries += index.storage.length;
    }

    let config_entries = 0;

    for (const state of this.state_by_sheet.values()) {
      config_entries +=
        state.sortKeys.length + state.filters.size + state.hiddenRows.size + state.groups.length;
    }

    return [
      {
        owner: "js.view.order",
        logicalBytes: order_bytes,
        allocatedBytes: order_bytes,
        entries: order_entries,
        measurement: "typed-array-byte-length",
      },
      {
        owner: "js.view.inverse-index",
        logicalBytes: inverse_bytes,
        allocatedBytes: inverse_bytes,
        entries: inverse_entries,
        measurement: "typed-array-byte-length",
      },
      {
        owner: "js.view.configuration",
        logicalBytes: 0,
        allocatedBytes: 0,
        entries: config_entries,
        measurement: "entry-count-only",
      },
    ];
  }

  dispose(): void {
    this.state_by_sheet.clear();
    this.order_by_sheet.clear();
    this.row_index_by_sheet.clear();
    this.engine_hidden_rows.dispose();
  }

  /**
   * The distinct values of a column, in first-seen order. With `rows` and
   * `counted`, also the style id of each value's first cell and how many
   * scanned rows hold each value, and the scan reads past `limit` values so
   * the counts cover every row; without `counted` both are empty.
   */
  distinctValues(
    sheet: SheetId,
    col: number,
    limit: number,
    rows?: { start: number; end: number },
    only?: Uint32Array,
    counted = false,
  ): { values: CellScalar[]; styles: Uint32Array; counts: Uint32Array } {
    const handle = this.sheets.handleOf(sheet);
    const column = rows
      ? this.wasm.distinctValuesInRows(handle, col, rows.start, rows.end, limit, only, counted)
      : this.wasm.distinctValues(handle, col, limit);
    const kinds = column.takeKinds();
    const numbers = column.takeNumbers();
    // Every text in one string, decoded once, then sliced by UTF-16 length.
    const text = column.takeTextJoined();
    const text_lengths = column.takeTextLengths();
    const styles = column.takeStyles();
    const counts = column.takeCounts();
    column.free();

    const out: CellScalar[] = new Array(kinds.length);
    let number_at = 0;
    let text_index = 0;
    let text_offset = 0;

    for (let i = 0; i < kinds.length; i++) {
      if (kinds[i] === KIND_NUMBER) out[i] = numbers[number_at++] ?? null;
      else if (kinds[i] === KIND_STRING) {
        const end = text_offset + (text_lengths[text_index++] ?? 0);
        out[i] = text.slice(text_offset, end);
        text_offset = end;
      } else if (kinds[i] === KIND_BOOL) out[i] = (numbers[number_at++] ?? 0) !== 0;
      else out[i] = null;
    }

    return { values: out, styles, counts };
  }

  /** The data rows of `sheet` that every filter in `filters` keeps, ascending. */
  filteredRows(sheet: SheetId, filters: ReadonlyMap<number, ColumnFilter>): Uint32Array {
    return this.run_filters(this.sheets.handleOf(sheet), filters);
  }

  private take_hidden_rows(state: ViewState, meta: Sheet): void {
    state.hiddenRows = new Set(meta.hiddenRows ?? []);
    state.groups = meta.rowGroups?.map((group) => ({ ...group })) ?? [];
  }

  /**
   * After an edit, which moves the filters and the sort with their columns. One
   * that went with its column or table has no effect on the rows any more.
   */
  private show_or_apply(sheet: SheetId, state: ViewState): void {
    const filters = filters_of(active_scopes(this.sheets.sheetMeta(sheet), state.filters));
    const { applied, sortKeys: sort_keys } = state;
    const lost_filter = filters.length !== applied.filters.length;
    const lost_sort = sort_keys.length !== applied.sortKeys.length;
    if (lost_filter || lost_sort) {
      this.apply(sheet, state);
      return;
    }

    state.applied = { ...applied, filters, sortKeys: sort_keys };
    this.show(sheet, state);
  }

  /** Whether the sheet still has the filters and the sort that gave the rows shown. */
  private is_applied({ filters, sortKeys: sort_keys, applied }: ViewState, meta: Sheet): boolean {
    const now = [filters_of(active_scopes(meta, filters)), sort_keys];
    return JSON.stringify(now) === JSON.stringify([applied.filters, applied.sortKeys]);
  }

  private apply(sheet: SheetId, state: ViewState): void {
    state.applied = this.run_view(sheet, state);
    state.removed = [];
    this.show(sheet, state);
  }

  /** Applies the view to the `restored` rows only; the others stay where they are. */
  private apply_to_restored(sheet: SheetId, state: ViewState, restored: Uint32Array): void {
    const { kept, sorted } = state.applied;
    if (kept === null && sorted === null) return;

    const fresh = this.run_view(sheet, state);
    const { rowCount: row_count } = this.sheets.sheetMeta(sheet);
    state.applied = {
      ...fresh,
      kept: kept && fresh.kept && keptWithRestored(kept, fresh.kept, restored, row_count),
      sorted:
        sorted && fresh.sorted && sortedWithRestored(sorted, fresh.sorted, restored, row_count),
    };

    this.show(sheet, state);
  }

  /** Runs the filters and the sort on the cells as they are now. */
  private run_view(sheet: SheetId, state: ViewState): AppliedView {
    const meta = this.sheets.sheetMeta(sheet);
    const scopes = active_scopes(meta, state.filters);
    if (state.sortKeys.length === 0 && scopes.length === 0) return NOTHING_APPLIED;

    const kept = this.kept_rows(sheet, scopes, meta.rowCount);
    return {
      kept,
      sorted: state.sortKeys.length > 0 ? this.sorted_rows(sheet, state.sortKeys, kept) : null,
      filters: filters_of(scopes),
      sortKeys: state.sortKeys,
    };
  }

  private kept_rows(
    sheet: SheetId,
    scopes: readonly FilterScope[],
    row_count: number,
  ): Uint32Array | null {
    const handle = this.sheets.handleOf(sheet);
    const [only] = scopes;
    if (only === undefined) return null;
    if (scopes.length === 1) {
      return keepOutsideAutoFilter(
        this.run_filters(handle, only.filters),
        only.autoFilter,
        row_count,
      );
    }

    const kept = scopes.map((scope) => ({
      kept: this.run_filters(handle, scope.filters),
      autoFilter: scope.autoFilter,
    }));
    return keepOutsideScopes(kept, row_count);
  }

  private sorted_rows(
    sheet: SheetId,
    keys: readonly SortKey[],
    kept: Uint32Array | null,
  ): Uint32Array {
    // To the engine, no rows mean all of them.
    if (kept?.length === 0) return EMPTY_U32;

    const { cols, ascending, list_lengths, list_entries } = sortKeyArguments(keys);
    return this.wasm.sortRowsMulti(
      this.sheets.handleOf(sheet),
      cols,
      ascending,
      kept ?? EMPTY_U32,
      list_lengths,
      list_entries,
    );
  }

  /** Shows the applied rows without those hidden by hand or by a row group. */
  private show(sheet: SheetId, state: ViewState): void {
    const { kept, sorted } = state.applied;
    this.engine_hidden_rows.viewChanged(sheet, kept);

    const rows = sorted ?? kept;
    const hidden = this.hidden_row_set(state);
    if (hidden === null) {
      if (rows === null) this.drop_order(sheet);
      else this.set_order(sheet, rows);
      return;
    }

    if (rows !== null) {
      this.set_order(
        sheet,
        rows.filter((row) => !hidden.has(row)),
      );
      return;
    }

    const shown: number[] = [];
    const { rowCount: row_count } = this.sheets.sheetMeta(sheet);
    for (let row = 0; row < row_count; row++) if (!hidden.has(row)) shown.push(row);
    this.set_order(sheet, Uint32Array.from(shown));
  }

  private run_filters(handle: number, filters: ReadonlyMap<number, ColumnFilter>): Uint32Array {
    if (filters.size === 1) {
      const [entry] = filters;
      const [col, filter] = entry!;
      if (filter.kind === "contains" && !filter.matchCase) {
        return this.wasm.filterRows(handle, col, filter.text);
      }
    }

    const count = filters.size;
    const cols = new Uint32Array(count);
    const kinds = new Uint8Array(count);
    const flags = new Uint8Array(count);
    const nums = new Float64Array(count);
    const num_counts = new Uint32Array(count);
    const text_counts = new Uint32Array(count);
    const value_nums: number[] = [];
    const value_texts: string[] = [];

    let i = 0;
    for (const [col, filter] of filters) {
      cols[i] = col;
      switch (filter.kind) {
        case "values": {
          kinds[i] = FILTER_VALUES;
          let includes_null = false;
          let number_count = 0;
          let text_count = 0;
          for (const value of filter.values) {
            if (value === null) includes_null = true;
            else if (typeof value === "number") {
              value_nums.push(value);
              number_count++;
            } else if (typeof value === "boolean") {
              value_texts.push(value ? "\0TRUE" : "\0FALSE");
              text_count++;
            } else {
              value_texts.push(value);
              text_count++;
            }
          }

          num_counts[i] = number_count;
          text_counts[i] = text_count;
          flags[i] = includes_null ? 1 : 0;
          break;
        }
        case "contains":
          kinds[i] = FILTER_CONTAINS;
          flags[i] = filter.matchCase ? 1 : 0;
          text_counts[i] = 1;
          value_texts.push(filter.text);
          break;
        case "compare":
          kinds[i] = FILTER_COMPARE;
          flags[i] = COMPARE_OP[filter.op];
          nums[i] = filter.value;
          break;
        case "empty":
          kinds[i] = FILTER_EMPTY;
          break;
        case "nonEmpty":
          kinds[i] = FILTER_NON_EMPTY;
          break;
        case "custom":
          kinds[i] = FILTER_CUSTOM;
          flags[i] = filter.join === "or" ? 1 : 0;
          text_counts[i] = filter.conditions.length;
          for (const condition of filter.conditions)
            value_texts.push(conditionCriterion(condition));
          break;
        case "dynamic": {
          // Relative spans compare serials; periods match months in Rust.
          const span = dynamicDateSpan(filter.type, new Date());
          if ("months" in span) {
            kinds[i] = FILTER_MONTHS;
            num_counts[i] = span.months.length;
            value_nums.push(...span.months);
          } else {
            kinds[i] = FILTER_CUSTOM;
            text_counts[i] = 2;
            value_texts.push(`>=${span.start}`, `<${span.end}`);
          }
          break;
        }
      }

      i++;
    }

    return this.wasm.filterRowsMulti(
      handle,
      cols,
      kinds,
      flags,
      nums,
      num_counts,
      text_counts,
      Float64Array.from(value_nums),
      value_texts,
    );
  }

  private hidden_row_set(state: ViewState): ReadonlySet<number> | null {
    let has_collapsed = false;
    for (const group of state.groups) {
      if (group.collapsed) {
        has_collapsed = true;
        break;
      }
    }

    if (!has_collapsed) return state.hiddenRows.size > 0 ? state.hiddenRows : null;

    const hidden = new Set<number>(state.hiddenRows);
    for (const group of state.groups) {
      if (!group.collapsed) continue;
      for (let row = group.start; row <= group.end; row++) hidden.add(row);
    }

    return hidden.size > 0 ? hidden : null;
  }

  private ensure_state(sheet: SheetId): ViewState {
    let state = this.state_by_sheet.get(sheet);
    if (!state) {
      const meta = this.sheets.sheetMeta(sheet);
      state = {
        sortKeys: meta.sortKeys?.map((key) => ({ ...key })) ?? [],
        filters: new Map(
          meta.filters?.map(([col, filter]) => [col, cloneColumnFilter(filter)]) ?? [],
        ),
        hiddenRows: new Set(meta.hiddenRows ?? []),
        groups: meta.rowGroups?.map((group) => ({ ...group })) ?? [],
        applied: NOTHING_APPLIED,
        removed: [],
      };
      this.state_by_sheet.set(sheet, state);
    }

    return state;
  }

  private rebuild_row_index(
    sheet: SheetId,
    order: Uint32Array,
    logical_rows: number,
    reusable: PackedRowIndex | undefined,
  ): PackedRowIndex {
    if (logical_rows > ABSENT_VIEW_ROW || order.length > ABSENT_VIEW_ROW) {
      throw new SheetwriteError(
        "resource-limit",
        "store",
        errorMessage(
          "store-packed-row-index-limit",
          `sheet ${sheet} exceeds the packed inverse row limit of ${ABSENT_VIEW_ROW}`,
        ),
        { context: { sheet, limit: ABSENT_VIEW_ROW } },
      );
    }

    const shape = packed_index_shape(logical_rows, order.length);
    let index = reusable;
    if (!index || index.kind !== shape.kind || index.storage.length !== shape.storageLength) {
      index = {
        kind: shape.kind,
        storage: shape.storageLength === 0 ? EMPTY_U32 : new Uint32Array(shape.storageLength),
        logicalRows: logical_rows,
        valid: false,
      };
      this.row_index_by_sheet.set(sheet, index);
    } else {
      index.logicalRows = logical_rows;
    }

    if (index.kind === "empty") {
      index.valid = true;
      return index;
    }

    index.storage.fill(ABSENT_VIEW_ROW);
    if (index.kind === "dense") {
      for (let view_row = 0; view_row < order.length; view_row++) {
        const data_row = order[view_row]!;
        if (data_row >= logical_rows) {
          throw new RangeError(
            `view order for sheet ${sheet} contains out-of-bounds data row ${data_row}`,
          );
        }

        if (index.storage[data_row] !== ABSENT_VIEW_ROW) {
          throw new RangeError(
            `view order for sheet ${sheet} contains duplicate data row ${data_row}`,
          );
        }

        index.storage[data_row] = view_row;
      }
    } else {
      const capacity = index.storage.length / 2;
      const mask = capacity - 1;
      for (let view_row = 0; view_row < order.length; view_row++) {
        const data_row = order[view_row]!;
        if (data_row >= logical_rows) {
          throw new RangeError(
            `view order for sheet ${sheet} contains out-of-bounds data row ${data_row}`,
          );
        }

        let slot = hash_data_row(data_row) & mask;
        for (;;) {
          const at = slot * 2;
          const stored_data_row = index.storage[at]!;
          if (stored_data_row === data_row) {
            throw new RangeError(
              `view order for sheet ${sheet} contains duplicate data row ${data_row}`,
            );
          }

          if (stored_data_row === ABSENT_VIEW_ROW) {
            index.storage[at] = data_row;
            index.storage[at + 1] = view_row;
            break;
          }

          slot = (slot + 1) & mask;
        }
      }
    }

    index.valid = true;
    return index;
  }

  private set_order(sheet: SheetId, order: Uint32Array): void {
    this.order_by_sheet.set(sheet, order);
    const index = this.row_index_by_sheet.get(sheet);
    if (!index) return;

    const shape = packed_index_shape(this.sheets.sheetMeta(sheet).rowCount, order.length);
    if (index.kind !== shape.kind || index.storage.length !== shape.storageLength) {
      this.row_index_by_sheet.delete(sheet);
    } else {
      index.valid = false;
    }
  }

  private drop_order(sheet: SheetId): void {
    this.order_by_sheet.delete(sheet);
    this.row_index_by_sheet.delete(sheet);
  }
}
