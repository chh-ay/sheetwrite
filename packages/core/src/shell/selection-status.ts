// Status line in the spirit of Excel's: the cell mode, the circular reference
// Excel names, how many records an AutoFilter keeps right after it filters,
// then the selection's shape plus
// Average, Count and Sum, and after an undo or redo the step it applied.
// Geometry is constant-time per selection event; the totals come from
// Grid.summarizeSelection, which reads in bounded chunks between frames, so
// this piece stays safe next to any selection size.

import { colToA1 } from "../a1.js";
import { h } from "../dom.js";
import { iconNode } from "../icons/resolve.js";
import { formatNumber } from "../number-format.js";
import { isAbortError, Scope, ScopeSlot } from "../scope.js";
import { autoFilterBody, type FilterScope, filterScopes } from "../store/autofilter.js";
import { storeEngine } from "../store/engine-registry.js";
import type { CellAddress, Range, Selection, SheetId } from "../types/coordinates.js";
import type { DocumentOp } from "../types/document.js";
import type { CellMode, Grid, GridEvents, SelectionSummary } from "../types/grid.js";
import type { ChangeEvent } from "../types/transaction.js";
import type { ShellPiece } from "./formula-controls.js";

/** The words Excel's status bar shows for each cell mode. */
const MODE_LABELS: Readonly<Record<CellMode, string>> = {
  ready: "Ready",
  enter: "Enter",
  edit: "Edit",
  point: "Point",
};

/**
 * Human phrase for a selection's geometry; blank for null/single-cell.
 *
 * @param selection - The grid's selection, or `null` when nothing is selected.
 * @param sheetRowOf - The sheet row a view row shows, as `Grid.sheetRowOf`
 *   gives it, so `Row N` names the row A1 references use under a filter.
 *   Defaults to the view row.
 * @returns Text such as `3 × 2 cells` or `Row 4`, or an empty string.
 */
export function describeSelection(
  selection: Selection | null,
  sheetRowOf: (viewRow: number) => number | null = (row) => row,
): string {
  if (!selection || selection.kind === "cell") return "";

  if (selection.kind === "range") {
    const rows = Math.abs(selection.range.end.row - selection.range.start.row) + 1;
    const cols = Math.abs(selection.range.end.col - selection.range.start.col) + 1;
    if (rows === 1 && cols === 1) return "";
    return `${rows} × ${cols} cells`;
  }

  if (selection.kind === "row") return `Row ${(sheetRowOf(selection.row) ?? selection.row) + 1}`;
  if (selection.kind === "column") return `Column ${selection.col + 1}`;
  return `${selection.ranges.length} ranges`;
}

/** The status line's totals; each is empty when Excel would not show it. */
interface Totals {
  readonly average: string;
  readonly count: string;
  readonly sum: string;
}

const NO_TOTALS: Totals = { average: "", count: "", sum: "" };

/**
 * Excel's rule: totals appear once two or more cells hold values, and
 * Average and Sum only when at least one of them is a number and none holds
 * an error value, which Excel can't total. Average and Sum show in the
 * active cell's number format, as Excel's status bar does (General when it
 * has none); Count is a plain count.
 */
function describe_summary(summary: SelectionSummary | null, number_format?: string): Totals {
  if (summary === null || summary.count < 2) return NO_TOTALS;
  const count = `Count: ${summary.count}`;
  if (summary.errorCount > 0 || summary.average === null) {
    return { average: "", count, sum: "" };
  }
  return {
    average: `Average: ${formatNumber(summary.average, number_format)}`,
    count,
    sum: `Sum: ${formatNumber(summary.sum, number_format)}`,
  };
}

/**
 * Joins the parts of the screen-reader text. Runs of spaces collapse in HTML,
 * so the parts need a visible separator. shell.css draws the same separator
 * between the drawn parts that show.
 */
const STATUS_SEPARATOR = " · ";

/** `B2:D9`, or `C5` for one cell, with the sheet's row numbers. */
function range_a1({ start, end }: Range): string {
  const first = `${colToA1(start.col)}${start.row + 1}`;
  const last = `${colToA1(end.col)}${end.row + 1}`;
  return first === last ? first : `${first}:${last}`;
}

/** The circular reference's cell, "A1", while its sheet is the active one; else empty. */
function circular_cell_a1(cell: CellAddress | null, active: SheetId): string {
  return cell !== null && cell.sheet === active ? `${colToA1(cell.col)}${cell.row + 1}` : "";
}

/**
 * Excel's "Circular References: A1", with the cell only while its sheet is
 * the active one; empty without a circular reference.
 */
function describe_circular_reference(cell: CellAddress | null, active: SheetId): string {
  if (cell === null) return "";
  const a1 = circular_cell_a1(cell, active);
  return a1 === "" ? "Circular References" : `Circular References: ${a1}`;
}

/** The circular reference on a phone-width row: the warning glyph, then the cell. */
function circular_mark(cell_a1: string): HTMLElement {
  return h(
    "span",
    "sheetwrite-shell-circular",
    h("span", "sheetwrite-shell-circular-icon", iconNode("noticeWarning")),
    h("span", "sheetwrite-shell-circular-cell", cell_a1),
  );
}

/** "Undo: Paste in B2:D9", or "Redo: Insert Rows" for a step that changed no cells. */
function describe_history_step(event: GridEvents["history-step"]): string {
  const { direction, step, range, shortened, spared } = event;
  const name = `${direction === "undo" ? "Undo" : "Redo"}: ${step}`;
  if (!range && spared > 0) return `${name} skipped, because someone else has changed its cells`;
  if (!range && shortened) return `${name} skipped, because someone else deleted its cells`;

  const place = range ? ` in ${range_a1(range)}` : "";
  const cells = spared === 1 ? "1 cell" : `${spared} cells`;
  const except = spared > 0 ? `, except ${cells} someone else has changed since` : "";
  return `${name}${place}${shortened ? ", without the cells someone else deleted" : ""}${except}`;
}

/**
 * The filter scope of the active sheet whose AutoFilter `patch` turns on or
 * off or whose filters it changes: the worksheet's or a table's.
 */
function changed_scope(grid: Grid, patch: DocumentOp): FilterScope | undefined {
  const sheet_id = grid.getActiveSheet();
  const sheet_changed =
    patch.op === "setSheetMeta" &&
    patch.sheet === sheet_id &&
    (patch.patch.filters !== undefined || patch.patch.autoFilter !== undefined);
  const table_id =
    patch.op === "updateTable" &&
    patch.sheet === sheet_id &&
    (patch.patch.columns !== undefined || patch.patch.autoFilter !== undefined)
      ? patch.tableId
      : undefined;
  if (!sheet_changed && table_id === undefined) return undefined;

  const sheet = grid.store.getWorkbook().sheets.find(({ id }) => id === sheet_id);
  return (
    sheet &&
    filterScopes(sheet).find(({ table }) =>
      table_id === undefined ? table === undefined : table?.id === table_id,
    )
  );
}

/**
 * Excel's "12 of 48 records found": how many rows below the header of an
 * AutoFilter its filters keep. Empty without an AutoFilter or a filter.
 */
function describe_records(grid: Grid, scope: FilterScope): string {
  const engine = storeEngine(grid.store);
  if (!scope.autoFilter || scope.filters.size === 0 || !engine) return "";
  const body = autoFilterBody(scope.autoFilter);
  let found = 0;
  for (const row of engine.filteredRows(grid.getActiveSheet(), scope.filters)) {
    if (row >= body.start && row <= body.end) found++;
  }
  return `${found} of ${body.end - body.start + 1} records found`;
}

/** The status's least width, its cell mode's, on its host (shell.css reads it beside the tabs). */
const STATUS_LEAST_WIDTH = "--sheetwrite-shell-status-least";
/** A bottom row narrower than this is a phone's: the status trims its padding and hides an idle Ready. */
const NARROW_ROW_WIDTH = 600;

/**
 * Creates a status line for the grid's selection and cell mode. It is an
 * `<output role="status">` that names Excel's cell mode (Ready, Enter, Edit or
 * Point) and follows the grid's selection and its values. While the workbook
 * has a circular reference it names it, "Circular References: A1", as Excel's
 * status bar does, with the cell only on that cell's sheet. After a change to
 * the AutoFilter's filters it shows "12 of 48 records found", as Excel's
 * status bar does, until the next other change or sheet switch. Text only; a
 * polite live region, so screen readers announce changes without interrupting.
 *
 * When the line is narrower than its text, it drops whole parts as Excel's
 * status bar does: the selection size first, then the records found and the
 * undo step, then Count, then Average, then Sum, the total people read most.
 * The cell mode and a circular reference are never dropped, except Ready on
 * a row narrower than a tablet's: it shows nothing a reader acts on, so it
 * takes no room there and the sheet tabs beside it keep the active sheet's
 * name; the parts narrow and drop first, and an idle line takes no room at
 * all. Enter, Edit and Point keep theirs. On such a row a circular reference
 * shows in Ready's place as the warning glyph and its cell, or as the glyph
 * alone where the active sheet tab needs the cell's room. Screen readers
 * still hear every part.
 *
 * @param host - Element the status is appended to.
 * @param grid - The grid whose selection and mode the status follows.
 */
export function createSelectionStatus(host: HTMLElement, grid: Grid): ShellPiece {
  const output = h("output", {
    class: "sheetwrite-shell-status",
    role: "status",
    "aria-live": "polite",
  });
  // Excel names the cell mode first, so the user knows what an arrow key does.
  const mode = h("span", "sheetwrite-shell-mode");
  // The parts as drawn, which drop out when the line is too narrow. Screen
  // readers read the whole line from `text` instead.
  const parts = h("span", { class: "sheetwrite-shell-status-parts", "aria-hidden": "true" });
  const part = (): HTMLSpanElement => {
    const element = h("span", "sheetwrite-shell-status-part");
    parts.append(element);
    return element;
  };
  const circular_part = part();
  const history_part = part();
  const records_part = part();
  const average_part = part();
  const count_part = part();
  const sum_part = part();
  const geometry_part = part();
  const drop_order = [
    geometry_part,
    records_part,
    history_part,
    count_part,
    average_part,
    sum_part,
    circular_part,
  ];
  const text = h("span", "sheetwrite-shell-status-text");
  output.append(mode, parts, text);

  let records = "";
  let circular = "";
  let circular_cell = "";
  let geometry = "";
  let totals = NO_TOTALS;
  // The last undo or redo, shown until the selection changes again.
  let history_step = "";
  const lifetime = new Scope();
  const summaries = new ScopeSlot(lifetime);

  // Show every part, then drop parts until the rest fit. It reads layout, so it
  // runs once a frame at most, after a change of text or of the host's size.
  let fit_frame = 0;
  const fit = (): void => {
    fit_frame = 0;
    const is_narrow = host.clientWidth < NARROW_ROW_WIDTH;
    output.toggleAttribute("data-narrow", is_narrow);
    for (const element of drop_order) element.classList.remove("sheetwrite-shell-status-dropped");
    // On a phone's row a circular reference takes Ready's place, as Excel
    // shows its message where Ready is; screen readers read it from `text`.
    const mark =
      is_narrow && current_mode === "ready" && circular !== ""
        ? circular_mark(circular_cell)
        : null;
    const replaces_mode = mark !== null;
    if (mark) mode.replaceChildren(mark);
    else mode.textContent = MODE_LABELS[current_mode];
    if (replaces_mode) mode.setAttribute("aria-hidden", "true");
    else mode.removeAttribute("aria-hidden");
    if (is_narrow && circular !== "") circular_part.replaceChildren(circular_mark(circular_cell));
    else circular_part.textContent = circular;
    circular_part.hidden = circular === "" || replaces_mode;
    // The line may narrow to its cell mode, or the circular reference's glyph
    // in its place, and its end padding, and no further, so the tab strip
    // beside it narrows and scrolls before either is cut; on a narrow row
    // Ready, the mode with nothing to say, keeps no room. The width is set on
    // the host, where the strip reads it too. For the circular reference,
    // which drops the line's padding, it counts the row's gap before the
    // line too, so the glyph stays inside the row's own padding.
    const style = getComputedStyle(output);
    const is_right_to_left = style.direction === "rtl";
    /** How far `element` ends from the line's start, whichever side the text starts on. */
    const end_of = (element: Element): number => {
      const box = element.getBoundingClientRect();
      const line = output.getBoundingClientRect();
      return is_right_to_left ? line.right - box.left : box.right - line.left;
    };
    let least = 0;
    if (!(is_narrow && current_mode === "ready" && !mark)) {
      const end = mark?.firstElementChild ?? mode;
      const end_padding = Number.parseFloat(style.paddingInlineEnd) || 0;
      const row_gap = mark ? Number.parseFloat(getComputedStyle(host).columnGap) || 0 : 0;
      least = Math.ceil(end_of(end) + end_padding + row_gap);
    }
    host.style.setProperty(STATUS_LEAST_WIDTH, `${least}px`);
    // The cell gives way before the active sheet tab's name: where the strip
    // leaves the line only the glyph's room, the glyph shows alone, and the
    // title and `text` still name the cell.
    const mark_cell = mark?.lastElementChild;
    if (
      mark_cell instanceof HTMLElement &&
      end_of(mark_cell) > output.getBoundingClientRect().width
    ) {
      mark_cell.hidden = true;
    }
    for (const element of drop_order) {
      if (parts.scrollWidth <= parts.clientWidth) break;
      if (!element.hidden) element.classList.add("sheetwrite-shell-status-dropped");
    }
  };
  const schedule_fit = (): void => {
    if (fit_frame === 0) fit_frame = requestAnimationFrame(fit);
  };
  lifetime.add(() => {
    if (fit_frame !== 0) cancelAnimationFrame(fit_frame);
  });
  if (typeof ResizeObserver !== "undefined") {
    const resized = new ResizeObserver(schedule_fit);
    resized.observe(host);
    // The line's own width changes too when the parts beside it change, such
    // as the sheet tabs when a sheet is added.
    resized.observe(output);
    lifetime.add(() => resized.disconnect());
  }

  let current_mode: CellMode = "ready";
  let line = "";
  const mark_idle = (): void => {
    output.toggleAttribute("data-ready", current_mode === "ready");
    output.toggleAttribute("data-idle", current_mode === "ready" && line === "");
  };
  const show_mode = (cell_mode: CellMode): void => {
    current_mode = cell_mode;
    mode.textContent = MODE_LABELS[cell_mode];
    mark_idle();
    schedule_fit();
  };
  const set_part = (element: HTMLSpanElement, value: string): void => {
    element.textContent = value;
    element.hidden = value === "";
  };
  const show = (): void => {
    const values = [
      circular,
      history_step,
      records,
      totals.average,
      totals.count,
      totals.sum,
      geometry,
    ];
    set_part(circular_part, circular);
    set_part(history_part, history_step);
    set_part(records_part, records);
    set_part(average_part, totals.average);
    set_part(count_part, totals.count);
    set_part(sum_part, totals.sum);
    set_part(geometry_part, geometry);
    line = values.filter(Boolean).join(STATUS_SEPARATOR);
    text.textContent = line;
    // The drawn line drops parts and can end in an ellipsis; the tooltip keeps it whole.
    if (line === "") output.removeAttribute("title");
    else output.title = line;
    parts.hidden = line === "";
    text.hidden = line === "";
    mark_idle();
    schedule_fit();
  };

  // A newer selection or edit makes an unfinished summary stale: the next
  // summary closes its scope, so a huge selection never queues work behind
  // the user, and an aborted summary shows nothing.
  const summarize = (): void => {
    const run = summaries.next();
    grid.summarizeSelection(run.signal).then(
      (summary) => {
        if (run.closed) return;
        run.close();
        totals = describe_summary(summary, grid.getFocusCellStyle().numberFormat);
        show();
      },
      (error: unknown) => {
        if (run.closed) return;
        run.close();
        // A grid destroyed before this piece aborts the summary: not a failure.
        if (!isAbortError(error)) throw error;
      },
    );
  };

  const on_selection = (selection: Selection | null): void => {
    history_step = "";
    geometry = describeSelection(selection, (row) => grid.sheetRowOf(row));
    show();
    summarize();
  };

  // Like Excel, the count shows after the filter changes and goes with the
  // next edit, as edits do not filter again.
  const on_change = (event: ChangeEvent): void => {
    let scope: FilterScope | undefined;
    for (const patch of event.transaction.patches) {
      scope = changed_scope(grid, patch);
      if (scope) break;
    }
    records = scope ? describe_records(grid, scope) : "";
    show_circular();
    summarize();
  };
  const read_circular = (): void => {
    const cell = grid.getCircularReference();
    const active = grid.getActiveSheet();
    circular = describe_circular_reference(cell, active);
    circular_cell = circular_cell_a1(cell, active);
  };
  const show_circular = (): void => {
    read_circular();
    show();
  };
  output.style.minWidth = `var(${STATUS_LEAST_WIDTH}, 0px)`;
  host.appendChild(output);
  lifetime.add(() => {
    output.remove();
    host.style.removeProperty(STATUS_LEAST_WIDTH);
  });
  lifetime.add(grid.on("selection", (event) => on_selection(event.selection)));
  lifetime.add(grid.on("change", on_change));
  lifetime.add(
    grid.on("active-sheet", () => {
      records = "";
      show_circular();
    }),
  );
  // Undo and redo select what they changed first, so the step outlives that selection event.
  lifetime.add(
    grid.on("history-step", (event) => {
      history_step = describe_history_step(event);
      show();
    }),
  );
  lifetime.add(grid.on("cell-mode", (event) => show_mode(event.mode)));
  show_mode(grid.getCellMode());
  read_circular();
  on_selection(grid.getSelection());

  return {
    element: output,
    destroy: () => lifetime.close(),
  };
}
