// Independent input factories for the two Sheets-style formula-row controls.
// Both subscribe only to public grid events, keep a focused-draft guard so
// asynchronous refreshes never clobber in-progress typing, and return focus to
// the grid after Enter/Escape, through the caller's callback or to the grid itself.

import { colToA1 } from "../a1.js";
import {
  EXCEL_COLUMNS,
  EXCEL_ROWS,
  excelColumnIndex,
  isExcelCellReference,
  isExcelName,
} from "../defined-name.js";
import { h } from "../dom.js";
import { editDraftFor } from "../edit-draft.js";
import {
  EDIT_SURFACE_ATTRIBUTE,
  editorLineCount,
  insertEditorLineBreak,
  sizeEditorTextarea,
  sizeWrappedTextarea,
} from "../editor-textarea.js";
import type { EditNavigate } from "../editor.js";
import { FormulaAssist } from "../formula-assist.js";
import { dialogHostOf } from "../grid-dialogs.js";
import type { IconName } from "../icons/icon-names.js";
import { iconNode } from "../icons/resolve.js";
import { fillsScreen } from "../menu-surface.js";
import { formulaNameKey, NAME_ORDER, sheetNameKey } from "../name-key.js";
import { Scope } from "../scope.js";
import { cellRange, normalizedRange } from "../store/ranges.js";
import type { CellAddress, Range, Selection } from "../types/coordinates.js";
import type { CellInputSnapshot, Grid } from "../types/grid.js";
import { definedRange, type NamedRangeDefinition } from "./defined-range.js";
import { commitCellInput } from "./grid-binding.js";
import { nameBoxDivider } from "./name-box-divider.js";
import type { NameList } from "./name-list.js";

/** A mounted shell piece: its root element plus an idempotent teardown. */
export interface ShellPiece {
  /** The piece's root element, already appended to its host. */
  readonly element: HTMLElement;
  /** Removes the piece and its listeners; calling it twice is safe. */
  destroy(): void;
}

/** The name box: its text field and the arrow that lists names and tables. */
export interface NameBoxPiece extends ShellPiece {
  /** The text field, for a placeholder, an id or the focus. */
  readonly field: HTMLInputElement;
}

/** Options for {@link createNameBox}. */
export interface NameBoxOptions {
  /** Called after a successful Enter navigation so the grid regains focus (default: focus the grid). */
  focusGrid?: () => void;
  /** Accessible label (default "Cell reference"). */
  label?: string;
}

/** `B7` or `B2:D9`, each part optionally `$`-anchored as users paste them. */
const A1_CELL_OR_RANGE = /^\$?([A-Za-z]{1,3})\$?(\d+)(?::\$?([A-Za-z]{1,3})\$?(\d+))?$/;

/**
 * An R1C1 reference, which Excel's name box takes in either reference style:
 * `R2C3`, `R[1]C[-1]`, `RC`, or `R` or `C` alone for the active cell's whole
 * row or column. Each part is absolute (`R2`), relative (`R[-1]`) or the
 * active cell's (`R`).
 */
const R1C1_REFERENCE = /^(?:(R)(\d+|\[-?\d+\])?)?(?:(C)(\d+|\[-?\d+\])?)?$/i;

/** Excel's union operator, which joins the references of a multi-range selection. */
const UNION_SEPARATOR = ",";

/** Excel's message when the name box cannot go to what was typed. */
const INVALID_REFERENCE = "Reference isn't valid.";

/** The corners a reference or name typed in the name box goes to, in sheet rows. */
type Corners = Pick<Range, "start" | "end">;

/**
 * The corners of the cell (`B7`) or range (`B2:D9`) `text` within Excel's
 * sheet, up to `XFD1048576`; null for any other text, which can be a name
 * (`XFE1`, `Sales2026`).
 */
function a1_corners(text: string): Corners | null {
  const match = A1_CELL_OR_RANGE.exec(text);
  if (match === null) return null;

  // A single cell is a range whose corners are the same cell.
  const [, start_col = "", start_row, end_col = start_col, end_row = start_row] = match;
  const corner = (col: string, row: string | undefined) => ({
    row: Number(row) - 1,
    col: excelColumnIndex(col),
  });
  const start = corner(start_col, start_row);
  const end = corner(end_col, end_row);
  const inside = ({ row, col }: Corners["start"]): boolean =>
    row >= 0 && row < EXCEL_ROWS && col >= 0;
  return inside(start) && inside(end) ? { start, end } : null;
}

/** One axis of an R1C1 reference from the active cell's `current` index; null past the sheet. */
function r1c1_axis(part: string | undefined, current: number, count: number): number | null {
  if (part === undefined) return current;
  const index = part.startsWith("[") ? current + Number(part.slice(1, -1)) : Number(part) - 1;
  return index >= 0 && index < count ? index : null;
}

/**
 * Where the defined name or table `text` goes on the active sheet, as Excel's
 * name box looks it up: a name scoped to the active sheet, then a workbook
 * name, then a table, whose name stands for its data rows. A name qualified
 * by a sheet (`Sheet2!Rate`, `'5 Day Roll'!RollLiquids`) is looked up as on
 * that sheet: its own name, then a workbook name. `null` for a name that
 * holds a formula other than one reference, such as a constant; `undefined`
 * when nothing has the name.
 */
function name_target(grid: Grid, text: string): Range | null | undefined {
  const workbook = grid.store.getWorkbook();
  const bang = text.lastIndexOf("!");
  const qualifier = bang < 0 ? undefined : unquoted_sheet_name(text.slice(0, bang));
  const qualifying_sheet =
    qualifier === undefined
      ? undefined
      : workbook.sheets.find((sheet) => sheetNameKey(sheet.name) === sheetNameKey(qualifier));
  if (bang >= 0 && qualifying_sheet === undefined) return undefined;
  const scope = qualifying_sheet?.id ?? grid.getActiveSheet();
  const key = formulaNameKey(text.slice(bang + 1));
  const names = (workbook.namedRanges ?? []).filter(
    (definition) => formulaNameKey(definition.name) === key,
  );
  const named =
    names.find((definition) => definition.scope === scope) ??
    names.find((definition) => definition.scope === undefined);
  if (named !== undefined) return definedRange(named, workbook.sheets, named.scope ?? scope);
  // A table's name is the workbook's; a sheet never qualifies it.
  if (qualifying_sheet !== undefined) return undefined;

  for (const sheet of workbook.sheets) {
    const table = sheet.tables?.find((candidate) => formulaNameKey(candidate.name) === key);
    if (table === undefined) continue;
    const { start, end } = table.range;
    const first = start.row + (table.headerRow ? 1 : 0);
    const last = end.row - (table.totalsRow ? 1 : 0);
    return first > last
      ? table.range
      : { ...table.range, start: { ...start, row: first }, end: { ...end, row: last } };
  }
  return undefined;
}

/** The sheet name a qualifier writes, without its quotes: `'5 Day Roll'` is `5 Day Roll`. */
function unquoted_sheet_name(qualifier: string): string {
  return qualifier.length > 1 && qualifier.startsWith("'") && qualifier.endsWith("'")
    ? qualifier.slice(1, -1).replaceAll("''", "'")
    : qualifier;
}

/**
 * The defined names by the range each refers to, keyed by `range_key` and in
 * `NAME_ORDER`, for each names array. The store replaces the array whenever a
 * name changes, so the index is built once per change and each selection
 * change only looks up its range, however many names the workbook has.
 */
const NAMES_BY_RANGE = new WeakMap<
  readonly NamedRangeDefinition[],
  Map<string, NamedRangeDefinition[]>
>();

function range_key({ sheet, start, end }: Range): string {
  return `${sheet}!${start.row}:${start.col}:${end.row}:${end.col}`;
}

/**
 * The defined name the name box shows for the selection, as Excel's does:
 * of the workbook names and the names scoped to the active sheet that refer
 * to exactly the selected range, the first from A to Z. Which was defined
 * first and which scope each has make no difference. `undefined` for several
 * ranges or when no name refers to the selection. A workbook name written as
 * a formula without a sheet refers to whichever sheet is active, so it names
 * no fixed range and is left out.
 */
function selection_name(grid: Grid): string | undefined {
  const workbook = grid.store.getWorkbook();
  const names = workbook.namedRanges;
  if (names === undefined || names.length === 0) return undefined;
  if (grid.getSelection()?.kind === "multi") return undefined;
  const selected = selected_sheet_range(grid);
  if (selected === null) return undefined;

  let index = NAMES_BY_RANGE.get(names);
  if (index === undefined) {
    index = new Map();
    for (const definition of names) {
      const range = definedRange(definition, workbook.sheets, definition.scope ?? "");
      if (range === null) continue;
      const key = range_key(normalizedRange(range));
      const named = index.get(key);
      if (named === undefined) index.set(key, [definition]);
      else named.push(definition);
    }
    for (const named of index.values()) {
      named.sort((left, right) => NAME_ORDER.compare(left.name, right.name));
    }
    NAMES_BY_RANGE.set(names, index);
  }

  const active = grid.getActiveSheet();
  return index
    .get(range_key(selected))
    ?.find((definition) => definition.scope === active || definition.scope === undefined)?.name;
}

/**
 * The selected rectangle in sheet rows, which a name typed in the name box
 * names: the last of several ranges, which holds the active cell, a whole row or
 * column clipped to the sheet, or the active cell on a row the view hides.
 * Under a filter or a view sort it runs from the first to the last sheet row
 * of its corners.
 */
function selected_sheet_range(grid: Grid): Range | null {
  const selection = grid.getSelection();
  const active = grid.getActiveSheetCell();
  if (selection === null) return active === null ? null : cellRange(active);
  const sheet_id = grid.getActiveSheet();
  const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet_id);
  if (sheet === undefined) return null;
  if (selection.kind === "column") {
    return {
      sheet: sheet.id,
      start: { row: 0, col: selection.col },
      end: { row: sheet.rowCount - 1, col: selection.col },
    };
  }

  let view: Range | undefined;
  if (selection.kind === "cell") view = cellRange(selection.addr);
  else if (selection.kind === "range") view = normalizedRange(selection.range);
  else if (selection.kind === "multi") {
    const last = selection.ranges.at(-1);
    view = last === undefined ? undefined : normalizedRange(last);
  } else {
    view = {
      sheet: sheet.id,
      start: { row: selection.row, col: 0 },
      end: { row: selection.row, col: sheet.columns.length - 1 },
    };
  }
  if (view === undefined) return null;
  const top = grid.sheetRowOf(view.start.row);
  const bottom = grid.sheetRowOf(view.end.row);
  if (top === null || bottom === null) return null;
  return {
    sheet: sheet.id,
    start: { row: Math.min(top, bottom), col: view.start.col },
    end: { row: Math.max(top, bottom), col: view.end.col },
  };
}

/**
 * Returns `focus_grid`, or else a callback that focuses the grid itself, as
 * Excel moves the keys back to the sheet after Enter in the name box or the
 * formula bar, also for controls mounted outside a spreadsheet shell.
 */
function grid_focus(grid: Grid, focus_grid: (() => void) | undefined): () => void {
  return focus_grid ?? (() => dialogHostOf(grid)?.returnFocus());
}

/**
 * Creates a name box that shows the focused cell and jumps to a typed cell. It
 * works like Excel's name box: it shows the focused cell's reference, or the
 * defined name that refers to exactly the selected range, and on Enter selects
 * the typed cell (`B7`), range (`B2:D9`) or union of them (`A1:A12,E1:E12`),
 * which makes a multi-range selection whose first cell is the active cell; `$`
 * markers are accepted. It also takes R1C1 references, as Excel's does in
 * either reference style: a cell (`R2C3`, `R[1]C[-1]`), or `R` and `C` for the
 * active cell's whole row and column. References use the sheet's row numbers,
 * as the row headers do, also while a filter, hidden rows or a view sort
 * change which rows show; a typed range selects the rows of it that show, and
 * a typed cell on a hidden row becomes the active cell, as in Excel
 * (`Grid.goToCell`). A spreadsheet goes to any cell up to `XFD1048576`,
 * adding the rows it needs; a data grid only to its own rows and columns.
 *
 * A defined name selects the range it refers to, on its sheet, and a table
 * name selects the table's data rows; a union may also hold names of ranges
 * on the active sheet. Any other name that Excel accepts (`Sales2026`, `XFE1`)
 * defines a workbook name for the selection, as one undoable change that Name
 * Manager lists. Text that is neither, or a reference the grid cannot go to,
 * sets `aria-invalid`, changes nothing and, as in Excel, shows "Reference
 * isn't valid." in an alert; after OK the name box keeps the keys with its
 * text selected. An empty name box only sets `aria-invalid`. Escape restores
 * the displayed reference.
 *
 * Its arrow, or Alt+Down, lists the defined names and tables; choosing one
 * goes to it, also on another sheet.
 *
 * The three dots after it change its width, by dragging or with the arrow
 * keys. The width stays until the page closes, also for name boxes made
 * later. A touch screen has no dots.
 *
 * @param host - Element the name box is appended to.
 * @param grid - The grid the name box reads and selects in.
 * @param options - The accessible label, and how to return focus to the grid.
 */
export function createNameBox(
  host: HTMLElement,
  grid: Grid,
  options: NameBoxOptions = {},
): NameBoxPiece {
  const input = h("input", {
    type: "text",
    class: "sheetwrite-field-input sheetwrite-shell-namebox",
    role: "combobox",
    "aria-label": options.label ?? "Cell reference",
    "aria-haspopup": "listbox",
    "aria-expanded": "false",
    autocomplete: "off",
    spellcheck: false,
  });

  // Out of the tab order, as a combobox's arrow is: Alt+Down in the field opens the list.
  const arrow = h(
    "button",
    {
      type: "button",
      class: "sheetwrite-icon-button",
      "data-variant": "ghost",
      "aria-label": "Names and tables",
      title: "Names and tables",
      tabIndex: -1,
    },
    h("span", { class: "sheetwrite-chevron", "aria-hidden": "true" }),
  );

  const lifetime = new Scope();
  const box = h("div", "sheetwrite-field sheetwrite-name-box", input, arrow);
  box.append(nameBoxDivider(box, lifetime));

  let committed = "";
  let dirty = false;
  let list: NameList | null = null;
  /** The field shows a name the keys moved to in the list, which nobody typed or chose. */
  let browsed = false;
  const focus_grid = grid_focus(grid, options.focusGrid);

  // Excel's alert, read out as it opens; OK gives the keys back to the name
  // box with the typed text selected, so the next keys retype it.
  const refuse = (): void => {
    input.setAttribute("aria-invalid", "true");
    const dialogs = dialogHostOf(grid);
    if (dialogs === undefined) return;
    const reselect = {
      ...dialogs,
      returnFocus: () => {
        input.focus();
        input.select();
      },
    };
    void import("../dialog.js").then(({ alertDialog: alert_dialog }) => {
      if (lifetime.closed) return;
      return alert_dialog(reselect, { title: "Name Box", message: INVALID_REFERENCE });
    });
  };

  const refresh = (): void => {
    if (document.activeElement === input && dirty) return;
    // The active cell in sheet rows, also on a row the view hides.
    const cell = grid.getActiveSheetCell();
    const name = selection_name(grid);
    committed = name ?? (cell ? `${colToA1(cell.col)}${cell.row + 1}` : "");
    input.value = committed;
    // A name longer than the box ends in an ellipsis; the tooltip shows it whole.
    if (name === undefined) input.removeAttribute("title");
    else input.title = name;
    input.removeAttribute("aria-invalid");
    dirty = false;
  };

  /**
   * The active sheet's cells from `start` to `end` that show, as ranges of
   * view rows; null when none shows or the grid cannot reach the rows or
   * draw the columns.
   */
  const shown_ranges = ({ start, end }: Corners): Range[] | null => {
    const left = Math.min(start.col, end.col);
    const right = Math.max(start.col, end.col);
    const top = Math.min(start.row, end.row);
    const bottom = Math.max(start.row, end.row);
    const sheet_id = grid.getActiveSheet();
    const row_count =
      grid.store.getWorkbook().sheets.find((sheet) => sheet.id === sheet_id)?.rowCount ?? 0;

    // Any row up to Excel's 1,048,576: going to the range's last row adds the
    // rows a spreadsheet needs to reach it, as for a cell (`Grid.goToCell`).
    if (
      top < 0 ||
      (bottom >= row_count && !grid.goToCell({ sheet: sheet_id, row: bottom, col: left }))
    ) {
      return null;
    }

    // The typed sheet rows that show, as view rows; a filter, hidden rows or a
    // view sort can leave gaps or change their order.
    const shown: number[] = [];
    for (let row = top; row <= bottom; row++) {
      const view_row = grid.viewRowOf(row);
      if (view_row !== null) shown.push(view_row);
    }
    shown.sort((a, b) => a - b);

    // Any column up to XFD, as in Excel: going to the range's last column
    // widens the grid to it when the grid is too narrow to draw it.
    const [first] = shown;
    const first_sheet_row = first === undefined ? null : grid.sheetRowOf(first);
    if (
      first === undefined ||
      first_sheet_row === null ||
      (grid.getCellInput(first, right) === null &&
        !grid.goToCell({ sheet: sheet_id, row: first_sheet_row, col: right }))
    ) {
      return null;
    }

    // Consecutive view rows make one range each.
    const ranges: Range[] = [];
    let run_start = first;
    let previous = first;
    // The NaN after the last row ends the last run.
    for (const row of [...shown.slice(1), Number.NaN]) {
      if (row === previous + 1) {
        previous = row;
        continue;
      }
      ranges.push({
        sheet: sheet_id,
        start: { row: run_start, col: left },
        end: { row: previous, col: right },
      });
      run_start = row;
      previous = row;
    }
    return ranges;
  };

  /** Select `selection`, show `addr` and give the grid back the keys. */
  const select = (selection: Selection, addr: CellAddress): void => {
    grid.setSelection(selection);
    grid.scrollToCell(addr);
    dirty = false;
    refresh();
    focus_grid();
  };

  /**
   * Select the active sheet's cells from `start` to `end`, in sheet rows;
   * false when the sheet cannot show them.
   */
  const select_sheet_cells = ({ start, end }: Corners): boolean => {
    const sheet_id = grid.getActiveSheet();

    // One cell becomes the active cell, also on a row a filter or Hide Rows
    // hides, as in Excel.
    if (start.row === end.row && start.col === end.col) {
      // Not dirty, so the selection event shows the cell's reference.
      dirty = false;
      if (!grid.goToCell({ sheet: sheet_id, row: start.row, col: start.col })) {
        dirty = true;
        return false;
      }
      focus_grid();
      return true;
    }

    const ranges = shown_ranges({ start, end });
    const [only] = ranges ?? [];
    if (ranges === null || only === undefined) return false;
    const addr = { sheet: sheet_id, ...only.start };
    if (ranges.length > 1) select({ kind: "multi", ranges }, addr);
    else if (only.start.row !== only.end.row || only.start.col !== only.end.col) {
      select({ kind: "range", range: only }, addr);
    } else select({ kind: "cell", addr }, addr);
    return true;
  };

  /**
   * Select the union `parts`, each a reference or the name of a range on the
   * active sheet, as one multi-range selection whose first cell is the active
   * cell, as in Excel; false when a part names nothing there or shows no cell.
   */
  const select_union = (parts: readonly string[]): boolean => {
    const sheet_id = grid.getActiveSheet();
    const ranges: Range[] = [];
    for (const part of parts) {
      const target = a1_corners(part) ?? name_target(grid, part);
      if (target === null || target === undefined) return false;
      if ("sheet" in target && target.sheet !== sheet_id) return false;
      const shown = shown_ranges(target);
      if (shown === null) return false;
      ranges.push(...shown);
    }

    const [first] = ranges;
    if (first === undefined) return false;
    const active = { sheet: sheet_id, ...first.start };
    select({ kind: "multi", ranges, active }, active);
    return true;
  };

  /**
   * Go to the R1C1 reference `match` from the active cell: a cell, or the
   * whole row (`R`, `R[1]`) or column (`C`, `C[-1]`), whose cell in the
   * active cell's column or row becomes the active cell; false past the sheet.
   */
  const select_r1c1 = ([, row_mark, row_part, col_mark, col_part]: RegExpExecArray): boolean => {
    const active = grid.getActiveSheetCell();
    if (active === null) return false;
    const row = r1c1_axis(row_part, active.row, EXCEL_ROWS);
    const col = r1c1_axis(col_part, active.col, EXCEL_COLUMNS);
    if (row === null || col === null) return false;
    if (row_mark !== undefined && col_mark !== undefined) {
      return select_sheet_cells({ start: { row, col }, end: { row, col } });
    }

    const { sheet } = active;
    if (!grid.goToCell({ sheet, row, col })) return false;
    const view_row = grid.viewRowOf(row);
    if (view_row === null) return false;
    const addr = { sheet, row: view_row, col };
    select(
      row_mark === undefined
        ? { kind: "column", sheet, col, active: addr }
        : { kind: "row", sheet, row: view_row, active: addr },
      addr,
    );
    return true;
  };

  /**
   * Define `name` for the selection, as Excel does for a new name typed in
   * the name box; a name Excel refuses (`R1C1`, past 255 characters) shows
   * the alert.
   */
  const define_name = (name: string): void => {
    if (!isExcelName(name)) {
      refuse();
      return;
    }
    const range = selected_sheet_range(grid);
    const result =
      range === null
        ? null
        : grid.applyTransaction({
            patches: [{ op: "setNamedRange", namedRange: { name, range } }],
          });
    if (result?.status === "applied") {
      dirty = false;
      refresh();
      focus_grid();
    } else if (result?.status === "noop" && result.reason === "read-only") {
      // The name is valid; a read-only grid only keeps it from being defined.
      input.setAttribute("aria-invalid", "true");
    } else {
      refuse();
    }
  };

  const jump = (): void => {
    browsed = false;
    const text = input.value.trim();
    if (text === "") {
      input.setAttribute("aria-invalid", "true");
      return;
    }

    const corners = a1_corners(text);
    if (corners !== null) {
      if (!select_sheet_cells(corners)) refuse();
      return;
    }
    // `R0C1` is past the sheet, so it is a name; a relative part is never one.
    const r1c1 = R1C1_REFERENCE.exec(text);
    if (r1c1 !== null && (text.includes("[") || isExcelCellReference(text))) {
      if (!select_r1c1(r1c1)) refuse();
      return;
    }
    if (text.includes(UNION_SEPARATOR)) {
      const parts = text.split(UNION_SEPARATOR).map((part) => part.trim());
      if (!select_union(parts)) refuse();
      return;
    }

    const target = name_target(grid, text);
    if (target === undefined) {
      define_name(text);
      return;
    }
    if (target !== null && target.sheet !== grid.getActiveSheet()) {
      grid.setActiveSheet(target.sheet);
    }
    if (target === null || !select_sheet_cells(target)) refuse();
  };

  const show_list = (): void => {
    void import("./name-list.js").then(({ openNameList: open_name_list }) => {
      if (lifetime.closed || list !== null) return;
      list = open_name_list({
        anchor: box,
        field: input,
        host: box.closest<HTMLElement>(".sheetwrite-shell") ?? dialogHostOf(grid)?.host ?? box,
        grid,
        onMove: (name) => {
          dirty = true;
          browsed = true;
          input.value = name;
        },
        onPick: (name) => {
          input.value = name;
          jump();
        },
        onClose: () => {
          list = null;
        },
      });
    });
  };

  /** Puts the reference back in place of a name that was only browsed to. */
  const drop_browsed = (): void => {
    if (!browsed) return;

    browsed = false;
    dirty = false;
    refresh();
  };

  const on_arrow = (event: MouseEvent): void => {
    if (list !== null) {
      list.close();
      drop_browsed();
      return;
    }

    // A finger picks from the list: the focus would bring its keyboard up over it.
    if (!(event instanceof PointerEvent && event.pointerType === "touch")) {
      input.focus();
      input.select();
    }

    show_list();
  };

  const on_keydown = (event: KeyboardEvent): void => {
    if (list?.keyDown(event) === true) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }

    list?.close();

    if (event.key === "ArrowDown" && event.altKey) {
      event.preventDefault();
      event.stopPropagation();
      show_list();
    } else if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      jump();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      input.value = committed;
      input.removeAttribute("aria-invalid");
      dirty = false;
      focus_grid();
    } else {
      dirty = true;
      input.removeAttribute("aria-invalid");
    }
  };

  const { signal } = lifetime;
  input.addEventListener("keydown", on_keydown, { signal });
  input.addEventListener(
    "input",
    () => {
      browsed = false;
      // Pasted or dictated text comes without a key.
      dirty = true;
    },
    { signal },
  );
  input.addEventListener(
    "blur",
    () => {
      list?.close();
      drop_browsed();
    },
    { signal },
  );
  arrow.addEventListener("mousedown", (event) => event.preventDefault(), { signal });
  arrow.addEventListener("click", on_arrow, { signal });

  // During an edit Excel's arrow lists functions, which Insert Function does here.
  lifetime.add(
    grid.on("cell-mode", ({ mode }) => {
      arrow.disabled = mode !== "ready";
    }),
  );
  lifetime.add(grid.on("selection", refresh));
  lifetime.add(grid.on("active-sheet", refresh));
  // Defining, renaming or removing a name, also by Undo, changes what shows.
  lifetime.add(grid.on("change", refresh));
  refresh();
  host.appendChild(box);
  lifetime.add(() => box.remove());
  lifetime.add(() => list?.close());

  return {
    element: box,
    field: input,
    destroy: () => lifetime.close(),
  };
}

/** Options for {@link createFormulaBar}. */
export interface FormulaBarOptions {
  /** Called after Enter commits or Escape cancels, so the grid regains focus (default: focus the grid). */
  focusGrid?: () => void;
  /** Accessible label (default "Formula bar"). */
  label?: string;
}

/**
 * A formula bar piece: the text field with the Cancel, Enter and Insert
 * Function buttons before it. `setReadOnly` blocks commits without unmounting.
 */
export interface FormulaBarPiece extends ShellPiece {
  /** The text field, for a placeholder, an id or the focus. */
  readonly field: HTMLTextAreaElement;
  /** Stops or allows writing to the cell from the bar. */
  setReadOnly(readOnly: boolean): void;
}

/**
 * What the bar edits: nothing; its own text, which no cell editor shows; or
 * the open cell edit, whose draft it shares.
 */
type BarEdit = "none" | "bar" | "cell";

/** Lines the expanded formula bar shows, also for a shorter text, as Excel's does. */
const EXPANDED_LINES = 3;

/**
 * Creates a formula bar that edits the focused cell. It shows the cell's
 * formula, or its text, and commits on Enter as one undoable change. It writes
 * to the cell the edit started in, even under a sort or filter view.
 *
 * Before the text are Excel's three buttons. Cancel does what Escape does and
 * Enter stores the edit without leaving the cell; both follow an edit that
 * started in the cell or in the bar, and are grey while nothing is edited.
 * Insert Function asks for a function and its arguments, as Excel's two
 * dialogs do; in a call it goes straight to that call's arguments. It is grey
 * while other text is typed.
 *
 * The arrow after the text, or Ctrl+Shift+U in the bar or the grid, expands
 * the bar to several lines that wrap, and back. On a phone the arrow shows
 * only while the text does not fit.
 *
 * During a cell edit the bar and the cell editor share one draft, as in
 * Excel: typing in the editor shows in the bar keystroke by keystroke, and
 * typing in the bar shows in the cell, which opens its editor without taking
 * focus. Escape in either restores the stored text in both. A focused draft
 * is never overwritten by selection/change events. While focused, the bar
 * shows formula help as the cell editor does.
 *
 * @param host - Element the formula bar is appended to.
 * @param grid - The grid whose focused cell the bar shows and edits.
 * @param options - The accessible label, and how to return focus to the grid.
 */
export function createFormulaBar(
  host: HTMLElement,
  grid: Grid,
  options: FormulaBarOptions = {},
): FormulaBarPiece {
  const input = h("textarea", {
    rows: 1,
    wrap: "off",
    "aria-multiline": "true",
    class: "sheetwrite-field-input sheetwrite-shell-formula",
    "aria-label": options.label ?? "Formula bar",
    autocomplete: "off",
    spellcheck: false,
  });

  const icons = dialogHostOf(grid)?.icons();
  const bar_button = (name: string, tip: string, icon: IconName, press: () => void) =>
    h(
      "button",
      {
        type: "button",
        class: "sheetwrite-icon-button sheetwrite-formula-button",
        "data-variant": "ghost",
        "aria-label": name,
        title: tip,
        disabled: true,
        on: { click: press },
      },
      h("span", { class: "sheetwrite-icon-slot", "aria-hidden": "true" }, iconNode(icon, icons)),
    );

  const cancel_button = bar_button("Cancel", "Cancel (Esc)", "close", () => cancel());
  cancel_button.dataset.action = "cancel";

  const enter_button = bar_button("Enter", "Enter", "enterFormula", () => commit());
  enter_button.dataset.action = "enter";

  const function_button = bar_button(
    "Insert Function",
    "Insert Function (Shift+F3)",
    "insertFunction",
    () => {
      share_caret();
      grid.actions.insertFunction();
    },
  );

  const expand_button = h(
    "button",
    {
      type: "button",
      class: "sheetwrite-icon-button sheetwrite-formula-button sheetwrite-formula-expand",
      "data-variant": "ghost",
      "aria-keyshortcuts": "Control+Shift+U",
      on: { click: () => set_expanded(!is_expanded) },
    },
    h("span", { class: "sheetwrite-chevron", "aria-hidden": "true" }),
  );

  const bar = h(
    "div",
    { class: "sheetwrite-field sheetwrite-formula-bar", [EDIT_SURFACE_ATTRIBUTE]: "" },
    cancel_button,
    enter_button,
    function_button,
    input,
    expand_button,
  );

  const assist = new FormulaAssist({
    highlightCells: (ranges) => grid.highlightCells(ranges),
    suggestions: true,
    sheet: () => grid.getActiveSheet(),
    cell: () => snapshot?.address ?? null,
    store: grid.store,
  });

  let snapshot: CellInputSnapshot | null = null;
  let committed = "";
  let dirty = false;
  let read_only = false;
  let composing = false;
  const focus_grid = grid_focus(grid, options.focusGrid);
  /** The built-in grid's draft channel; another `Grid` implementation has none. */
  const draft = editDraftFor(grid);
  let edit: BarEdit = "none";
  let sized_lines = -1;
  let is_expanded = false;
  /** The bar's text field had the keys last, so its caret counts and not the cell editor's. */
  let has_caret = false;

  /** He typed while the bar was locked: the rest of his text waits for a new click, too. */
  let typed_in_vain = false;

  /** Nobody can edit here: the grid is read-only, or the cell is still loading. */
  const is_locked = (): boolean => read_only || snapshot?.isLoading === true || typed_in_vain;

  const ask_again = (): void => {
    typed_in_vain = false;
    input.readOnly = is_locked();
  };

  const refresh_function_button = (): void => {
    const text = input.value;
    const is_other_text = edit !== "none" && text !== "" && !text.startsWith("=");
    function_button.disabled = is_locked() || snapshot === null || is_other_text;
  };

  const set_edit = (next: BarEdit): void => {
    if (next === edit) return;
    edit = next;

    const is_idle = next === "none";
    cancel_button.disabled = is_idle;
    enter_button.disabled = is_idle;
    bar.toggleAttribute("data-editing", !is_idle);
    refresh_function_button();
  };

  /** Whether a phone needs the arrow: the text is wider than the field and the arrow's place. */
  const mark_overflow = (): void => {
    if (!fillsScreen()) return;

    const room = input.clientWidth + expand_button.offsetWidth;
    bar.toggleAttribute("data-overflowing", input.scrollWidth > room);
  };

  const size = (): void => {
    if (is_expanded) {
      sizeWrappedTextarea(input, EXPANDED_LINES);
    } else {
      sizeEditorTextarea(input);
      mark_overflow();
    }

    sized_lines = editorLineCount(input.value);
  };

  const set_expanded = (next: boolean): void => {
    is_expanded = next;
    bar.toggleAttribute("data-expanded", next);

    const name = next ? "Collapse Formula Bar" : "Expand Formula Bar";
    expand_button.setAttribute("aria-label", name);
    expand_button.title = `${name} (Ctrl+Shift+U)`;

    size();
    if (document.activeElement === input) assist.update();
  };

  /** Ctrl+Shift+U, also on a Mac, as in Excel. */
  const on_expand_key = (event: KeyboardEvent): void => {
    if (!event.ctrlKey || !event.shiftKey || event.altKey || event.metaKey) return;
    if (event.key.toLowerCase() !== "u") return;

    event.preventDefault();
    event.stopPropagation();
    set_expanded(!is_expanded);
  };

  const refresh = (): void => {
    if (edit === "cell" || (dirty && bar.contains(document.activeElement))) return;
    const before = snapshot?.address;
    snapshot = grid.getActiveCellInput();
    const { sheet, row, col } = snapshot?.address ?? {};
    if (sheet !== before?.sheet || row !== before?.row || col !== before?.col)
      typed_in_vain = false;
    committed = snapshot?.text ?? "";
    input.value = committed;
    input.readOnly = is_locked();
    refresh_function_button();
    size();
    dirty = false;
    if (document.activeElement === input) assist.update();
  };

  const restore = (): void => {
    dirty = false;
    if (edit === "cell") {
      // The cancel reaches the bar through the draft's `end`, which restores it.
      draft?.cancel();
      return;
    }

    input.value = committed;
    refresh_function_button();
    size();
    assist.update();
  };

  const cancel = (): void => {
    restore();
    focus_grid();
  };

  /** Store the edit and move by `navigate`, or as Excel's Enter button does without it. */
  const commit = (navigate?: EditNavigate): void => {
    if (is_locked() || !snapshot) return;
    if (edit !== "cell") share_text();

    if (edit === "cell") {
      // A formula that does not parse stays in the bar to be fixed, as in Excel.
      if (draft?.commit(navigate) === false) return;
    } else {
      commitCellInput(grid, snapshot, input.value);
    }

    dirty = false;
    focus_grid();
  };

  /** Whether the key changes a text field's text: a letter, also through AltGr, or a deletion. */
  const would_type = ({
    key,
    ctrlKey: ctrl,
    altKey: alt,
    metaKey: meta,
  }: KeyboardEvent): boolean =>
    key.length === 1 ? !meta && (!ctrl || alt) : /^(?:Backspace|Delete|Process)$/.test(key);

  const on_keydown = (event: KeyboardEvent): void => {
    if (input.readOnly && would_type(event)) {
      typed_in_vain = true;
      // Backspace in a locked field leaves the page in WebKit.
      event.preventDefault();
    }
    if (composing || event.isComposing) {
      event.stopPropagation();
      return;
    }
    if (draft?.key(event) === true) {
      event.stopPropagation();
      share_caret();
    } else if (insertEditorLineBreak(event, input)) {
      event.stopPropagation();
    } else if (assist.handleKeyDown(event)) {
      event.stopPropagation();
    } else if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      commit(event.ctrlKey || event.metaKey ? "stay" : event.shiftKey ? "up" : "down");
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
    }
  };

  /** Escape cancels from the buttons, too; the text field handles its own keys. */
  const on_button_key = (event: KeyboardEvent): void => {
    if (event.key !== "Escape" || event.target === input) return;

    event.preventDefault();
    event.stopPropagation();
    cancel();
  };

  /** Shows the bar's text in the cell, whose editor opens on it without the focus. */
  const share_text = (): void => {
    const is_shared = draft?.setText(input.value, input.selectionStart, input.selectionEnd);
    set_edit(is_shared === true ? "cell" : "bar");
  };

  /**
   * Insert Function reads the cell editor, which hears of the bar's caret only
   * when the text changes: pass it on when the bar had the keys last.
   */
  const share_caret = (): void => {
    if (has_caret && edit !== "none" && input.value !== "") share_text();
  };

  // Typing, paste, drop and IME all fire `input`; a key alone does not change the draft.
  const on_input = (): void => {
    dirty = true;
    refresh_function_button();
    size();
    assist.update();
    if (!is_locked()) share_text();
  };

  const on_focus = (): void => {
    has_caret = true;
    if (!is_locked() && edit === "none") set_edit("bar");
    size();
    // The grid's theme, as the cell editor's help gets: the bar sits outside
    // the grid, so the guide cannot inherit the grid's colours.
    assist.attach(input, grid.getTheme());
  };

  const on_blur = (): void => assist.detach();

  const on_focus_out = (event: FocusEvent): void => {
    const target = event.relatedTarget;
    if (target instanceof Node && bar.contains(target)) return;

    has_caret = false;
    ask_again();
    if (edit === "bar") set_edit("none");
  };

  // A press on a button or the frame keeps the focus in the field that holds
  // the edit: a blur there would store the edit before Cancel could drop it.
  // The press is cancelled at mousedown, which mouse, touch and pen all fire;
  // WebKit drops a tap's click when its pointerdown is cancelled.
  const on_press = (event: MouseEvent): void => {
    if (event.target !== input) event.preventDefault();
    else if (typed_in_vain) {
      ask_again();
      if (!is_locked() && edit === "none") set_edit("bar");
    }
  };

  /** The cell editor's draft: shown here unless the user is typing in the bar. */
  const on_edit_input = (text: string): void => {
    set_edit("cell");
    if (document.activeElement === input || input.value === text) return;
    input.value = text;
    refresh_function_button();
    dirty = true;
    // Typing within a line keeps a collapsed bar's height, so it is laid out only at a line break.
    if (is_expanded || editorLineCount(text) !== sized_lines) size();
  };
  /**
   * Edit an active cell the view hides, which has no cell editor: the bar
   * takes the focus and starts from the typed key, or the cell's text (F2).
   */
  const on_edit_request = (initial: string | null): boolean => {
    if (is_locked() || !snapshot) return false;
    input.focus();
    if (initial !== null) input.value = initial;
    input.setSelectionRange(input.value.length, input.value.length);
    dirty = true;
    refresh_function_button();
    size();
    assist.update();
    return true;
  };
  const on_edit_end = (): void => {
    set_edit(document.activeElement === input && !is_locked() ? "bar" : "none");
    dirty = false;
    refresh();
  };

  /** The cell that the bar waited for may be there now. */
  const on_rows_loaded = (): void => {
    if (snapshot?.isLoading !== true) return;

    refresh();
    if (document.activeElement === input && !is_locked()) set_edit("bar");
  };

  const lifetime = new Scope();
  const { signal } = lifetime;
  input.addEventListener(
    "compositionstart",
    () => {
      composing = true;
    },
    { signal },
  );
  input.addEventListener(
    "compositionend",
    () => {
      composing = false;
    },
    { signal },
  );
  input.addEventListener("keydown", on_keydown, { signal });
  input.addEventListener("input", on_input, { signal });
  input.addEventListener("focus", on_focus, { signal });
  input.addEventListener("blur", on_blur, { signal });
  bar.addEventListener("focusout", on_focus_out, { signal });
  bar.addEventListener("mousedown", on_press, { signal });
  bar.addEventListener("keydown", on_button_key, { signal });

  // Before the cell editor, which keeps its keys to itself.
  bar.addEventListener("keydown", on_expand_key, { capture: true, signal });
  dialogHostOf(grid)?.host.addEventListener("keydown", on_expand_key, { capture: true, signal });

  // A new width wraps the text anew, or leaves it more or less room. In the
  // next frame, because the new height is a resize of the observed bar.
  if (typeof ResizeObserver === "function") {
    let frame = 0;
    let sized_width = 0;
    const resized = new ResizeObserver(() => {
      if (bar.clientWidth === sized_width) return;
      sized_width = bar.clientWidth;

      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (is_expanded) size();
        else mark_overflow();
      });
    });
    resized.observe(bar);
    lifetime.add(() => {
      resized.disconnect();
      cancelAnimationFrame(frame);
    });
  }
  lifetime.add(grid.on("selection", refresh));
  lifetime.add(grid.on("change", refresh));
  lifetime.add(grid.on("active-sheet", refresh));
  if (draft) {
    lifetime.add(
      draft.subscribe({
        text: on_edit_input,
        end: on_edit_end,
        edit: on_edit_request,
        rowsLoaded: on_rows_loaded,
      }),
    );
  }
  host.appendChild(bar);
  refresh();
  set_expanded(false);
  lifetime.add(() => bar.remove());
  lifetime.add(() => assist.detach());

  return {
    element: bar,
    field: input,
    setReadOnly(value: boolean) {
      read_only = value;
      input.readOnly = is_locked();
      refresh_function_button();
      // A pending draft cannot commit anymore; restore the stable text.
      if (value) {
        restore();
        set_edit("none");
      }
    },
    destroy: () => lifetime.close(),
  };
}
