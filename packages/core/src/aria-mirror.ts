import { cellDisplayText, isLoadingCell } from "./canvas-paint.js";
import { h } from "./dom.js";
import type { RowSelection } from "./row-selection.js";
import type { CellRef } from "./selection.js";
import type { Column } from "./types/cell.js";
import type { Selection } from "./types/coordinates.js";
import type { VisibleWindowView } from "./types/store.js";

/** What a screen reader hears for a cell whose page has not loaded. */
const LOADING_TEXT = "Loading";

let aria_seq = 0;

function write_selected(element: HTMLElement, selected: boolean): void {
  if (selected) element.setAttribute("aria-selected", "true");
  else element.removeAttribute("aria-selected");
}

/**
 * Make `element`'s text `text`. A cell that holds one text node keeps it and
 * gets the new data: `textContent` would replace the node, and the browser
 * would then rebuild the cell's layout box, in every shown cell a loaded page
 * of values fills.
 */
function write_text(element: HTMLElement, text: string): void {
  const node = element.firstChild;
  if (text !== "" && node instanceof Text && node.nextSibling === null) node.data = text;
  else element.textContent = text;
}

/** A mirror node that stands for one column or one view row, its `key`. */
interface Keyed {
  readonly el: HTMLDivElement;
  readonly key: number;
}

/**
 * A mirror header cell (its key is its column) and the values it holds: what
 * the last flush wrote to it. A flush compares against these instead of
 * reading the DOM back.
 */
interface MirrorHeader extends Keyed {
  text: string;
  selected: boolean;
}

/** A mirror data cell, keyed by its column (see {@link MirrorHeader}). */
interface MirrorCell extends Keyed {
  text: string;
  description: string | null;
  selected: boolean;
}

/**
 * The row selection column's checkbox in a mirror row or the header row:
 * its gridcell (columnheader) and the checkbox in it, and the state written.
 */
interface MirrorCheck {
  readonly cell: HTMLDivElement;
  readonly box: HTMLSpanElement;
  checked: boolean | "mixed" | null;
  label: string;
}

/** A mirror row, keyed by its view row, and its cells (see {@link MirrorHeader}). */
interface MirrorRow extends Keyed {
  selected: boolean;
  cells: MirrorCell[];
  check: MirrorCheck | null;
}

/** A checkbox node in a cell of `role`, first in `parent`. */
function make_check(parent: HTMLElement, role: string, id: string, label: string): MirrorCheck {
  const box = h("span", { role: "checkbox", id, "aria-checked": "false", "aria-label": label });
  const cell = h("div", { role }, box);
  parent.insertBefore(cell, parent.firstChild);
  return { cell, box, checked: false, label };
}

/** Write a checkbox's state; null leaves its cell empty, for a row with no checkbox. */
function write_check(check: MirrorCheck, checked: boolean | "mixed" | null): void {
  if (checked === check.checked) return;
  check.checked = checked;
  check.box.hidden = checked === null;
  if (checked !== null) check.box.setAttribute("aria-checked", String(checked));
}

/**
 * Make `parent`'s nodes `items` the nodes of the keys `key_at(0)` to
 * `key_at(count - 1)`, in that order. A node whose key stays in the window
 * stays as it is; a node whose key left is removed, and `create` makes the
 * node of a new key. A scroll by a column or a row then adds and removes a few
 * nodes instead of rewriting the coordinates and text of every cell. Keys
 * ascend in both lists, so one pass over them places every node.
 */
function reconcile<T extends Keyed>(
  parent: HTMLElement,
  items: readonly T[],
  count: number,
  key_at: (index: number) => number,
  create: (key: number) => T,
): T[] {
  const next: T[] = [];
  let old = 0;
  for (let index = 0; index < count; index++) {
    const key = key_at(index);
    let kept = items[old];
    while (kept !== undefined && kept.key < key) {
      kept.el.remove();
      old++;
      kept = items[old];
    }
    if (kept?.key === key) {
      next.push(kept);
      old++;
      continue;
    }
    const made = create(key);
    parent.insertBefore(made.el, kept?.el ?? null);
    next.push(made);
  }
  for (let index = old; index < items.length; index++) items[index]?.el.remove();
  return next;
}

function node(role: string): HTMLDivElement {
  return h("div", { role });
}

export interface AriaMirrorDeps {
  host: HTMLElement;
  scroller: HTMLElement;
  overlay: HTMLElement;
  viewport: HTMLElement;
  rowCount: number;
  colCount: number;
  readOnly: boolean;
  presentation: "spreadsheet" | "data-grid";
  columnHeader: (col: number) => string;
  /** The sheet's column `col`, for its number format and locale. */
  column: (col: number) => Column | undefined;
  focusCell: () => CellRef | null;
  /** The description of the cell at view `row`, `col`: its note and input message. */
  descriptionAt: (row: number, col: number) => string | null;
  selection: () => Selection | null;
  /** The row selection column, while `GridOptions.rowSelection` is on. */
  rowSelection: () => RowSelection | null;
}

/**
 * Keeps a compact, screen-reader-visible mirror of the rendered window while the
 * canvas and overlay remain hidden from assistive technology.
 *
 * The mirror itself is the `grid`: it owns only rows and cells. The host
 * holds the grid's chrome (toolbar, sheet tabs, panels, find bar) as well,
 * so it is a labelled `group` that keeps the focus and points
 * `aria-activedescendant` at the active cell when the mirror shows it.
 *
 * A paint only captures the mirror's content (`update`, `setRowCount`); the
 * paint's last step, `flush`, writes the DOM, after the paint's layout reads.
 * Writing it earlier would make a later read in the same paint (the editor's
 * position, a scroll listener) lay out the mirror first.
 */
export class AriaMirror {
  private readonly host: HTMLElement;
  private readonly aria: HTMLDivElement;
  private readonly focus_cell: () => CellRef | null;
  private readonly description_at: (row: number, col: number) => string | null;
  private readonly column_header: (col: number) => string;
  private readonly column: (col: number) => Column | undefined;
  /** The painted window's columns, parallel to `cols`. */
  private readonly columns: (Column | undefined)[] = [];
  private readonly selection: () => Selection | null;
  private readonly row_selection: () => RowSelection | null;
  /** Each captured row's checkbox state, parallel to `row_keys`; null where it has none. */
  private readonly row_checks: (boolean | null)[] = [];
  private all_check: boolean | "mixed" = false;
  /** The select-all box in the header row, made with it. */
  private head_check: MirrorCheck | null = null;
  private key = "";
  private version = 0;

  // Captured content that the next flush writes.
  private content_pending = false;
  private row_count_value: string;
  private focus_id = "";
  /** The captured view rows, ascending: frozen rows, then the scrolled ones. */
  private readonly row_keys: number[] = [];
  /** Scratch of `update`'s column merge: each view's next column. */
  private readonly col_cursors: number[] = [];
  /** Each captured column's index in each view (-1 where the view lacks it), column-major. */
  private readonly view_cols: number[] = [];
  private focus_row = -1;
  private focus_col = -1;
  private selected_row: number | null = null;
  private selected_column: number | null = null;
  private readonly cols: number[] = [];
  private readonly header_texts: string[] = [];
  private readonly cell_texts: string[] = [];
  private readonly cell_descriptions: (string | null)[] = [];
  /** A paint can destroy the grid (a listener); its flush must not write the host again. */
  private destroyed = false;

  /** Last `aria-activedescendant` written to the host; avoids redundant writes. */
  private last_focus_id: string | null = null;

  // The live nodes with what each holds, keyed by column and view row.
  private head_row: HTMLDivElement | null = null;
  private headers: MirrorHeader[] = [];
  private rows: MirrorRow[] = [];

  constructor(deps: AriaMirrorDeps) {
    this.host = deps.host;
    this.focus_cell = deps.focusCell;
    this.description_at = deps.descriptionAt;
    this.column_header = deps.columnHeader;
    this.column = deps.column;
    this.selection = deps.selection;
    this.row_selection = deps.rowSelection;

    const aria = h("div", {
      class: "sheetwrite-aria",
      id: `sheetwrite-grid-${++aria_seq}`,
      role: "grid",
    });
    // `contain: strict` keeps the mirror's changes in every frame of a scroll
    // from laying out and restyling the page around it. In Firefox this takes
    // about a third off the layout and style time of a sideways scroll. Screen
    // readers still read the contained cells.
    aria.style.cssText =
      "position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);clip-path:inset(50%);white-space:nowrap;contain:strict;";
    deps.host.appendChild(aria);
    this.aria = aria;

    this.row_count_value = String(deps.rowCount + 1);
    aria.setAttribute("aria-multiselectable", "true");
    aria.setAttribute("aria-rowcount", this.row_count_value);
    aria.setAttribute("aria-colcount", String(deps.colCount));
    if (deps.readOnly) aria.setAttribute("aria-readonly", "true");
    deps.host.setAttribute("role", "group");
    if (!deps.host.hasAttribute("aria-label")) {
      deps.host.setAttribute(
        "aria-label",
        deps.presentation === "data-grid" ? "Data grid" : "Spreadsheet grid",
      );
    }
    deps.scroller.setAttribute("aria-hidden", "true");
    deps.overlay.setAttribute("aria-hidden", "true");
    deps.viewport.querySelector("canvas")?.setAttribute("aria-hidden", "true");
  }

  bumpVersion(): void {
    this.version++;
  }

  setColumnCount(count: number): void {
    this.aria.setAttribute("aria-colcount", String(count));
    this.bumpVersion();
  }

  setReadOnly(readOnly: boolean): void {
    if (readOnly) this.aria.setAttribute("aria-readonly", "true");
    else this.aria.removeAttribute("aria-readonly");
  }

  /** Marks the grid busy while the rows it shows wait on the datasource. */
  setBusy(busy: boolean): void {
    if (this.destroyed) return;
    if (busy) this.aria.setAttribute("aria-busy", "true");
    else this.aria.removeAttribute("aria-busy");
  }

  /** Displayed data rows; the header row adds one to `aria-rowcount`. */
  setRowCount(count: number): void {
    this.row_count_value = String(count + 1);
  }

  /**
   * Capture the painted window; `flush` writes it. With panes the window is
   * several reads (`views`): the frozen rows and columns or a split's panes,
   * and the scrolled cells. The mirror holds them all, as the screen shows
   * them, so a frozen header row or column stays in the accessibility tree
   * however far the cells scroll.
   */
  update(views: readonly VisibleWindowView[]): void {
    const focus = this.focus_cell();
    const focus_id = focus ? `${this.aria.id}-${focus.row}-${focus.col}` : "";
    const only = views.length === 1 ? views[0] : undefined;
    let key = `${focus_id}:${this.version}`;
    for (const view of views) {
      key += `|${view.rows.start}:${view.rows.end}:${view.cols.length}:${view.cols[0] ?? -1}`;
    }
    if (key === this.key) return;
    this.key = key;

    const selection = this.selection();
    this.focus_row = focus?.row ?? -1;
    this.focus_col = focus?.col ?? -1;
    this.selected_column = selection?.kind === "column" ? selection.col : null;
    this.selected_row = selection?.kind === "row" ? selection.row : null;

    // Without frozen panes there is one view: its rows and columns are the
    // mirror's, so nothing is merged.
    if (only) {
      const n_view_rows = only.rows.end - only.rows.start;
      this.row_keys.length = n_view_rows;
      for (let index = 0; index < n_view_rows; index++)
        this.row_keys[index] = only.rows.start + index;
      this.cols.length = only.cols.length;
      for (let index = 0; index < only.cols.length; index++)
        this.cols[index] = only.cols[index] ?? -1;
    } else {
      this.merge_panes(views);
    }

    const n_views = views.length;
    const n_cols = this.cols.length;
    const n_rows = this.row_keys.length;
    this.header_texts.length = n_cols;
    this.columns.length = n_cols;
    let focus_col_shown = false;
    for (let column_index = 0; column_index < n_cols; column_index++) {
      const col = this.cols[column_index] ?? -1;
      this.header_texts[column_index] = this.column_header(col);
      this.columns[column_index] = this.column(col);
      if (col === this.focus_col) focus_col_shown = true;
    }
    // The active cell can lie outside the mirrored window (scrolled away, or
    // hidden); `aria-activedescendant` then names nothing rather than a
    // missing id.
    let focus_row_shown = false;
    for (const view of views) {
      if (this.focus_row >= view.rows.start && this.focus_row < view.rows.end)
        focus_row_shown = true;
    }
    this.focus_id = focus_row_shown && focus_col_shown ? focus_id : "";
    // The keyboard on a checkbox puts the screen reader there instead of on the active cell.
    const row_selection = this.row_selection();
    if (row_selection !== null) {
      const check_focus = row_selection.checkFocus;
      if (check_focus === "all") this.focus_id = `${this.aria.id}-check-all`;
      else if (check_focus === "row" && focus_row_shown) {
        this.focus_id = `${this.aria.id}-check-${this.focus_row}`;
      }
      this.all_check = row_selection.allState();
      this.row_checks.length = this.row_keys.length;
      for (const [index, row] of this.row_keys.entries()) {
        this.row_checks[index] = row_selection.rowState(row);
      }
    }

    const cells = n_rows * n_cols;
    this.cell_texts.length = cells;
    this.cell_descriptions.length = cells;
    for (let row_index = 0; row_index < n_rows; row_index++) {
      const row = this.row_keys[row_index] ?? -1;
      for (let column_index = 0; column_index < n_cols; column_index++) {
        const index = row_index * n_cols + column_index;
        let text = "";
        if (only) {
          text = this.cell_text(
            only,
            (row - only.rows.start) * n_cols + column_index,
            column_index,
          );
        } else {
          // The first view that read this cell; a split's panes can both hold it, with one value.
          for (let view_index = 0; view_index < n_views; view_index++) {
            const view = views[view_index];
            const view_col = this.view_cols[column_index * n_views + view_index] ?? -1;
            if (!view || view_col < 0 || row < view.rows.start || row >= view.rows.end) continue;

            const view_cell = (row - view.rows.start) * view.cols.length + view_col;
            text = this.cell_text(view, view_cell, column_index);
            break;
          }
        }
        this.cell_texts[index] = text;
        this.cell_descriptions[index] = this.description_at(row, this.cols[column_index] ?? -1);
      }
    }
    this.content_pending = true;
  }

  /** The text the canvas paints for `view`'s cell, in its number format: a date, not its serial. */
  private cell_text(view: VisibleWindowView, view_cell: number, column_index: number): string {
    const value = view.values[view_cell] ?? null;
    if (value === null) return "";
    if (isLoadingCell(view, view_cell)) return LOADING_TEXT;

    const column = this.columns[column_index];
    const format =
      view.styles[view.styleIds[view_cell] ?? 0]?.numberFormat ??
      column?.cellStyle?.numberFormat ??
      column?.numberFormat;
    return cellDisplayText(value, format, column?.numberLocale);
  }

  /**
   * The panes' rows and columns, ascending: the union of the views' row
   * ranges into `row_keys`, and of their sorted columns into `cols`, with
   * `view_cols` holding each view's index of each column (-1: none),
   * column-major. A split's views can overlap. At most four views, so each
   * step scans them all.
   */
  private merge_panes(views: readonly VisibleWindowView[]): void {
    this.row_keys.length = 0;
    for (let from = 0; ;) {
      let start = Number.POSITIVE_INFINITY;
      let end = from;
      for (const view of views) {
        const view_start = Math.max(view.rows.start, from);
        if (view.rows.end > view_start && view_start < start) {
          start = view_start;
          end = view.rows.end;
        }
      }
      if (start === Number.POSITIVE_INFINITY) break;
      for (let row = start; row < end; row++) this.row_keys.push(row);
      from = end;
    }

    const n_views = views.length;
    this.col_cursors.length = n_views;
    this.col_cursors.fill(0);
    this.cols.length = 0;
    this.view_cols.length = 0;
    for (;;) {
      let col = Number.POSITIVE_INFINITY;
      for (let view_index = 0; view_index < n_views; view_index++) {
        const next = views[view_index]?.cols[this.col_cursors[view_index] ?? 0];
        if (next !== undefined && next < col) col = next;
      }
      if (col === Number.POSITIVE_INFINITY) break;
      this.cols.push(col);
      for (let view_index = 0; view_index < n_views; view_index++) {
        const cursor = this.col_cursors[view_index] ?? 0;
        const taken = views[view_index]?.cols[cursor] === col;
        this.view_cols.push(taken ? cursor : -1);
        if (taken) this.col_cursors[view_index] = cursor + 1;
      }
    }
  }

  /** Write the captured content to the mirror and the host. */
  flush(): void {
    if (this.destroyed) return;
    if (this.aria.getAttribute("aria-rowcount") !== this.row_count_value) {
      this.aria.setAttribute("aria-rowcount", this.row_count_value);
    }
    if (!this.content_pending) return;
    this.content_pending = false;

    this.write_nodes();
    this.patch_headers();
    for (const [row_index, mirror_row] of this.rows.entries())
      this.patch_row(mirror_row, row_index);
    if (this.head_check !== null) write_check(this.head_check, this.all_check);
    this.write_active_descendant(this.focus_id);
  }

  private write_active_descendant(focus_id: string): void {
    if (focus_id === this.last_focus_id) return;
    if (focus_id === "") this.host.removeAttribute("aria-activedescendant");
    else this.host.setAttribute("aria-activedescendant", focus_id);
    this.last_focus_id = focus_id;
  }

  private is_focused(row: number, col: number): boolean {
    return this.focus_row === row && this.focus_col === col;
  }

  /**
   * Make the mirror's nodes those of the captured window's columns and rows:
   * the nodes of columns and rows still in the window stay, the others are
   * removed or made. A new node gets its role and coordinates here; its text,
   * description and selection come from the patch that follows.
   */
  private write_nodes(): void {
    let head_row = this.head_row;
    if (head_row === null) {
      head_row = node("row");
      head_row.setAttribute("aria-rowindex", "1");
      this.aria.appendChild(head_row);
      this.head_row = head_row;
      if (this.row_selection() !== null) {
        this.head_check = make_check(
          head_row,
          "columnheader",
          `${this.aria.id}-check-all`,
          "Select all rows",
        );
      }
    }
    const n_cols = this.cols.length;
    const col_at = (index: number) => this.cols[index] ?? -1;
    this.headers = reconcile(head_row, this.headers, n_cols, col_at, (col) => {
      const el = node("columnheader");
      el.setAttribute("aria-colindex", String(col + 1));
      return { el, key: col, text: "", selected: false };
    });

    const cell_of = (row: number) => (col: number) => {
      const el = node("gridcell");
      el.setAttribute("aria-colindex", String(col + 1));
      el.id = `${this.aria.id}-${row}-${col}`;
      return { el, key: col, text: "", description: null, selected: false };
    };
    this.rows = reconcile(
      this.aria,
      this.rows,
      this.row_keys.length,
      (index) => this.row_keys[index] ?? -1,
      (row) => {
        const el = node("row");
        el.setAttribute("aria-rowindex", String(row + 2));
        const cells = reconcile(el, [], n_cols, col_at, cell_of(row));
        const check =
          this.row_selection() === null
            ? null
            : make_check(el, "gridcell", `${this.aria.id}-check-${row}`, this.check_label(row));
        return { el, key: row, selected: false, cells, check };
      },
    );
    for (const mirror_row of this.rows) {
      mirror_row.cells = reconcile(
        mirror_row.el,
        mirror_row.cells,
        n_cols,
        col_at,
        cell_of(mirror_row.key),
      );
    }
  }

  /**
   * Write header labels and selection. Each value is compared with what the
   * node holds, not read back from the DOM, and only a changed value is
   * written.
   */
  private patch_headers(): void {
    for (const [column_index, header] of this.headers.entries()) {
      const selected = this.selected_column === header.key;
      if (selected !== header.selected) write_selected(header.el, selected);
      const text = this.header_texts[column_index] ?? "";
      if (text !== header.text) write_text(header.el, text);
      header.text = text;
      header.selected = selected;
    }
  }

  /** {@link patch_headers} for the row at `row_index` of the window and its cells. */
  private patch_row(mirror_row: MirrorRow, row_index: number): void {
    const row = mirror_row.key;
    const selected = this.selected_row === row;
    if (selected !== mirror_row.selected) write_selected(mirror_row.el, selected);
    mirror_row.selected = selected;
    const check = mirror_row.check;
    if (check !== null) {
      write_check(check, this.row_checks[row_index] ?? null);
      // A filter or a sort can put another sheet row at this view row.
      const label = this.check_label(row);
      if (label !== check.label) check.box.setAttribute("aria-label", label);
      check.label = label;
    }

    const n_cols = this.cols.length;
    for (const [column_index, cell] of mirror_row.cells.entries()) {
      const index = row_index * n_cols + column_index;
      const text = this.cell_texts[index] ?? "";
      if (text !== cell.text) write_text(cell.el, text);
      const description = this.cell_descriptions[index] ?? null;
      if (description !== cell.description) {
        if (description === null) cell.el.removeAttribute("aria-description");
        else cell.el.setAttribute("aria-description", description);
      }
      const focused = this.is_focused(row, cell.key);
      if (focused !== cell.selected) write_selected(cell.el, focused);
      cell.text = text;
      cell.description = description;
      cell.selected = focused;
    }
  }

  /** A row's checkbox name, with the number its row header shows. */
  private check_label(row: number): string {
    const sheet_row = this.row_selection()?.sheetRowOf(row) ?? row;
    return `Select row ${sheet_row + 1}`;
  }

  destroy(): void {
    this.destroyed = true;
    this.aria.remove();
    this.host.removeAttribute("role");
    this.host.removeAttribute("aria-activedescendant");
  }

  get element(): HTMLDivElement {
    return this.aria;
  }
}
