import { colToA1 } from "./a1.js";
import { actionFeedbackFor } from "./action-feedback.js";
import { h } from "./dom.js";
import { dropdown, type Dropdown } from "./dropdown.js";
import type { IconName } from "./icons/icon-names.js";
import { iconNode } from "./icons/resolve.js";
import { leave, stay } from "./motion.js";
import { searchMatchAt, searchMatchCount, searchMatchIndex } from "./search-controller.js";
import { checkStylePart } from "./style-parts.js";
import type {
  Grid,
  IconOverrides,
  ReplaceChange,
  ReplacePreview,
  SearchOptions,
  SearchResult,
} from "./types/grid.js";
import type { Theme } from "./types/render.js";
import { seedWidgetTheme } from "./widget-theme.js";

/**
 * The grid's find session, whose texts searches compare: the bar starts it
 * as it opens, moves it to the sheet shown, and ends it as it closes.
 */
export interface FindSession {
  openSession(): void;
  activeSheetChanged(): void;
  closeSession(): void;
}

/** How the grid builds its find bar. */
export interface FindBarOptions {
  /** Hides Replace. */
  readOnly?: boolean;
  icons?: IconOverrides;
  session?: FindSession;
}

/** Rows drawn beyond the list's visible height, so a fast scroll shows no gap. */
const RESULT_OVERSCAN = 4;
/** How long typing must pause before the Replace all preview is planned again. */
const PREVIEW_DELAY_MS = 150;

/** Counter label: empty when idle, "No results", or "<active+1> of <total>". */
function format_count(result: SearchResult): string {
  const count = searchMatchCount(result);
  if (count === 0) {
    return result.query ? "No results" : "";
  }

  return `${result.active + 1} of ${count}`;
}

/**
 * Replace all's summary: "8 cells, 2 of them formulas", "3 notes" or "Nothing
 * to replace", and how many of them the list shows when it shows fewer.
 */
function preview_summary({ changes, total: count, formulas }: ReplacePreview): string {
  if (count === 0) return "Nothing to replace";
  const listed =
    changes.length < count ? `; the first ${changes.length.toLocaleString("en-US")} listed` : "";
  const total = count.toLocaleString("en-US");
  if (changes[0]?.kind === "note") return `${total} ${count === 1 ? "note" : "notes"}${listed}`;

  const cells = `${total} ${count === 1 ? "cell" : "cells"}`;
  if (formulas === 0) return `${cells}${listed}`;
  if (formulas === count) return `${cells}, ${count === 1 ? "a formula" : "all formulas"}${listed}`;
  const some = formulas.toLocaleString("en-US");
  return `${cells}, ${some} of them ${formulas === 1 ? "a formula" : "formulas"}${listed}`;
}

/** A unique element ID for ARIA references inside one find bar. */
function unique_id(part: string): string {
  return `sheetwrite-find-${part}-${Math.random().toString(36).slice(2)}`;
}

/**
 * A table of cells under the find bar: a sticky header, a virtual list and a
 * status line. Only the rows in view are in the DOM, so thousands of matches
 * list without building thousands of rows. A click on a row, or Up, Down,
 * Home and End in the list, calls `onSelect` with the row's index.
 */
class CellList {
  readonly el: HTMLDivElement;
  // The header scrolls with the list, so its columns line up with the rows'.
  private readonly head = h("div", {
    class: "sheetwrite-find-results-head",
    "aria-hidden": "true",
  });
  private readonly list: HTMLDivElement;
  // Rows sit in the spacer, which find.css insets so their corners are concentric with the list's.
  private readonly spacer = h("div", "sheetwrite-find-results-rows");
  private readonly status = h("span", {
    class: "sheetwrite-find-results-status",
    "aria-live": "polite",
  });
  private readonly headers: readonly string[];
  private row_count = 0;
  private active = -1;
  /** How many of the leading columns show. */
  private columns: number;
  /** A result row's height, measured from a rendered row the first time the list shows. */
  private row_height = 0;
  private row_text: (index: number) => readonly string[] = () => [];

  constructor(
    className: string,
    label: string,
    headers: readonly string[],
    onSelect: (index: number) => void,
  ) {
    this.headers = headers;
    this.columns = headers.length;

    this.list = h(
      "div",
      {
        class: "sheetwrite-surface sheetwrite-scope sheetwrite-find-results-list",
        "data-density": "compact",
        id: unique_id("list"),
        tabIndex: 0,
        role: "listbox",
        "aria-label": label,
        style: { position: "relative", overflowY: "auto" },
        on: { scroll: () => this.render() },
      },
      this.head,
      this.spacer,
    );
    const list = this.list;
    list.addEventListener("keydown", (e) => {
      const last = this.row_count - 1;
      const target =
        e.key === "ArrowDown"
          ? Math.min(last, this.active + 1)
          : e.key === "ArrowUp"
            ? Math.max(0, this.active - 1)
            : e.key === "Home"
              ? 0
              : e.key === "End"
                ? last
                : -1;
      if (target < 0) return;
      e.preventDefault();
      e.stopPropagation();
      onSelect(target);
    });
    // Rows keep the focus where it is, as the bar's buttons do.
    this.spacer.addEventListener("mousedown", (e) => e.preventDefault());
    this.spacer.addEventListener("click", (e) => {
      const row =
        e.target instanceof Element ? e.target.closest<HTMLElement>("[data-index]") : null;
      if (row) onSelect(Number(row.dataset.index));
    });

    this.el = h(
      "div",
      { class: `sheetwrite-find-results ${className}`, hidden: true },
      list,
      this.status,
    );
    this.show_columns(this.columns);
  }

  /**
   * List `rowCount` rows, with row `active` (or none, -1) highlighted and
   * scrolled into view. Only the first `columns` columns show.
   */
  show(
    rowCount: number,
    active: number,
    status: string,
    rowText: (index: number) => readonly string[],
    columns = this.headers.length,
  ): void {
    this.row_count = rowCount;
    this.active = active;
    this.row_text = rowText;
    this.status.textContent = status;
    if (columns !== this.columns) this.show_columns(columns);
    const row_height = this.measure_row_height();
    this.spacer.style.height = `${rowCount * row_height}px`;

    const list = this.list;
    const inset = this.spacer.offsetTop;
    const top = inset + active * row_height;
    // The sticky header covers the top of the view, so a row above its foot is out of view.
    const view_top = list.scrollTop + this.head.offsetHeight;
    if (active >= 0 && top < view_top) list.scrollTop = top - this.head.offsetHeight;
    else if (active >= 0 && top + row_height > list.scrollTop + list.clientHeight)
      list.scrollTop = top + row_height - list.clientHeight;
    this.render();
  }

  private show_columns(columns: number): void {
    this.columns = columns;
    this.el.dataset.columns = String(columns);
    this.head.replaceChildren(
      ...this.headers.slice(0, columns).map((text) => h("span", null, text)),
    );
  }

  /**
   * The height find.css gives a result row, which follows the density and
   * font tokens. Measured once, from a row drawn in the shown list. Without
   * layout (a DOM that does not lay out) a row measures 0: then 1 px keeps
   * the arithmetic finite, so only the overscan rows draw, and the next call
   * measures again.
   */
  private measure_row_height(): number {
    if (this.row_height > 0) return this.row_height;
    const probe = this.create_row();
    this.spacer.appendChild(probe);
    this.row_height = probe.offsetHeight;
    probe.remove();
    return Math.max(1, this.row_height);
  }

  private create_row(): HTMLDivElement {
    return h("div", "sheetwrite-row sheetwrite-find-result");
  }

  /** Draw the rows the list's scroll position shows. */
  private render(): void {
    const list = this.list;
    const row_height = this.measure_row_height();
    const rows_top = Math.max(0, list.scrollTop - this.spacer.offsetTop);
    const first = Math.max(0, Math.floor(rows_top / row_height) - RESULT_OVERSCAN);
    const end = Math.min(
      this.row_count,
      Math.ceil((rows_top + list.clientHeight) / row_height) + RESULT_OVERSCAN,
    );
    const rows: HTMLDivElement[] = [];
    for (let index = first; index < end; index++) {
      const row = h(
        "div",
        {
          class: "sheetwrite-row sheetwrite-find-result",
          id: `${list.id}-${index}`,
          "data-index": String(index),
          role: "option",
          "aria-selected": String(index === this.active),
          style: { position: "absolute", top: `${index * row_height}px` },
        },
        // A value cut short by its column shows whole in the tooltip.
        ...this.row_text(index)
          .slice(0, this.columns)
          .map((text) => h("span", { title: text }, text)),
      );
      rows.push(row);
    }
    this.spacer.replaceChildren(...rows);

    if (this.active >= 0) list.setAttribute("aria-activedescendant", `${list.id}-${this.active}`);
    else list.removeAttribute("aria-activedescendant");
  }
}

/** The find bar's DOM, built on first open. */
interface FindBarElements {
  readonly el: HTMLDivElement;
  readonly input: HTMLInputElement;
  readonly count: HTMLSpanElement;
  readonly replaceRow: HTMLDivElement | null;
  readonly replaceToggle: HTMLButtonElement | null;
  readonly replaceInput: HTMLInputElement | null;
  readonly optionsToggle: HTMLButtonElement;
  readonly options: HTMLDivElement;
  readonly findAll: CellList;
  readonly preview: CellList | null;
}

/** A control the Windows dialog reaches with Alt and a letter. */
type AccessKeyAction = () => void;

/** The Formula column of Find All, and the result it was decided for. */
interface FormulaColumn {
  readonly result: SearchResult;
  readonly shown: boolean;
}

/**
 * Floating find/replace box pinned to the top-right of the grid host, with
 * what Excel's Find and Replace dialog holds. Rows: search (the query with its
 * match count, Previous, Next, Find All, the Replace and Options toggles and
 * Close), replace (the replacement, Replace and Replace all), Excel's Options
 * (Within, Search, Look in, Match case, Match entire cell contents) and the
 * Find All results. The DOM is built on the first `open`, so a grid that
 * never searches pays nothing for it; after that `open`/`close` only toggle
 * visibility and focus. Typing searches; Enter/Shift+Enter cycle matches;
 * Enter in the replace field replaces the active match; Esc closes. Alt and
 * the underlined letter of Excel's dialog reach its controls. The replace row
 * and its toggle are omitted entirely on a read-only grid. When
 * `config.find === false` the whole widget (find and replace) is never
 * constructed.
 */
export class FindBar {
  private readonly host: HTMLElement;
  private readonly grid: Grid;
  private readonly read_only: boolean;
  private readonly icons: IconOverrides | undefined;
  private readonly session: FindSession | undefined;
  private elements: FindBarElements | null = null;
  private _open = false;
  private options: SearchOptions = {};
  /** The changes the Replace all preview lists, in its row order. */
  private changes: ReplaceChange[] = [];
  /** The planned preview that waits for typing to pause. */
  private preview_timer: ReturnType<typeof setTimeout> | undefined;
  private result: SearchResult = { query: "", matches: [], active: -1 };
  private formula_column: FormulaColumn | null = null;
  private unsubscribe: (() => void) | null = null;
  private unsubscribe_sheet: (() => void) | null = null;
  /** Re-fits the bar's layout while it is open and the grid's width changes. */
  private resize_observer: ResizeObserver | null = null;

  constructor(
    host: HTMLElement,
    theme: Theme,
    grid: Grid,
    { readOnly = false, icons, session }: FindBarOptions = {},
  ) {
    this.host = host;
    this.grid = grid;
    this.read_only = readOnly;
    this.icons = icons;
    this.session = session;

    seedWidgetTheme(host, theme);
  }

  /** Show the bar. `replace: true` shows the replace row and focuses its field (Ctrl/Cmd+H). */
  open(opts: { replace?: boolean } = {}): void {
    this.session?.openSession();
    const elements = this.elements ?? this.build();
    stay(elements.el);
    elements.el.hidden = false;
    this.fit_layout(elements.el);
    this._open = true;
    if (opts.replace) this.show_replace(true);

    const field = opts.replace && elements.replaceInput ? elements.replaceInput : elements.input;
    field.focus();
    field.select();

    if (elements.input.value) this.search();
  }

  close(): void {
    clearTimeout(this.preview_timer);
    if (this.elements) {
      const { el } = this.elements;
      leave(el, () => {
        el.hidden = true;
      });
      this.elements.findAll.el.hidden = true;
      if (this.elements.preview) this.elements.preview.el.hidden = true;
    }
    this._open = false;

    this.grid.clearSearch();
    this.session?.closeSession();
    this.host.focus();
  }

  get isOpen(): boolean {
    return this._open;
  }

  destroy(): void {
    clearTimeout(this.preview_timer);
    this.session?.closeSession();
    this.unsubscribe?.();
    this.unsubscribe = null;
    this.unsubscribe_sheet?.();
    this.unsubscribe_sheet = null;
    this.resize_observer?.disconnect();
    this.resize_observer = null;
    this.elements?.el.remove();
    this.elements = null;
  }

  private search(): void {
    const input = this.elements?.input;
    if (input) this.grid.search(input.value, this.options);
  }

  /**
   * Stack the bar when its buttons would wrap beside the field, as on a
   * phone: the field at full width, the replace row under it, then every
   * button in one row (find.css). Measured in the one-row layout first.
   */
  private fit_layout(el: HTMLDivElement): void {
    delete el.dataset.layout;
    const actions = el.querySelector(".sheetwrite-find-row > .sheetwrite-find-actions");
    const first = actions?.firstElementChild;
    if (!actions || !first) return;
    const wrapped =
      actions.getBoundingClientRect().height > first.getBoundingClientRect().height + 1;
    if (wrapped) el.dataset.layout = "stacked";
  }

  private build(): FindBarElements {
    // Visibility is behavior; the place and every cosmetic live in find.css.
    const el = h("div", {
      class: "sheetwrite-popover sheetwrite-find",
      role: "search",
      hidden: true,
      // It grows out of the grid's top end corner, where it sits (find.css).
      "data-motion": "grow",
    });

    const find_row = h("div", "sheetwrite-find-row");

    // The match count sits inside the field, at its end, as in Google Sheets.
    const input = h("input", {
      class: "sheetwrite-field-input sheetwrite-find-input",
      placeholder: "Find in sheet",
      "aria-label": "Find in sheet",
    });
    const count = h("span", {
      class: "sheetwrite-field-addon sheetwrite-find-count",
      "aria-live": "polite",
    });
    const field = h("span", "sheetwrite-field sheetwrite-find-field", input, count);

    const prev = this.icon_button("sheetwrite-find-prev", "findPrevious", "Previous (Shift+Enter)");
    prev.addEventListener("click", () => {
      this.grid.findPrev();
    });
    const next = this.icon_button("sheetwrite-find-next", "findNext", "Next (Enter)");
    next.addEventListener("click", () => {
      this.grid.findNext();
    });
    const find_all_button = this.icon_button("sheetwrite-find-all", "findAll", "Find all");
    find_all_button.addEventListener("click", () => {
      this.show_find_all();
    });
    const replace_toggle = this.read_only
      ? null
      : this.icon_button("sheetwrite-find-replace-toggle", "replace", "Replace");
    replace_toggle?.addEventListener("click", () => {
      this.show_replace(this.elements?.replaceRow?.hidden === true);
    });
    const options_toggle = this.icon_button(
      "sheetwrite-find-options-toggle",
      "settings",
      "Options",
    );
    options_toggle.addEventListener("click", () => {
      this.toggle_options();
    });
    const close = this.icon_button("sheetwrite-find-close", "close", "Close (Esc)");
    close.addEventListener("click", () => {
      this.close();
    });

    input.addEventListener("input", () => {
      this.search();
    });

    input.addEventListener("keydown", (e) => {
      if (this.handle_field_shortcut(e)) return;

      if (e.key === "Enter") {
        e.stopPropagation();
        if (e.shiftKey) this.grid.findPrev();
        else this.grid.findNext();
      }
    });

    // Moving through matches, then the bar's own toggles, then Close.
    const actions = h("div", "sheetwrite-find-actions", prev, next, find_all_button);
    if (replace_toggle) actions.append(replace_toggle);
    actions.append(options_toggle, close);
    find_row.append(field, actions);
    el.appendChild(find_row);

    const replace = this.read_only ? null : this.build_replace_row(el);
    const options = this.build_options();
    const find_all = new CellList(
      "sheetwrite-find-all-results",
      "Find all results",
      ["Sheet", "Cell", "Value", "Formula"],
      (index) => {
        this.grid.selectMatch(index);
      },
    );
    const preview = replace
      ? new CellList(
          "sheetwrite-find-preview",
          "Replace all preview",
          ["Sheet", "Cell", "Before", "After"],
          (index) => {
            this.go_to_change(index);
          },
        )
      : null;
    if (replace && preview) {
      replace.row.after(preview.el);
      replace.input.addEventListener("input", () => {
        this.schedule_preview();
      });
      el.addEventListener("focusin", () => {
        this.schedule_preview();
      });
      el.addEventListener("focusout", () => {
        this.schedule_preview();
      });
    }
    el.append(options.panel, find_all.el);
    this.host.appendChild(el);
    if (typeof ResizeObserver !== "undefined") {
      this.resize_observer = new ResizeObserver(() => {
        if (this._open) this.fit_layout(el);
      });
      this.resize_observer.observe(this.host);
    }
    checkStylePart(el, "find", "The find bar");

    this.elements = {
      el,
      input,
      count,
      replaceRow: replace?.row ?? null,
      replaceToggle: replace_toggle,
      replaceInput: replace?.input ?? null,
      optionsToggle: options_toggle,
      options: options.panel,
      findAll: find_all,
      preview,
    };
    options.panel.id = unique_id("options");
    options_toggle.setAttribute("aria-controls", options.panel.id);
    if (replace && replace_toggle) {
      replace.row.id = unique_id("replace");
      replace_toggle.setAttribute("aria-controls", replace.row.id);
    }

    // Excel's Find and Replace dialog: Alt and the underlined letter.
    const access_keys: Record<string, AccessKeyAction> = {
      n: () => input.focus(),
      f: () => this.grid.findNext(),
      i: () => this.show_find_all(),
      t: () => this.toggle_options(),
      h: () => this.focus_option(options.within),
      s: () => this.focus_option(options.searchBy),
      l: () => this.focus_option(options.lookIn),
      c: () => this.focus_option(options.matchCase, true),
      o: () => this.focus_option(options.wholeCell, true),
      ...(replace && {
        e: () => {
          this.show_replace(true);
          replace.input.focus();
        },
        r: () => replace.replaceButton.click(),
        a: () => replace.allButton.click(),
      }),
    };
    el.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        this.close();
        return;
      }
      if (!e.altKey || e.ctrlKey || e.metaKey) return;
      // On macOS Option+letter types a character instead (Option+C is ç), so
      // it never equals the letter and typing keeps working there.
      const action = access_keys[e.key.toLowerCase()];
      if (!action) return;
      e.preventDefault();
      e.stopPropagation();
      action();
    });

    this.unsubscribe = this.grid.on("search", (result) => {
      this.update(result);
    });
    this.unsubscribe_sheet = this.grid.on("active-sheet", () => {
      this.session?.activeSheetChanged();
    });
    return this.elements;
  }

  /** The replace row, hidden until Ctrl/Cmd+H or the Replace toggle shows it. */
  private build_replace_row(el: HTMLDivElement): {
    row: HTMLDivElement;
    input: HTMLInputElement;
    replaceButton: HTMLButtonElement;
    allButton: HTMLButtonElement;
  } {
    const replace_row = h("div", { class: "sheetwrite-find-replace-row", hidden: true });

    const replace_input = h("input", {
      class: "sheetwrite-input sheetwrite-find-replace-input",
      placeholder: "Replace with",
      "aria-label": "Replace with",
    });

    const replace_button = this.text_button("sheetwrite-find-replace", "Replace", () => {
      this.grid.replaceCurrent(replace_input.value);
    });
    const all_button = this.text_button("sheetwrite-find-replace-all", "Replace all", () => {
      this.grid.replaceAll(replace_input.value);
    });

    replace_input.addEventListener("keydown", (e) => {
      if (this.handle_field_shortcut(e)) return;

      if (e.key === "Enter") {
        e.stopPropagation();
        e.preventDefault();
        replace_button.click();
      }
    });

    const actions = h("div", "sheetwrite-find-actions", replace_button, all_button);
    replace_row.append(replace_input, actions);
    el.appendChild(replace_row);
    return {
      row: replace_row,
      input: replace_input,
      replaceButton: replace_button,
      allButton: all_button,
    };
  }

  /** Show or hide the replace row, and its preview with it. */
  private show_replace(shown: boolean): void {
    const elements = this.elements;
    if (!elements?.replaceRow || !elements.replaceToggle) return;
    elements.replaceRow.hidden = !shown;
    elements.replaceToggle.setAttribute("aria-expanded", String(shown));
    if (!shown && elements.preview) elements.preview.el.hidden = true;
  }

  /**
   * Excel's Options: Within, Search and Look in as labelled selects on one
   * grid, then Match case and Match entire cell contents on one row.
   */
  private build_options(): {
    panel: HTMLDivElement;
    within: Dropdown;
    searchBy: Dropdown;
    lookIn: Dropdown;
    matchCase: HTMLInputElement;
    wholeCell: HTMLInputElement;
  } {
    const panel = h("div", { class: "sheetwrite-find-options", hidden: true });

    const within = this.select(panel, "Within", "H", [
      ["sheet", "Sheet"],
      ["workbook", "Workbook"],
    ]);
    const search_by = this.select(panel, "Search", "S", [
      ["rows", "By Rows"],
      ["columns", "By Columns"],
    ]);
    const look_in = this.select(panel, "Look in", "L", [
      ["formulas", "Formulas"],
      ["values", "Values"],
      ["notes", "Notes"],
    ]);
    const checks = h("div", "sheetwrite-find-checks");
    const match_case = this.checkbox(checks, "Match case", "C");
    const whole_cell = this.checkbox(checks, "Match entire cell contents", "O");
    panel.appendChild(checks);

    const apply = (): void => {
      this.options = {
        within: within.value === "workbook" ? "workbook" : "sheet",
        searchBy: search_by.value === "columns" ? "columns" : "rows",
        lookIn:
          look_in.value === "values" || look_in.value === "notes" ? look_in.value : "formulas",
        matchCase: match_case.checked,
        wholeCell: whole_cell.checked,
      };
      const input = this.elements?.input;
      if (input) {
        const label = this.options.within === "workbook" ? "Find in workbook" : "Find in sheet";
        input.placeholder = label;
        input.setAttribute("aria-label", label);
      }
      this.search();
    };
    for (const control of [within, search_by, look_in, match_case, whole_cell]) {
      control.addEventListener("change", apply);
    }

    return {
      panel,
      within,
      searchBy: search_by,
      lookIn: look_in,
      matchCase: match_case,
      wholeCell: whole_cell,
    };
  }

  private toggle_options(): void {
    const elements = this.elements;
    if (!elements) return;
    const hidden = !elements.options.hidden;
    elements.options.hidden = hidden;
    elements.optionsToggle.setAttribute("aria-expanded", String(!hidden));
  }

  /** Show the options, then focus `control`, or toggle a checkbox, as Alt+letter does in Excel. */
  private focus_option(control: Dropdown | HTMLInputElement, toggle = false): void {
    if (this.elements?.options.hidden) this.toggle_options();
    control.focus();
    if (toggle) control.click();
  }

  /** Find All: list every match with its sheet, cell, value and formula. */
  private show_find_all(): void {
    const find_all = this.elements?.findAll;
    if (!find_all) return;
    if (find_all.el.hidden) {
      find_all.el.hidden = false;
      this.search();
    }
    this.render_find_all();
  }

  private update(result: SearchResult): void {
    this.result = result;
    const elements = this.elements;
    if (!elements) return;
    elements.count.textContent = format_count(result);
    if (!elements.findAll.el.hidden) this.render_find_all();
    this.schedule_preview();
  }

  /**
   * Whether Find All shows its Formula column: only when a match holds a
   * formula. Decided once per search result, not on every redraw.
   */
  private formula_column_shown(): boolean {
    if (this.formula_column?.result === this.result) return this.formula_column.shown;
    const store = this.grid.store;
    const result = this.result;
    let shown = false;
    for (let index = 0; index < searchMatchCount(result) && !shown; index++) {
      const addr = searchMatchAt(result, index);
      shown = addr !== null && (store.getFormula(addr) ?? "") !== "";
    }
    this.formula_column = { result, shown };
    return shown;
  }

  private render_find_all(): void {
    const result = this.result;
    const count = searchMatchCount(result);
    const store = this.grid.store;
    const names = new Map(store.getWorkbook().sheets.map((sheet) => [sheet.id, sheet.name]));
    const columns = this.formula_column_shown() ? 4 : 3;
    this.elements?.findAll.show(
      count,
      result.active,
      `${count} ${count === 1 ? "cell" : "cells"} found`,
      (index) => {
        const addr = searchMatchAt(result, index);
        if (!addr) return [];
        return [
          names.get(addr.sheet) ?? addr.sheet,
          // Excel's Find All shows absolute references.
          `$${colToA1(addr.col)}$${addr.row + 1}`,
          this.grid.getCellText(addr),
          store.getFormula(addr) ?? "",
        ];
      },
      columns,
    );
  }

  /**
   * Plan the preview once typing or focus changes pause, so a burst of keys
   * plans it once: each plan runs the replacement over every match.
   */
  private schedule_preview(): void {
    clearTimeout(this.preview_timer);
    this.preview_timer = setTimeout(() => {
      this.render_preview();
    }, PREVIEW_DELAY_MS);
  }

  /**
   * Show what Replace all will change while the replace field has text or
   * focus: a summary, and the first changes, each cell or note with its text
   * before and after.
   */
  private render_preview(): void {
    const preview = this.elements?.preview;
    const replace_input = this.elements?.replaceInput;
    if (!preview || !replace_input) return;
    const focused = document.activeElement;
    const engaged =
      replace_input.value !== "" ||
      (focused instanceof Node && (focused === replace_input || preview.el.contains(focused)));
    preview.el.hidden =
      !this.result.query || !engaged || this.elements?.replaceRow?.hidden === true;
    if (preview.el.hidden) return;

    const planned = this.grid.previewReplaceAll(replace_input.value);
    const { changes } = planned;
    this.changes = changes;
    const active = searchMatchAt(this.result, this.result.active);
    const active_row = active
      ? changes.findIndex(
          ({ addr }) =>
            addr.sheet === active.sheet && addr.row === active.row && addr.col === active.col,
        )
      : -1;
    const names = new Map(
      this.grid.store.getWorkbook().sheets.map((sheet) => [sheet.id, sheet.name]),
    );
    preview.show(changes.length, active_row, preview_summary(planned), (index) => {
      const change = changes[index];
      if (!change) return [];
      const { addr } = change;
      return [
        names.get(addr.sheet) ?? addr.sheet,
        `$${colToA1(addr.col)}$${addr.row + 1}`,
        change.before,
        change.after,
      ];
    });
  }

  /** Go to the cell of one previewed change, as clicking a Find All result does. */
  private go_to_change(index: number): void {
    const addr = this.changes[index]?.addr;
    if (!addr) return;
    const match = searchMatchIndex(this.result, addr);
    if (match >= 0) this.grid.selectMatch(match);
  }

  /**
   * Ctrl/Cmd+F and Ctrl/Cmd+H pressed while a find-bar field is focused switch
   * fields instead of falling through to the browser's native find dialog (the
   * grid's host handler never sees keys originating in editable widgets).
   */
  private handle_field_shortcut(e: KeyboardEvent): boolean {
    if (!(e.ctrlKey || e.metaKey)) return false;
    const key = e.key.toLowerCase();
    if (key !== "f" && key !== "h") return false;

    e.preventDefault();
    e.stopPropagation();
    this.open({ replace: key === "h" });
    return true;
  }

  /** A label and its dropdown, two cells of the options grid; `access_key` is Excel's Alt letter. */
  private select(
    panel: HTMLDivElement,
    text: string,
    access_key: string,
    choices: readonly (readonly [value: string, label: string])[],
  ): Dropdown {
    const select = dropdown(choices, choices[0]?.[0] ?? "");
    select.id = unique_id("option");
    select.setAttribute("aria-keyshortcuts", `Alt+${access_key}`);
    panel.append(h("label", { class: "sheetwrite-find-option", htmlFor: select.id }, text), select);
    return select;
  }

  /** A labelled checkbox in the options panel; `access_key` is Excel's Alt letter. */
  private checkbox(row: HTMLDivElement, text: string, access_key: string): HTMLInputElement {
    const box = h("input", {
      type: "checkbox",
      class: "sheetwrite-check",
      "aria-keyshortcuts": `Alt+${access_key}`,
    });
    row.append(h("label", "sheetwrite-choice sheetwrite-find-check", box, text));
    return box;
  }

  /**
   * A ghost icon button that does not take the focus (mousedown is
   * suppressed). `title` is its tooltip and its accessible name. A toggle
   * reports its state with aria-expanded, which the primitive draws as on.
   */
  private icon_button(class_name: string, icon: IconName, title: string): HTMLButtonElement {
    const btn = h(
      "button",
      {
        type: "button",
        class: `sheetwrite-icon-button ${class_name}`,
        "data-variant": "ghost",
        title,
        "aria-label": title,
      },
      h("span", "sheetwrite-icon-slot", iconNode(icon, this.icons)),
    );
    // A press does not take the focus, so it stays where the user was typing.
    btn.addEventListener("mousedown", (e) => e.preventDefault());
    return btn;
  }

  /** An outlined text button that keeps the focus where it is and reports a slow command. */
  private text_button(class_name: string, label: string, on_click: () => void): HTMLButtonElement {
    const btn = h("button", { type: "button", class: `sheetwrite-button ${class_name}` }, label);
    btn.addEventListener("mousedown", (e) => e.preventDefault());
    btn.addEventListener("click", () => {
      const feedback = actionFeedbackFor(this.grid);
      if (feedback) void feedback.run(`find:${class_name}`, on_click, btn);
      else on_click();
    });
    return btn;
  }
}
