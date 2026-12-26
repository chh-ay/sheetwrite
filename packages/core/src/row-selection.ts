import type { GeometryLayoutController } from "./geometry-layout-controller.js";
import { decodeRowOrder } from "./row-order.js";
import type { SelectionModel } from "./selection.js";
import type { CellAddress, SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { GridOptions } from "./types/grid-start.js";
import type { ContextMenuItem, RowSelectionChange } from "./types/grid.js";
import type { RowChecks, Theme } from "./types/render.js";
import type { Store } from "./types/store.js";

/** The row selection column's width at zoom 1, in CSS pixels. */
const ROW_CHECK_WIDTH = 28;

/**
 * One sheet's selected rows. `all` false: `rows` are the selected sheet rows.
 * `all` true: every row is selected but `rows`, so selecting every row of a
 * million-row sheet stores nothing per row.
 */
interface SheetRows {
  all: boolean;
  rows: Set<number>;
}

/** What `selectAll` covers: the rows the view shows, or every row of the sheet. */
export type SelectAllScope = "visible" | "all";

export interface RowSelectionDeps {
  /** The active sheet. */
  sheet: () => Sheet;
  /** A sheet by id, for the API's `sheet` argument; undefined when there is none. */
  sheetById: (id: SheetId) => Sheet | undefined;
  /** Rows the view shows, after filters and hidden rows. */
  viewRowCount: () => number;
  /** The sheet row view row `viewRow` shows. */
  toDataRow: (viewRow: number) => number;
  /** The view row that shows sheet row `sheetRow`, or null while hidden. */
  toViewRow: (sheetRow: number) => number | null;
  /** The view row at viewport `y`, below the column header, or -1 past the last row. */
  rowAtY: (y: number) => number;
  /** The active cell's view row and column, or null. */
  focus: () => { row: number; col: number } | null;
  /** The first column the view shows. */
  firstCol: () => number;
  /** Make view row `row` the active cell's, in the first column, and scroll to it. */
  focusRow: (row: number) => void;
  zoom: () => number;
  /** The layout point of a client point: x from the row header's side, y from the top. */
  layoutPoint: (clientX: number, clientY: number) => { x: number; y: number };
  /** The corner box's middle, in client pixels, where its menu opens from the keyboard. */
  cornerPoint: () => { clientX: number; clientY: number };
  rowHeaderWidth: () => number;
  headerHeight: () => number;
  /** Repaint the gutter and the accessibility mirror. */
  repaint: () => void;
  emit: (event: RowSelectionChange) => void;
  /** Open a menu at a client point; false when menus are off. */
  openMenu: (items: readonly ContextMenuItem[], clientX: number, clientY: number) => boolean;
}

/**
 * The grid's side of the column, named as the interaction sessions'
 * dependencies name it, so the grid hands it those.
 */
export interface RowSelectionGrid {
  viewportEl: HTMLElement;
  geometry: Pick<GeometryLayoutController, "viewportX" | "rightToLeft">;
  store: Pick<Store, "getWorkbook">;
  selection: () => Pick<SelectionModel, "focusCell" | "selectCell">;
  activeSheet: () => SheetId;
  sheet: () => Sheet;
  theme: () => Theme;
  zoom: () => number;
  rowCount: () => number;
  toDataRow: (viewRow: number) => number;
  toViewRow: (sheetRow: number) => number | null;
  firstCol: () => number;
  rowAtOffset: (contentY: number) => number;
  contentYAt: (viewportY: number) => number;
  emitSelection: () => void;
  scrollToCell: (addr: CellAddress) => void;
  scheduleRender: () => void;
}

/** Where the column's changes go: the event's listeners, the menu, the paint and the accessibility mirror. */
export interface RowSelectionOutlets {
  listeners: ReadonlySet<(event: RowSelectionChange) => void>;
  menu: { openMenu(items: readonly ContextMenuItem[], clientX: number, clientY: number): boolean };
  readWindows: { invalidate(): void };
  mirror: { bumpVersion(): void };
}

/** How much the row header grows for the column at `zoom`: nothing while `option` is off. */
export function rowCheckWidth(option: GridOptions["rowSelection"], zoom: number): number {
  return option ? Math.round(ROW_CHECK_WIDTH * zoom) : 0;
}

/** The column `GridOptions.rowSelection` asks for, or null while it is off. */
export function createRowSelection(
  option: GridOptions["rowSelection"],
  grid: RowSelectionGrid,
  out: RowSelectionOutlets,
): RowSelection | null {
  if (!option) return null;
  const view_rect = (): DOMRect => grid.viewportEl.getBoundingClientRect();
  const deps: RowSelectionDeps = {
    sheet: grid.sheet,
    sheetById: (id) => grid.store.getWorkbook().sheets.find((sheet) => sheet.id === id),
    viewRowCount: grid.rowCount,
    toDataRow: grid.toDataRow,
    toViewRow: grid.toViewRow,
    rowAtY: (y) => {
      const row = grid.rowAtOffset(Math.max(0, grid.contentYAt(y)));
      return row < grid.rowCount() ? row : -1;
    },
    focus: () => grid.selection().focusCell,
    firstCol: grid.firstCol,
    focusRow: (row) => {
      const col = grid.firstCol();
      grid.selection().selectCell(row, col);
      grid.emitSelection();
      grid.scrollToCell({ sheet: grid.activeSheet(), row, col });
    },
    zoom: grid.zoom,
    layoutPoint: (client_x, client_y) => {
      const rect = view_rect();
      return { x: grid.geometry.viewportX(client_x, rect), y: client_y - rect.top };
    },
    cornerPoint: () => {
      const rect = view_rect();
      const half = rowCheckWidth(option, grid.zoom()) / 2;
      const x = grid.geometry.rightToLeft ? rect.right - half : rect.left + half;
      return { clientX: x, clientY: rect.top + grid.theme().headerHeight / 2 };
    },
    rowHeaderWidth: () => grid.theme().rowHeaderWidth,
    headerHeight: () => grid.theme().headerHeight,
    repaint: () => {
      out.readWindows.invalidate();
      out.mirror.bumpVersion();
      grid.scheduleRender();
    },
    emit: (event) => {
      for (const listener of out.listeners) listener(event);
    },
    openMenu: (items, client_x, client_y) => out.menu.openMenu(items, client_x, client_y),
  };
  return new RowSelection(deps, option === true ? "visible" : (option.selectAll ?? "visible"));
}

/**
 * The row selection column (`GridOptions.rowSelection`): a checkbox per row
 * at the start of the row header and a select-all box in the corner, the
 * rows each sheet has selected, and the keys, pointer and menu that change
 * them. Rows are sheet rows, so a selection survives sorting, filtering and
 * hiding; inserted, deleted, moved and sorted rows carry their state with
 * them, and undo carries it back.
 */
export class RowSelection {
  private readonly deps: RowSelectionDeps;
  private readonly scope: SelectAllScope;
  private readonly sheets = new Map<SheetId, SheetRows>();
  /** The keyboard is on a checkbox: the active row's, or the select-all box. */
  private check_focus: "row" | "all" | null = null;

  constructor(deps: RowSelectionDeps, scope: SelectAllScope) {
    this.deps = deps;
    this.scope = scope;
  }

  /** The column's width at the zoom, which the row header grows by. */
  get width(): number {
    return Math.round(ROW_CHECK_WIDTH * this.deps.zoom());
  }

  /** `Grid.getSelectedRows`: a sheet's checked rows, the active sheet's by default. */
  selectedRows(id?: SheetId): number[] {
    const sheet = this.sheet_of(id);
    return sheet === undefined ? [] : this.rows(sheet);
  }

  /** `Grid.setSelectedRows`. */
  setSelectedRows(rows: readonly number[], id?: SheetId): void {
    const sheet = this.sheet_of(id);
    if (sheet !== undefined) this.set(rows, sheet);
  }

  /** `Grid.selectAllRows`: `visibleOnly` overrides the `selectAll` option. */
  selectAllRows(options?: { visibleOnly?: boolean }): void {
    const visible_only = options?.visibleOnly;
    this.selectAll(visible_only === undefined ? this.scope : visible_only ? "visible" : "all");
  }

  private sheet_of(id: SheetId | undefined): Sheet | undefined {
    return id === undefined ? this.deps.sheet() : this.deps.sheetById(id);
  }

  /** Whether the keyboard is on a checkbox, so the active cell is not where screen readers are. */
  get checkFocus(): "row" | "all" | null {
    return this.check_focus;
  }

  private rows_of(sheet: SheetId): SheetRows {
    let rows = this.sheets.get(sheet);
    if (rows === undefined) {
      rows = { all: false, rows: new Set() };
      this.sheets.set(sheet, rows);
    }
    return rows;
  }

  /** The sheet row of an AutoFilter's header, which has no checkbox, or -1. */
  private header_row(sheet: Sheet): number {
    const range = sheet.autoFilter?.range;
    return range === undefined ? -1 : Math.min(range.start.row, range.end.row);
  }

  private selectable(sheet: Sheet, row: number): boolean {
    return row >= 0 && row < sheet.rowCount && row !== this.header_row(sheet);
  }

  /** Whether sheet row `row` of the active sheet is selected. */
  has(row: number, sheet: Sheet = this.deps.sheet()): boolean {
    const rows = this.sheets.get(sheet.id);
    if (rows === undefined || !this.selectable(sheet, row)) return false;
    return rows.all !== rows.rows.has(row);
  }

  /** The selected sheet rows of a sheet, ascending. */
  rows(sheet: Sheet = this.deps.sheet()): number[] {
    const state = this.sheets.get(sheet.id);
    if (state === undefined) return [];
    if (!state.all) {
      return [...state.rows].filter((row) => this.selectable(sheet, row)).sort((a, b) => a - b);
    }
    const rows: number[] = [];
    for (let row = 0; row < sheet.rowCount; row++) {
      if (!state.rows.has(row) && this.selectable(sheet, row)) rows.push(row);
    }
    return rows;
  }

  /** How many rows of a sheet are selected, without listing them. */
  count(sheet: Sheet = this.deps.sheet()): number {
    const state = this.sheets.get(sheet.id);
    if (state === undefined) return 0;
    let unselectable_listed = 0;
    for (const row of state.rows) if (!this.selectable(sheet, row)) unselectable_listed++;
    const header = this.header_row(sheet) >= 0 && this.header_row(sheet) < sheet.rowCount ? 1 : 0;
    return state.all
      ? sheet.rowCount - header - (state.rows.size - unselectable_listed)
      : state.rows.size - unselectable_listed;
  }

  /**
   * Make `rows` the selection of a sheet, as the API sets it; rows out of
   * the sheet and an AutoFilter's header row are left out.
   */
  set(rows: readonly number[], sheet: Sheet = this.deps.sheet()): void {
    const next = new Set(
      rows.filter((row) => Number.isInteger(row) && this.selectable(sheet, row)),
    );
    this.replace(sheet, { all: false, rows: next });
  }

  /**
   * Select every row (`all`), or the rows the view shows (`visible`): with
   * no filter and no hidden rows they are the same, and either is stored as
   * every row.
   */
  selectAll(scope: SelectAllScope = this.scope): void {
    const sheet = this.deps.sheet();
    const count = this.deps.viewRowCount();
    if (scope === "all" || count >= sheet.rowCount) {
      this.replace(sheet, { all: true, rows: new Set() });
      return;
    }
    const rows = new Set<number>();
    for (let view = 0; view < count; view++) {
      const row = this.deps.toDataRow(view);
      if (this.selectable(sheet, row)) rows.add(row);
    }
    this.replace(sheet, { all: false, rows });
  }

  clear(sheet: Sheet = this.deps.sheet()): void {
    this.replace(sheet, { all: false, rows: new Set() });
  }

  /** Check or uncheck sheet row `row`. */
  toggle(row: number): void {
    const sheet = this.deps.sheet();
    if (!this.selectable(sheet, row)) return;
    const state = this.rows_of(sheet.id);
    const before = this.has(row, sheet);
    if (state.rows.has(row)) state.rows.delete(row);
    else state.rows.add(row);
    this.changed(sheet, before ? [] : [row], before ? [row] : []);
  }

  /** The select-all box: checked rows uncheck, otherwise `selectAll` checks them. */
  toggleAll(): void {
    if (this.all_state() === 0) this.selectAll();
    else this.clear();
  }

  /**
   * Whether the rows the select-all box covers are all checked (1), none
   * (0) or some (2). It counts from the selection, not the rows, so a
   * paint of a million-row sheet reads only the rows that differ.
   */
  private all_state(): 0 | 1 | 2 {
    const sheet = this.deps.sheet();
    const state = this.sheets.get(sheet.id);
    if (state === undefined) return 0;
    const header = this.header_row(sheet);
    const view_count = this.deps.viewRowCount();
    const shows_all = view_count >= sheet.rowCount;
    const covered =
      this.scope === "all" || shows_all
        ? sheet.rowCount - (header >= 0 && header < sheet.rowCount ? 1 : 0)
        : view_count - (header >= 0 && this.deps.toViewRow(header) !== null ? 1 : 0);
    let listed = 0;
    for (const row of state.rows) {
      if (!this.selectable(sheet, row)) continue;
      if (this.scope === "all" || shows_all || this.deps.toViewRow(row) !== null) listed++;
    }
    const checked = state.all ? covered - listed : listed;
    if (checked <= 0) return 0;
    return checked >= covered ? 1 : 2;
  }

  /** The column's boxes for view rows `rows`, for a paint. */
  checks(rows: { start: number; end: number }): RowChecks {
    const sheet = this.deps.sheet();
    const states = new Uint8Array(Math.max(0, rows.end - rows.start));
    const focus = this.check_focus === "row" ? (this.deps.focus()?.row ?? -1) : -1;
    for (let view = rows.start; view < rows.end; view++) {
      const row = this.deps.toDataRow(view);
      states[view - rows.start] = !this.selectable(sheet, row) ? 2 : this.has(row, sheet) ? 1 : 0;
    }
    return {
      width: this.width,
      states,
      all: this.all_state(),
      focus: focus >= rows.start && focus < rows.end ? focus - rows.start : -1,
      allFocused: this.check_focus === "all",
    };
  }

  /** The sheet row view row `row` shows, which a checkbox's name counts by. */
  sheetRowOf(row: number): number {
    return this.deps.toDataRow(row);
  }

  /** Whether view row `row` is checked, or null where it has no checkbox, for the accessibility mirror. */
  rowState(row: number): boolean | null {
    const sheet = this.deps.sheet();
    const sheet_row = this.deps.toDataRow(row);
    return this.selectable(sheet, sheet_row) ? this.has(sheet_row, sheet) : null;
  }

  /** The select-all box's state for the accessibility mirror. */
  allState(): boolean | "mixed" {
    const state = this.all_state();
    return state === 2 ? "mixed" : state === 1;
  }

  /**
   * A press in the row header's checkbox column or on the corner box. On a
   * touch screen the whole row header cell and the whole corner are the
   * targets, so a finger reaches them at the sheet's row height.
   */
  pointerDown(event: PointerEvent, x: number, y: number, touch: boolean): boolean {
    const reach = touch ? this.deps.rowHeaderWidth() : this.width;
    const modified = event.button !== 0 || event.shiftKey || event.ctrlKey || event.metaKey;
    if (modified || x < 0 || x >= reach) {
      this.leave();
      return false;
    }
    event.preventDefault();
    if (y < this.deps.headerHeight()) {
      this.check_focus = null;
      this.toggleAll();
      return true;
    }
    const view = this.deps.rowAtY(y);
    if (view < 0) return false;
    this.check_focus = null;
    this.toggle(this.deps.toDataRow(view));
    return true;
  }

  /**
   * A right-click or long press on the corner box opens both ways to select
   * every row and the way to clear them, whatever `selectAll` makes the box do.
   */
  contextMenu(event: MouseEvent): boolean {
    const { x, y } = this.deps.layoutPoint(event.clientX, event.clientY);
    if (x < 0 || x >= this.deps.rowHeaderWidth() || y < 0 || y >= this.deps.headerHeight()) {
      return false;
    }
    return this.open_menu(event.clientX, event.clientY) && (event.preventDefault(), true);
  }

  private open_menu(client_x: number, client_y: number): boolean {
    const sheet = this.deps.sheet();
    const shown = this.deps.viewRowCount();
    const header = this.header_row(sheet) >= 0 ? 1 : 0;
    const visible = Math.max(
      0,
      shown - (this.deps.toViewRow(this.header_row(sheet)) !== null ? header : 0),
    );
    const total = Math.max(0, sheet.rowCount - header);
    // With no row filtered out or hidden, the visible rows are all the rows.
    const select_visible: ContextMenuItem[] =
      visible < total
        ? [
            {
              id: "select-visible-rows",
              label: `Select visible rows (${visible.toLocaleString()})`,
              icon: "selectVisibleRows",
              onClick: () => this.selectAll("visible"),
            },
          ]
        : [];
    return this.deps.openMenu(
      [
        ...select_visible,
        {
          id: "select-all-rows",
          label: `Select all rows (${total.toLocaleString()})`,
          icon: "selectAllRows",
          onClick: () => this.selectAll("all"),
        },
        {
          id: "clear-row-selection",
          label: "Clear selection",
          icon: "clearRowSelection",
          disabled: this.count(sheet) === 0,
          onClick: () => this.clear(),
        },
      ],
      client_x,
      client_y,
    );
  }

  /**
   * The checkbox column's keys. Left from the first column moves onto the
   * active row's checkbox; there Up and Down move between rows and up onto
   * the select-all box, Space toggles, the context menu key or Shift+F10 on
   * the select-all box opens its menu, and Right, Escape or Tab move back
   * to the cells.
   */
  keyDown(event: KeyboardEvent): boolean {
    if (event.ctrlKey || event.metaKey || event.altKey) {
      this.leave();
      return false;
    }
    const focus = this.deps.focus();
    if (this.check_focus === null) {
      if (event.key !== "ArrowLeft" || event.shiftKey || focus === null) return false;
      if (focus.col !== this.deps.firstCol()) return false;
      this.check_focus = "row";
      this.deps.repaint();
      event.preventDefault();
      return true;
    }
    const sheet = this.deps.sheet();
    const key = event.key;
    if (key === "ArrowRight" || key === "Escape" || key === "Tab") {
      this.check_focus = null;
      this.deps.repaint();
      if (key !== "Tab") event.preventDefault();
      return key !== "Tab";
    }
    if (key === " " || key === "Enter") {
      if (this.check_focus === "all") this.toggleAll();
      else if (focus !== null) this.toggle(this.deps.toDataRow(focus.row));
    } else if (key === "ArrowUp" || key === "ArrowDown") {
      const row = focus?.row ?? 0;
      const first = this.selectable(sheet, this.deps.toDataRow(0)) ? 0 : 1;
      if (key === "ArrowUp" && (this.check_focus === "all" || row <= first)) {
        this.check_focus = "all";
      } else if (key === "ArrowDown" && this.check_focus === "all") {
        this.check_focus = "row";
        this.deps.focusRow(first);
      } else {
        const next = Math.max(
          0,
          Math.min(this.deps.viewRowCount() - 1, row + (key === "ArrowUp" ? -1 : 1)),
        );
        this.deps.focusRow(next);
      }
      this.deps.repaint();
    } else if (
      (key === "ContextMenu" || (key === "F10" && event.shiftKey)) &&
      this.check_focus === "all"
    ) {
      const { clientX: client_x, clientY: client_y } = this.deps.cornerPoint();
      this.open_menu(client_x, client_y);
    } else {
      // Any other key goes back to the cells and does what it does there.
      this.leave();
      return false;
    }
    event.preventDefault();
    return true;
  }

  /** A press in the cells, or another way the active cell moved: the keyboard leaves the checkboxes. */
  leave(): void {
    if (this.check_focus === null) return;
    this.check_focus = null;
    this.deps.repaint();
  }

  /**
   * A committed change: inserted, deleted, moved and sorted rows carry their
   * checks with them, on every sheet, and a removed sheet drops its rows.
   */
  applyOps(ops: readonly DocumentOp[]): void {
    for (const op of ops) {
      if (op.op === "addRows" || op.op === "removeRows" || op.op === "moveRows") {
        const state = this.sheets.get(op.sheet);
        if (state === undefined) continue;
        state.rows = shift_rows(state.rows, op);
        // A row added under "every row" is not one the user selected.
        if (op.op === "addRows" && state.all) {
          for (let row = op.at; row < op.at + op.count; row++) state.rows.add(row);
        }
      } else if (op.op === "permuteRows") {
        const state = this.sheets.get(op.range.sheet);
        const order = decodeRowOrder(op);
        if (state === undefined || order === null) continue;
        const start = Math.min(op.range.start.row, op.range.end.row);
        const moved = new Set<number>();
        for (const row of state.rows) {
          if (row < start || row >= start + order.length) moved.add(row);
        }
        for (let index = 0; index < order.length; index++) {
          if (state.rows.has(start + order[index]!)) moved.add(start + index);
        }
        state.rows = moved;
      } else if (op.op === "removeSheet") {
        this.sheets.delete(op.sheet);
      }
    }
  }

  private replace(sheet: Sheet, next: SheetRows): void {
    const before = new Set(this.rows(sheet));
    this.sheets.set(sheet.id, next);
    const after = this.rows(sheet);
    const added = after.filter((row) => !before.has(row));
    const kept = new Set(after);
    const removed = [...before].filter((row) => !kept.has(row));
    this.changed(sheet, added, removed);
  }

  private changed(sheet: Sheet, added: number[], removed: number[]): void {
    this.deps.repaint();
    if (added.length === 0 && removed.length === 0) return;
    this.deps.emit({ sheet: sheet.id, rows: this.rows(sheet), added, removed });
  }
}

/** `rows` after rows are added, removed or moved by `op`. */
function shift_rows(
  rows: ReadonlySet<number>,
  op: Extract<DocumentOp, { op: "addRows" | "removeRows" | "moveRows" }>,
): Set<number> {
  const next = new Set<number>();
  for (const row of rows) {
    if (op.op === "addRows") next.add(row >= op.at ? row + op.count : row);
    else if (op.op === "removeRows") {
      if (row < op.at) next.add(row);
      else if (row >= op.at + op.count) next.add(row - op.count);
    } else {
      next.add(moved_row(row, op.from, op.count, op.to));
    }
  }
  return next;
}

/** Where row `row` lands when `count` rows at `from` move to `to` (the block's new first row). */
function moved_row(row: number, from: number, count: number, to: number): number {
  if (row >= from && row < from + count) return to + (row - from);
  if (to > from && row >= from + count && row < to + count) return row - count;
  if (to < from && row >= to && row < from) return row + count;
  return row;
}
