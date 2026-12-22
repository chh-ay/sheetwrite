// Counts the dirty cells a transaction would add to paged sheets, so one over
// the limit is refused before anything changes.

import type { CellStore } from "@sheetwrite/wasm";

import { movedCellBounds, patchSheetId } from "../operation-facts.js";
import { restoreBlockFacts } from "../restore-block.js";
import { applySheetLifecycleOperation, createSheetLifecycleState } from "../sheet-lifecycle.js";
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, MutationIssue } from "../types/document.js";
import { deleteRemap, insertRemap, integerAt, moveRemap, normalizedRange } from "./ranges.js";
import type { SheetRegistry } from "./sheet-registry.js";
import { CELL_STATE_LOCAL_EDIT } from "./wire-tags.js";

// A sparse batch asks the engine about each cell (`cellState`) until it has
// made 128 probes and eight probes per dirty cell of the sheet. It then reads
// the sheet's dirty cells into a set once and checks the set. Below that
// point, measurements show the single reads cost less than the bulk read.
const SPARSE_BULK_MIN_PROBES = 128;
const SPARSE_BULK_DIRTY_RATIO = 8;

interface PagedDirtyPreflightState {
  handle: number | null;
  rows: number;
  cols: number;
  columnKeys: string[];
  dirty: number;
  additional: number;
  existing: Set<string> | null;
  seen: Set<string>;
  sparseProbes: number;
}

export class PagedDirtyPreflight {
  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
    private readonly dirtyCellLimit: number,
  ) {}

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
  }

  issue(patches: readonly DocumentOp[]): MutationIssue | null {
    const limit = this.dirtyCellLimit;
    const wasm_index_limit = 0xffff_ffff;
    const states = new Map<SheetId, PagedDirtyPreflightState>();
    const sheet_lifecycle = createSheetLifecycleState(this.sheets.workbook.sheets);
    const key_of = (row: number, col: number) => `${row}:${col}`;

    const state_for = (sheet: SheetId) => {
      const existing = states.get(sheet);
      if (existing) return existing;
      if (!this.sheets.handles.has(sheet)) return undefined;

      const meta = this.sheets.sheetMeta(sheet);

      const state: PagedDirtyPreflightState = {
        handle: this.sheets.handleOf(sheet),
        rows: meta.rowCount,
        cols: meta.columns.length,
        columnKeys: meta.columns.map((column) => column.key),
        dirty: this.wasm.pagedStats(this.sheets.handleOf(sheet))[2] ?? 0,
        additional: 0,
        existing: null,
        seen: new Set<string>(),
        sparseProbes: 0,
      };

      states.set(sheet, state);
      return state;
    };

    const issue = (actual: number): MutationIssue => ({
      kind: "resource-limit",
      severity: "error",
      resource: "paged-dirty-cells",
      actual: Math.min(Number.MAX_SAFE_INTEGER, actual),
      max: limit,
      message: `Paged dirty cells exceed the ${limit} cell limit`,
    });

    const invalid = (operation_index: number, message: string): MutationIssue => ({
      kind: "invalid-operation",
      severity: "error",
      operationIndex: operation_index,
      message,
    });

    const consume = (state: PagedDirtyPreflightState): MutationIssue | null => {
      const actual = state.dirty + state.additional + 1;
      if (actual > limit) return issue(actual);
      state.additional += 1;
      return null;
    };

    const materialize_existing = (state: PagedDirtyPreflightState): Set<string> => {
      if (state.existing) return state.existing;
      const existing = new Set<string>();
      if (state.handle !== null) {
        const coordinates = this.wasm.pagedDirtyCoordinates(state.handle);
        for (let index = 0; index + 1 < coordinates.length; index += 2) {
          existing.add(key_of(coordinates[index]!, coordinates[index + 1]!));
        }
      }

      state.existing = existing;
      state.dirty = existing.size;
      return existing;
    };

    const rebase_set = (
      source: ReadonlySet<string>,
      row_at: (row: number) => number | null,
      col_at: (col: number) => number | null,
    ) => {
      const rebased = new Set<string>();
      for (const encoded of source) {
        const separator = encoded.indexOf(":");
        const row = Number(encoded.slice(0, separator));
        const col = Number(encoded.slice(separator + 1));
        const next_row = row_at(row);
        const next_col = col_at(col);
        if (next_row !== null && next_col !== null) rebased.add(key_of(next_row, next_col));
      }

      return rebased;
    };

    const rebase_state = (
      state: PagedDirtyPreflightState,
      row_at: (row: number) => number | null,
      col_at: (col: number) => number | null,
    ) => {
      state.existing = rebase_set(materialize_existing(state), row_at, col_at);
      state.seen = rebase_set(state.seen, row_at, col_at);
      state.dirty = state.existing.size;
      state.additional = state.seen.size;
    };

    const add_sparse = (sheet: SheetId, row: number, col: number): MutationIssue | null => {
      const state = state_for(sheet);
      if (!state || row < 0 || col < 0 || row >= state.rows || col >= state.cols) return null;

      const key = key_of(row, col);
      if (state.seen.has(key)) return null;

      state.sparseProbes += 1;
      if (
        state.existing === null &&
        state.sparseProbes >=
          Math.max(SPARSE_BULK_MIN_PROBES, state.dirty * SPARSE_BULK_DIRTY_RATIO)
      ) {
        materialize_existing(state);
      }

      if (
        state.existing?.has(key) ||
        (state.existing === null &&
          state.handle !== null &&
          this.wasm.cellState(state.handle, row, col) === CELL_STATE_LOCAL_EDIT)
      ) {
        return null;
      }

      const rejection = consume(state);
      if (!rejection) state.seen.add(key);
      return rejection;
    };

    const rectangle_applies = (
      sheet: SheetId,
      start_row: number,
      start_col: number,
      rows: number,
      cols: number,
    ): boolean => {
      const state = state_for(sheet);
      return Boolean(
        state &&
        start_row >= 0 &&
        start_col >= 0 &&
        Number.isSafeInteger(rows) &&
        Number.isSafeInteger(cols) &&
        rows > 0 &&
        cols > 0 &&
        rows <= state.rows - start_row &&
        cols <= state.cols - start_col,
      );
    };

    const add_rectangle = (
      sheet: SheetId,
      start_row: number,
      start_col: number,
      rows: number,
      cols: number,
    ): MutationIssue | null => {
      if (rows === 1 && cols === 1) return add_sparse(sheet, start_row, start_col);

      const state = state_for(sheet);
      if (!state) return null;
      if (start_row < 0 || start_col < 0) return null;
      if (
        !Number.isSafeInteger(rows) ||
        !Number.isSafeInteger(cols) ||
        rows < 0 ||
        cols < 0 ||
        rows > Math.floor(Number.MAX_SAFE_INTEGER / Math.max(cols, 1))
      ) {
        return issue(Number.MAX_SAFE_INTEGER);
      }

      if (rows > state.rows - start_row || cols > state.cols - start_col) {
        const actual = state.dirty + state.additional + rows * cols;
        return actual > limit ? issue(actual) : null;
      }

      const existing = materialize_existing(state);
      for (let row = start_row; row < start_row + rows; row++) {
        for (let col = start_col; col < start_col + cols; col++) {
          const key = key_of(row, col);
          if (existing.has(key) || state.seen.has(key)) continue;
          const rejection = consume(state);
          if (rejection) return rejection;
          state.seen.add(key);
        }
      }

      return null;
    };

    for (let operation_index = 0; operation_index < patches.length; operation_index++) {
      const patch = patches[operation_index]!;

      if (patch.op === "addSheet") {
        if (applySheetLifecycleOperation(sheet_lifecycle, patch)?.ok !== true) continue;
        const snapshot = patch.sheet;
        const state: PagedDirtyPreflightState = {
          handle: null,
          rows: snapshot.rowCount,
          cols: snapshot.columns.length,
          columnKeys: snapshot.columns.map((column) => column.key),
          dirty: 0,
          additional: 0,
          existing: new Set<string>(),
          seen: new Set<string>(),
          sparseProbes: 0,
        };

        states.set(snapshot.id, state);
        for (const block of snapshot.cells) {
          for (const cell of block.cells) {
            const rejection = add_sparse(
              snapshot.id,
              block.startRow + cell.rowOffset,
              block.startCol + cell.colOffset,
            );
            if (rejection) return rejection;
          }
        }

        continue;
      }

      if (patch.op === "removeSheet") {
        if (applySheetLifecycleOperation(sheet_lifecycle, patch)?.ok !== true) continue;
        states.delete(patch.sheet);
        continue;
      }

      if (
        patch.op === "renameSheet" ||
        patch.op === "moveSheet" ||
        patch.op === "setSheetVisibility"
      ) {
        applySheetLifecycleOperation(sheet_lifecycle, patch);
        continue;
      }

      const sheet = patchSheetId(patch);
      if (
        sheet !== null &&
        (patch.op === "addRows" ||
          patch.op === "removeRows" ||
          patch.op === "moveRows" ||
          patch.op === "addColumns" ||
          patch.op === "removeColumns" ||
          patch.op === "moveColumns")
      ) {
        const state = state_for(sheet);
        if (!state) continue;
        const keep = (index: number) => index;
        if (patch.op === "addRows") {
          if (patch.at > state.rows || patch.count > wasm_index_limit - state.rows) {
            return invalid(operation_index, "addRows exceeds the current sheet bounds");
          }

          rebase_state(state, insertRemap(patch.at, patch.count), keep);
          state.rows += patch.count;
        } else if (patch.op === "removeRows") {
          if (patch.at > state.rows || patch.count > state.rows - patch.at) {
            return invalid(operation_index, "removeRows exceeds the current sheet bounds");
          }

          rebase_state(state, deleteRemap(patch.at, patch.count), keep);
          state.rows -= patch.count;
        } else if (patch.op === "moveRows") {
          if (
            patch.from > state.rows ||
            patch.count > state.rows - patch.from ||
            patch.to > state.rows - patch.count
          ) {
            return invalid(operation_index, "moveRows exceeds the current sheet bounds");
          }

          rebase_state(state, moveRemap(patch.from, patch.count, patch.to), keep);
        } else if (patch.op === "addColumns") {
          const inserted_keys = patch.columns.map((column) => column.key);
          if (
            patch.at > state.cols ||
            inserted_keys.length === 0 ||
            inserted_keys.length > wasm_index_limit - state.cols ||
            new Set([...state.columnKeys, ...inserted_keys]).size !==
              state.columnKeys.length + inserted_keys.length
          ) {
            return invalid(operation_index, "addColumns exceeds the current sheet bounds");
          }

          rebase_state(state, keep, insertRemap(patch.at, patch.columns.length));
          state.cols += patch.columns.length;
          state.columnKeys.splice(patch.at, 0, ...inserted_keys);
        } else if (patch.op === "removeColumns") {
          if (
            patch.at > state.cols ||
            patch.count > state.cols - patch.at ||
            patch.count === state.cols
          ) {
            return invalid(operation_index, "removeColumns exceeds the current sheet bounds");
          }

          rebase_state(state, keep, deleteRemap(patch.at, patch.count));
          state.cols -= patch.count;
          state.columnKeys.splice(patch.at, patch.count);
        } else {
          if (
            patch.from > state.cols ||
            patch.count > state.cols - patch.from ||
            patch.to > state.cols - patch.count
          ) {
            return invalid(operation_index, "moveColumns exceeds the current sheet bounds");
          }

          rebase_state(state, keep, moveRemap(patch.from, patch.count, patch.to));
          const moved_keys = state.columnKeys.splice(patch.from, patch.count);
          state.columnKeys.splice(patch.to, 0, ...moved_keys);
        }

        continue;
      }

      let rejection: MutationIssue | null = null;
      if (patch.op === "set") {
        rejection = add_sparse(patch.addr.sheet, patch.addr.row, patch.addr.col);
      } else if (patch.op === "setRange") {
        const range = normalizedRange(patch.range);
        const rows = range.end.row - range.start.row + 1;
        const cols = range.end.col - range.start.col + 1;
        if (
          !rectangle_applies(range.sheet, range.start.row, range.start.col, rows, cols) ||
          patch.cells.some(
            (cell) =>
              !integerAt(cell.rowOffset) ||
              !integerAt(cell.colOffset) ||
              cell.rowOffset >= rows ||
              cell.colOffset >= cols,
          )
        ) {
          continue;
        }

        for (const cell of patch.cells) {
          rejection = add_sparse(
            range.sheet,
            range.start.row + cell.rowOffset,
            range.start.col + cell.colOffset,
          );
          if (rejection) break;
        }
      } else if (patch.op === "setBlock" || patch.op === "restoreBlock") {
        const { block, range: source_range } =
          patch.op === "restoreBlock" ? restoreBlockFacts(patch) : patch;
        const range = patch.op === "restoreBlock" ? source_range : normalizedRange(source_range);

        rejection = add_rectangle(
          range.sheet,
          range.start.row,
          range.start.col,
          block.rowCount,
          block.colCount,
        );
      } else if (
        patch.op === "setRangeStyle" ||
        patch.op === "clearRange" ||
        patch.op === "permuteRows"
      ) {
        const range = normalizedRange(patch.range);

        rejection = add_rectangle(
          range.sheet,
          range.start.row,
          range.start.col,
          range.end.row - range.start.row + 1,
          range.end.col - range.start.col + 1,
        );
      } else if (patch.op === "moveCells") {
        // A block move writes the cells it leaves and the cells it lands on.
        for (const block of movedCellBounds(patch)) {
          rejection ??= add_rectangle(
            block.sheet,
            block.start.row,
            block.start.col,
            block.end.row - block.start.row + 1,
            block.end.col - block.start.col + 1,
          );
        }
      }

      if (rejection) return rejection;
    }

    return null;
  }
}
