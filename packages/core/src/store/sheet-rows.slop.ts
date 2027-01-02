// Really wanted: Workbook::lines, and Workbook::edit with setRowLayout and updateSheetSettings.
/**
 * Heights, hidden rows, groups and frozen lines of sheets. The engine holds them, moves them with
 * their cells and undoes them. This only translates the operations of the document into its patches.
 */
import type { CellStore } from "@sheetwrite/wasm";

import { type FormulaAxisEdit, lineEditNumbers } from "../a1.js";
import { getEngine } from "../engine.js";
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, RowGroup, RowMetadata, Sheet } from "../types/document.js";
import {
  groupPatches,
  groupsOf,
  heightPatch,
  hiddenByHand,
  joinedPatches,
  LAST_ROW,
  POINTS_PER_PIXEL,
  type RowPatchRun,
  type RowRun,
  type RowSpan,
  readRowRuns,
  withRunsReplaced,
} from "./row-runs.slop.js";
import type { SheetRegistry } from "./sheet-registry.js";

/** One row and one column always scroll. */
const MAX_FROZEN_ROWS = LAST_ROW;
const MAX_FROZEN_COLUMNS = 16_383;
const MAX_GROUP_DEPTH = 7;

/** What a snapshot says about the rows of a sheet. */
export interface SavedRows {
  readonly heights?: ReadonlyMap<number, number>;
  readonly hidden?: ReadonlySet<number>;
  readonly groups?: readonly RowGroup[];
  readonly frozenRows?: number;
  readonly frozenCols?: number;
}

/** One setting of a sheet, in the list that `changeObjects` takes and gives. */
export interface SettingsChange {
  readonly type: "settings";
  readonly sheetId: SheetId;
  readonly put: SettingsPut;
}

type SettingsPut =
  | { readonly rows: readonly RowPatchRun[] }
  | { readonly frozen: { readonly rowCount?: number; readonly columnCount?: number } };

/**
 * The operations that restore what a move took from the settings of a sheet. `groups` are those
 * from before it, because an operation always names all of them.
 */
export function settingsOperations(
  { sheetId: sheet, put }: SettingsChange,
  groups: readonly RowGroup[],
): DocumentOp[] {
  if ("frozen" in put) {
    const { rowCount: frozenRows = 0, columnCount: frozenCols = 0 } = put.frozen;

    return [{ op: "setSheetMeta", sheet, patch: { frozenRows, frozenCols } }];
  }
  if (!("rows" in put)) return [];

  const operations: DocumentOp[] = [];
  for (const { firstIndex, lastIndex, settings } of put.rows) {
    const height = settings.height ? settings.height.points / POINTS_PER_PIXEL : undefined;
    const meta = {
      ...(height === undefined ? {} : { height }),
      ...(settings.isHidden ? { hidden: true } : {}),
    };
    for (let row = firstIndex; row <= lastIndex; row++) {
      operations.push({ op: "setRowMeta", sheet, row, meta });
    }
  }
  if (put.rows.some(({ settings }) => settings.groupDepth || settings.hasCollapsedGroup)) {
    operations.push({ op: "setSheetMeta", sheet, patch: { rowGroups: [...groups] } });
  }

  return operations;
}

/** The frozen lines of a waiting operation after someone else's edit, by the engine's own rule. */
export function frozenAfterEdit(
  sheet: SheetId,
  { frozenRows, frozenCols }: Pick<SavedRows, "frozenRows" | "frozenCols">,
  axis: "row" | "column",
  edit: FormulaAxisEdit,
): Pick<SavedRows, "frozenRows" | "frozenCols"> {
  if (!(axis === "row" ? frozenRows : frozenCols)) return {};

  const after = put_after_edit(sheet, frozen_put(frozenRows, frozenCols), axis, edit);
  if (!after || !("frozen" in after)) return {};

  const { rowCount, columnCount } = after.frozen;
  return axis === "row" ? { frozenRows: rowCount ?? 0 } : { frozenCols: columnCount ?? 0 };
}

/** The groups of a waiting operation after someone else's edit of rows. */
export function groupsAfterEdit(
  sheet: SheetId,
  groups: readonly RowGroup[],
  edit: FormulaAxisEdit,
): RowGroup[] {
  const after = put_after_edit(sheet, { rows: groupPatches([], groups) }, "row", edit);
  if (!after || !("rows" in after)) return [];

  return groupsOf(
    after.rows.map(({ firstIndex, lastIndex, settings }) => ({
      first: firstIndex,
      last: lastIndex,
      height: undefined,
      depth: settings.groupDepth ?? 0,
      hidden: settings.isHidden === true,
      belowCollapsed: settings.hasCollapsedGroup === true,
    })),
  );
}

function frozen_put(rows = 0, columns = 0): SettingsPut {
  return {
    frozen: {
      ...(rows > 0 ? { rowCount: Math.min(rows, MAX_FROZEN_ROWS) } : {}),
      ...(columns > 0 ? { columnCount: Math.min(columns, MAX_FROZEN_COLUMNS) } : {}),
    },
  };
}

/** A saved document can have more groups inside each other than a file. The inner ones go. */
function saved_group_patches(groups: readonly RowGroup[]): RowPatchRun[] {
  return groupPatches([], groups).map((patch) => {
    const { groupDepth: depth } = patch.settings;
    if (!depth || depth <= MAX_GROUP_DEPTH) return patch;

    return { ...patch, settings: { ...patch.settings, groupDepth: MAX_GROUP_DEPTH } };
  });
}

function put_after_edit(
  sheet: SheetId,
  put: SettingsPut,
  axis: "row" | "column",
  edit: FormulaAxisEdit,
): SettingsPut | undefined {
  const changes: SettingsChange[] = [{ type: "settings", sheetId: sheet, put }];
  const after = getEngine().objectChangesAfterEdit(
    JSON.stringify(changes),
    sheet,
    Uint32Array.from(lineEditNumbers(axis, edit)),
  );

  return after === undefined ? undefined : (JSON.parse(after) as SettingsChange[])[0]?.put;
}

type RowViews = Partial<
  Pick<Sheet, "rowHeights" | "hiddenRows" | "rowGroups" | "frozenRows" | "frozenCols">
>;

/** The fields of a sheet that show what the engine holds. */
export const ROW_VIEWS = [
  "rowHeights",
  "hiddenRows",
  "rowGroups",
  "frozenRows",
  "frozenCols",
] as const satisfies readonly (keyof Sheet)[];

/** The rows of a workbook that is opened, before the sheet shows those of the engine. */
export function savedRows({
  rowHeights: heights,
  hiddenRows: hidden,
  rowGroups: groups,
  frozenRows,
  frozenCols,
}: Sheet): SavedRows {
  return { heights, hidden, groups, frozenRows, frozenCols };
}

export class SheetRows {
  /** Read from the engine when somebody asks, until the sheet's settings change. */
  private readonly views = new Map<SheetId, RowViews>();
  /** Patches of single rows. An app can hide thousands of rows with one operation each. */
  private readonly waiting = new Map<SheetId, Map<number, RowPatchRun["settings"]>>();
  /** Kept while only single rows change. */
  private readonly collapsed = new Map<SheetId, readonly RowGroup[]>();
  /** Kept through changes, as reading them all takes long on a sheet with many. */
  private readonly all_runs = new Map<SheetId, readonly RowRun[]>();

  constructor(
    private readonly wasm: () => CellStore,
    private readonly sheets: SheetRegistry,
    private readonly by_peer: () => boolean,
  ) {}

  /** Gives the engine what a snapshot brought, and the sheet its views. */
  load(sheet: Sheet, saved: SavedRows): boolean {
    this.show(sheet);

    const rows = runs_of_saved_rows(saved);
    if (rows.length > 0 && !this.change(sheet.id, { rows })) return false;
    const groups = saved_group_patches(saved.groups ?? []);
    if (groups.length > 0 && !this.change(sheet.id, { rows: groups })) return false;

    const { frozenRows: rows_frozen = 0, frozenCols: columns_frozen = 0 } = saved;
    if (rows_frozen === 0 && columns_frozen === 0) return true;

    return this.setFrozen(sheet.id, rows_frozen, columns_frozen);
  }

  /** The runs of all rows with settings. */
  runs(sheet: SheetId): readonly RowRun[] {
    this.flush(sheet);
    let all = this.all_runs.get(sheet);
    if (!all) {
      all = this.read_runs(sheet, 0, LAST_ROW);
      this.all_runs.set(sheet, all);
    }

    return all;
  }

  /** How many rows and columns stay in sight. */
  frozen(sheet: SheetId): readonly [rows: number, columns: number] {
    const handle = this.sheets.handles.get(sheet);
    if (handle === undefined) return [0, 0];

    const frozen: { rowCount?: number; columnCount?: number } = JSON.parse(
      this.wasm().frozenPanes(handle),
    );

    return [frozen.rowCount ?? 0, frozen.columnCount ?? 0];
  }

  /** The settings of one row; undefined for a row without any. */
  row(sheet: SheetId, row: number): RowRun | undefined {
    this.flush(sheet);

    return this.read_runs(sheet, row, row)[0];
  }

  /** A row in a collapsed group stays hidden with it. */
  setRow(sheet: SheetId, row: number, meta: RowMetadata | null): void {
    const is_in_collapsed = this.collapsed_groups(sheet).some(
      ({ start, end }) => start <= row && row <= end,
    );
    this.patch_row(sheet, row, {
      height: heightPatch(meta?.height),
      isHidden: meta?.hidden === true || is_in_collapsed,
    });
  }

  setGroups(sheet: SheetId, groups: readonly RowGroup[]): boolean {
    const before = groupsOf(this.runs(sheet));

    return this.change(sheet, { rows: groupPatches(before, groups) });
  }

  setFrozen(sheet: SheetId, rows: number, columns: number): boolean {
    return this.change(sheet, frozen_put(rows, columns));
  }

  /** Sends the rows that wait. */
  flush(sheet: SheetId): boolean {
    const waiting = this.waiting.get(sheet);
    if (!waiting) return true;

    this.waiting.delete(sheet);
    const rows = [...waiting]
      .sort(([one], [other]) => one - other)
      .map(([row, settings]) => ({ firstIndex: row, lastIndex: row, settings }));

    const collapsed = this.collapsed.get(sheet);
    const is_done = this.change(sheet, { rows: joinedPatches(rows) });
    // Heights and marks of single rows change no group.
    if (collapsed) this.collapsed.set(sheet, collapsed);

    return is_done;
  }

  /** The engine says that the settings of this sheet changed. */
  forget(sheet: SheetId): void {
    this.views.delete(sheet);
    this.collapsed.delete(sheet);
    this.all_runs.delete(sheet);
  }

  removeSheet(sheet: SheetId): void {
    this.forget(sheet);
    this.waiting.delete(sheet);
  }

  private collapsed_groups(sheet: SheetId): readonly RowGroup[] {
    let groups = this.collapsed.get(sheet);
    if (!groups) {
      groups = groupsOf(this.runs(sheet)).filter((group) => group.collapsed);
      this.collapsed.set(sheet, groups);
    }

    return groups;
  }

  private patch_row(sheet: SheetId, row: number, settings: RowPatchRun["settings"]): void {
    let waiting = this.waiting.get(sheet);
    if (!waiting) {
      waiting = new Map();
      this.waiting.set(sheet, waiting);
    }
    waiting.set(row, { ...waiting.get(row), ...settings });
    this.views.delete(sheet);
  }

  private read_runs(sheet: SheetId, first: number, last: number): RowRun[] {
    const handle = this.sheets.handles.get(sheet);

    return handle === undefined ? [] : readRowRuns(this.wasm(), handle, first, last);
  }

  /** `known` after changes, which all lie between the first and the last of `rows`. */
  private with_changed(
    sheet: SheetId,
    known: readonly RowRun[],
    rows: readonly RowPatchRun[],
  ): readonly RowRun[] {
    if (rows.length === 0) return known;

    const first = Math.max(0, rows[0]!.firstIndex - 1);
    const last = Math.min(LAST_ROW, rows.at(-1)!.lastIndex + 1);

    return withRunsReplaced(known, first, last, this.read_runs(sheet, first, last));
  }

  private change(sheet: SheetId, put: SettingsPut): boolean {
    const changes: SettingsChange[] = [{ type: "settings", sheetId: sheet, put }];
    const answer: object = JSON.parse(
      this.wasm().changeObjects(JSON.stringify(changes), this.by_peer()),
    );
    const known = this.all_runs.get(sheet);
    this.forget(sheet);
    if (known)
      this.all_runs.set(sheet, this.with_changed(sheet, known, "rows" in put ? put.rows : []));

    return !("refused" in answer);
  }

  /**
   * Read-only views for apps. The grid, the painting and the XLSX package ask {@link runs}, which
   * costs one entry for rows that are alike. They end with the new TypeScript interface.
   */
  private show(sheet: Sheet): void {
    const read: { [Name in keyof Required<RowViews>]: () => RowViews[Name] } = {
      rowHeights: () => unless_empty(heights_of(this.runs(sheet.id))),
      hiddenRows: () => {
        const runs = this.runs(sheet.id);

        return unless_empty(rows_in(hiddenByHand(runs, groupsOf(runs))));
      },
      rowGroups: () => {
        const groups = groupsOf(this.runs(sheet.id));

        return groups.length > 0 ? groups : undefined;
      },
      frozenRows: () => this.frozen(sheet.id)[0] || undefined,
      frozenCols: () => this.frozen(sheet.id)[1] || undefined,
    };

    for (const name of ROW_VIEWS) {
      Object.defineProperty(sheet, name, {
        configurable: true,
        enumerable: true,
        get: () => {
          let views = this.views.get(sheet.id);
          if (!views) {
            views = {};
            this.views.set(sheet.id, views);
          }
          if (!(name in views)) Object.assign(views, { [name]: read[name]() });

          return views[name];
        },
      });
    }
  }
}

/** A file can have settings for each of a million rows, mostly the same ones. */
function runs_of_saved_rows({ heights, hidden }: SavedRows): RowPatchRun[] {
  const only_hidden = [...(hidden ?? [])].filter((row) => !heights?.has(row));
  const rows = Uint32Array.from([...(heights?.keys() ?? []), ...only_hidden]).sort();

  const runs: RowPatchRun[] = [];
  let [first, last, height, is_hidden] = [0, -1, undefined as number | undefined, false];
  const end_run = (): void => {
    if (last < first) return;
    runs.push({
      firstIndex: first,
      lastIndex: last,
      settings: {
        ...(height === undefined ? {} : { height: heightPatch(height) }),
        ...(is_hidden ? { isHidden: true } : {}),
      },
    });
  };

  for (const row of rows) {
    const own_height = heights?.get(row);
    const own_hidden = hidden?.has(row) ?? false;
    if (row !== last + 1 || own_height !== height || own_hidden !== is_hidden) {
      end_run();
      [first, height, is_hidden] = [row, own_height, own_hidden];
    }
    last = row;
  }
  end_run();

  return runs;
}

const unless_empty = <List extends { readonly size: number }>(list: List): List | undefined =>
  list.size > 0 ? list : undefined;

function heights_of(runs: readonly RowRun[]): Map<number, number> {
  const heights = new Map<number, number>();
  for (const { first, last, height } of runs) {
    if (height === undefined) continue;
    for (let row = first; row <= last; row++) heights.set(row, height);
  }

  return heights;
}

function rows_in(runs: readonly RowSpan[]): Set<number> {
  const rows = new Set<number>();
  for (const { first, last } of runs) {
    for (let row = first; row <= last; row++) rows.add(row);
  }

  return rows;
}
