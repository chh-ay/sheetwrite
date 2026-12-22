import { cellA1, formatNumber, type DocumentOp, type Grid, type Workbook } from "@sheetwrite/core";
import { formulaAssistAddon } from "@sheetwrite/formula-assist";

import { fitColumnsToHost, flashCells, openAtTopLeft } from "../lib/grid-view.js";
import type { LiveScenario } from "./live-scenario.js";
import { createListeners, mountShowcaseShell, requireApplied } from "./showcase-shell.js";

// The formula assist showcase: a year of sales with a margin, a margin share
// and a running total per month, and a totals row. Three cells are left empty:
// a total, a margin and a running total. Their neighbours agree on a formula,
// so typing `=` in the formula bar shows the rest of it as ghost text.

export const SALES_SHEET = "sales";

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
] as const;
const HEADERS = ["Month", "Revenue", "Cost", "Margin", "Margin %", "Running revenue"] as const;
const MONEY = "$#,##0";
const PERCENT = "0.0%";
/** 0-based: the header row, one row per month, then the totals row. */
const FIRST_ROW = 1;
const LAST_ROW = FIRST_ROW + MONTHS.length - 1;
const TOTALS_ROW = LAST_ROW + 1;

/**
 * The cells left empty, with the formula their neighbours agree on: the cost
 * total between the revenue and margin totals, July's margin and July's
 * running total between June's and August's.
 */
export const OPEN_CELLS = {
  total: { row: TOTALS_ROW, col: 2, formula: `=SUM(C${FIRST_ROW + 1}:C${LAST_ROW + 1})` },
  margin: { row: FIRST_ROW + 6, col: 3, formula: "=B8-C8" },
  running: { row: FIRST_ROW + 6, col: 5, formula: "=F7+B8" },
} as const;

/**
 * The cells the formula help steps type in, under the totals: a function
 * picked from the list, with its arguments, and a formula with a typo.
 */
export const HELP_CELLS = {
  average: { row: TOTALS_ROW + 2, col: 1, label: "Average", start: "=AVER", args: "B2:B13" },
  check: { row: TOTALS_ROW + 3, col: 1, label: "Check", typo: "=SUMM(B2:B13)" },
} as const;

export type HelpCellId = keyof typeof HELP_CELLS;

/** The A1 name of a help cell, as the steps show it. */
export function helpCellName(id: HelpCellId): string {
  return cellA1(HELP_CELLS[id].row, HELP_CELLS[id].col);
}

export type OpenCellId = keyof typeof OPEN_CELLS;
const OPEN_IDS = Object.keys(OPEN_CELLS) as OpenCellId[];

/** The A1 name of an open cell, as the steps and the name box show it. */
export function openCellName(id: OpenCellId): string {
  return cellA1(OPEN_CELLS[id].row, OPEN_CELLS[id].col);
}

/** Every formula the sheet holds once the open cells are filled in. */
export const FORMULA_COUNT = MONTHS.length * 3 + 4;

/** The sales sheet, its columns widened to end at the host's right edge. */
function sales_workbook(host_width: number): Workbook {
  const money = { type: "number", numberFormat: MONEY } as const;
  const row_count = TOTALS_ROW + 8;
  const columns = [
    { key: "month", header: "A", width: 72, type: "text" as const },
    { key: "revenue", header: "B", width: 96, ...money },
    { key: "cost", header: "C", width: 96, ...money },
    { key: "margin", header: "D", width: 96, ...money },
    { key: "share", header: "E", width: 88, type: "number" as const, numberFormat: PERCENT },
    { key: "running", header: "F", width: 136, ...money },
  ];
  fitColumnsToHost(columns, host_width, row_count);
  return {
    activeSheet: SALES_SHEET,
    sheets: [{ id: SALES_SHEET, name: "Sales", rowCount: row_count, columns }],
  };
}

/** The sheet's values and formulas, with the open cells left empty. */
function sales_operations(): DocumentOp[] {
  const operations: DocumentOp[] = [];
  const put = (row: number, col: number, value: string | number): void => {
    if (OPEN_IDS.some((id) => OPEN_CELLS[id].row === row && OPEN_CELLS[id].col === col)) return;
    const cell =
      typeof value === "string" && value.startsWith("=")
        ? { kind: "formula" as const, src: value }
        : { kind: "literal" as const, value };
    operations.push({ op: "set", addr: { sheet: SALES_SHEET, row, col }, value: cell });
  };

  HEADERS.forEach((header, col) => put(0, col, header));
  MONTHS.forEach((month, index) => {
    const row = FIRST_ROW + index;
    const line = row + 1;
    put(row, 0, month);
    put(row, 1, 38_000 + ((index * 7_919) % 21_000));
    put(row, 2, 22_000 + ((index * 5_003) % 9_000));
    put(row, 3, `=B${line}-C${line}`);
    put(row, 4, `=D${line}/B${line}`);
    put(row, 5, index === 0 ? `=B${line}` : `=F${line - 1}+B${line}`);
  });
  put(TOTALS_ROW, 0, "Total");
  for (const col of [1, 2, 3]) {
    const letter = "ABCD".charAt(col);
    put(TOTALS_ROW, col, `=SUM(${letter}${FIRST_ROW + 1}:${letter}${LAST_ROW + 1})`);
  }
  put(TOTALS_ROW, 4, `=D${TOTALS_ROW + 1}/B${TOTALS_ROW + 1}`);
  for (const cell of Object.values(HELP_CELLS)) put(cell.row, 0, cell.label);
  return operations;
}

/** One open cell as the steps show it. */
export interface OpenCellReading {
  /** The formula the cell holds; null while it is empty. */
  readonly formula: string | null;
  /** Its value as the sheet formats it. */
  readonly value: string;
}

export interface FormulaAssistSnapshot {
  /** The selected cell in A1, as the name box shows it. */
  readonly selected: string | null;
  /** The ghost text on screen; empty while there is none. */
  readonly suggestion: string;
  readonly cells: Readonly<Record<OpenCellId, OpenCellReading>>;
  /** Characters that Tab or a word key wrote beyond the one key pressed. */
  readonly keystrokesSaved: number;
  /** Whether "Watch it" is typing. */
  readonly watching: boolean;
  /** What the formula bar's help last showed for each help step; empty before it showed. */
  readonly help: FormulaHelpReading;
}

/** The formula bar's help, as the steps read it back. */
export interface FormulaHelpReading {
  /** The function list as you type. */
  readonly functions: readonly string[];
  /** The argument guide: the function's arguments, and the one the caret is in. */
  readonly signature: string;
  readonly argument: string;
  /** The live error and the fix offered under it. */
  readonly error: string;
  readonly fix: string;
  /** The formula after the fix. */
  readonly fixed: string;
}

const NO_HELP: FormulaHelpReading = {
  functions: [],
  signature: "",
  argument: "",
  error: "",
  fix: "",
  fixed: "",
};

export interface FormulaAssistScenario extends LiveScenario<FormulaAssistSnapshot> {
  /** Select an open cell and put the caret in the formula bar, ready to type. */
  select(id: OpenCellId): void;
  /** Press Tab in the formula bar, as a keyboard would; for screens without one. */
  pressTab(): Promise<void>;
  /** Fill the empty total and margin by typing in the formula bar, key by key. */
  watch(): Promise<void>;
  /** Type the start of a function name in the Average cell, so the function list shows. */
  typeFunctionStart(): Promise<void>;
  /** Take the listed function with Tab and type its argument, so the argument guide shows. */
  typeArguments(): Promise<void>;
  /** Type a formula with a misspelled function in the Check cell, so its error shows. */
  typeTypo(): Promise<void>;
  /** Take the offered fix with Tab. */
  takeFix(): Promise<void>;
  /** Empty the open cells again and zero the readout. */
  reset(): void;
}

/** Pause between the keys "Watch it" types, and how long it shows a suggestion before Tab. */
const KEY_PAUSE_MS = 260;
const SUGGESTION_HOLD_MS = 1_400;
const AFTER_ACCEPT_MS = 700;
/** How long "Watch it" waits for the predictor's first suggestion. */
const SUGGESTION_TIMEOUT_MS = 5_000;
const POLL_MS = 50;

function pause(milliseconds: number, signal: AbortSignal): Promise<void> {
  signal.throwIfAborted();
  const { promise, resolve, reject } = Promise.withResolvers<void>();
  const timer = setTimeout(resolve, milliseconds);
  signal.addEventListener(
    "abort",
    () => {
      clearTimeout(timer);
      reject(signal.reason);
    },
    { once: true },
  );
  return promise;
}

/** A key as the field receives it from a keyboard: keydown first, so the bar's own keys run. */
function press(field: HTMLTextAreaElement, key: string): void {
  field.dispatchEvent(
    new KeyboardEvent("keydown", { key, code: key, bubbles: true, cancelable: true }),
  );
}

/** Type `char` at the caret as a keyboard would: the text changes, then the field's input event. */
function type_char(field: HTMLTextAreaElement, char: string): void {
  field.setRangeText(char, field.selectionStart, field.selectionEnd, "end");
  field.dispatchEvent(
    new InputEvent("input", { bubbles: true, inputType: "insertText", data: char }),
  );
}

/** Mount the sales sheet in the spreadsheet shell, with formula assist installed. */
export function createFormulaAssistScenario(host: HTMLElement): FormulaAssistScenario {
  const controller = new AbortController();
  const listeners = createListeners();
  let grid: Grid | null = null;
  let dispose = () => {};
  let selected: string | null = null;
  let suggestion = "";
  let keystrokes_saved = 0;
  /** The formula's length when a key that takes the suggestion went down. */
  let length_before_key: number | null = null;
  /** Aborts the running "Watch it"; null while it doesn't run. */
  let watching: AbortController | null = null;
  /** The open cells that hold a formula, to tint each one as it gets it. */
  const filled = new Set<OpenCellId>();
  let stop_flash = () => {};
  let help: FormulaHelpReading = NO_HELP;

  const formula_bar = (): HTMLTextAreaElement => {
    const field = host.querySelector<HTMLTextAreaElement>('textarea[aria-label="Formula bar"]');
    if (field === null) throw new Error("The spreadsheet shell has no formula bar");
    return field;
  };

  const read_cell = (id: OpenCellId): OpenCellReading => {
    const { row, col } = OPEN_CELLS[id];
    const addr = { sheet: SALES_SHEET, row, col };
    const value = grid?.store.getCell(addr).resolved;
    const source = grid?.store.getFormula(addr) ?? null;
    const formula = source === null ? null : `=${source.replace(/^=/, "")}`;
    return {
      formula,
      value: typeof value === "number" ? formatNumber(value, MONEY) : String(value ?? ""),
    };
  };

  const select = (id: OpenCellId): void => {
    const current = grid;
    if (current === null) throw new Error("The sheet is still loading");
    const { row, col } = OPEN_CELLS[id];
    current.setSelection({ kind: "cell", addr: { sheet: SALES_SHEET, row, col } });
    current.scrollToCell({ sheet: SALES_SHEET, row, col });
    // Select the bar's text, so a formula typed into a filled cell replaces it.
    const field = formula_bar();
    field.focus();
    field.select();
  };

  // A pointer that selects an empty open cell moves the caret to the formula
  // bar, where suggestions show: typing `=` in the cell opens the cell editor,
  // which keeps Excel's AutoComplete only.
  const on_pointer_up = (event: PointerEvent): void => {
    const current = grid;
    if (current === null || watching !== null || !(event.target instanceof Element)) return;
    if (event.target.closest("textarea, input, button, [role='dialog']") !== null) return;
    const selection = current.getSelection();
    if (selection?.kind !== "cell") return;
    const { row, col } = selection.addr;
    const open = OPEN_IDS.find(
      (id) => OPEN_CELLS[id].row === row && OPEN_CELLS[id].col === col && !read_cell(id).formula,
    );
    if (open === undefined) return;
    requestAnimationFrame(() => formula_bar().focus());
  };

  // Tab and the word keys write the suggestion; what they wrote beyond the
  // one key is what the reader didn't type. The bar sends its input event
  // while it handles the key, so the count is done before the next key.
  const on_key_down = (event: KeyboardEvent): void => {
    length_before_key = null;
    const field = event.target;
    if (
      !(field instanceof HTMLTextAreaElement) ||
      field.getAttribute("aria-label") !== "Formula bar"
    )
      return;
    const takes_word = event.key === "ArrowRight" && (event.ctrlKey || event.altKey);
    if ((event.key !== "Tab" && !takes_word) || suggestion === "") return;
    length_before_key = field.value.length;
  };

  const on_input = (event: Event): void => {
    const before = length_before_key;
    length_before_key = null;
    if (before === null || !(event.target instanceof HTMLTextAreaElement)) return;

    const written = event.target.value.length - before;
    if (written <= 1) return;

    keystrokes_saved += written - 1;
    listeners.notify();
  };

  /**
   * What the formula bar's help shows now: the function list the bar names
   * as the list it controls, the argument guide, and a live error with its
   * fix. A part that is not on screen keeps what it last showed, so a step
   * still reads its result after the bar loses the focus.
   */
  const read_help = (): FormulaHelpReading => {
    const field = host.querySelector<HTMLTextAreaElement>('textarea[aria-label="Formula bar"]');
    const list_id = field?.getAttribute("aria-controls");
    const list = list_id ? document.getElementById(list_id) : null;
    const functions =
      list !== null && list.offsetParent !== null
        ? Array.from(list.querySelectorAll('[role="option"]'), (option) =>
            option.textContent.trim(),
          )
        : [];
    const signature = document.querySelector(".sheetwrite-formula-signature");
    const text = (selector: string) => document.querySelector(selector)?.textContent.trim() ?? "";
    return {
      functions: functions.length > 0 ? functions : help.functions,
      signature: signature?.textContent.trim() || help.signature,
      argument: signature?.querySelector("strong")?.textContent.trim() || help.argument,
      error: text(".sheetwrite-formula-error") || help.error,
      fix: text(".sheetwrite-formula-fix") || help.fix,
      fixed: help.fixed,
    };
  };

  // The formula bar draws the ghost text in a mirror layer on <body>, over
  // the field, and its help under it; follow both so the steps can show them.
  const ghost_observer = new MutationObserver(() => {
    const ghost = document.querySelector(".sheetwrite-formula-ghost")?.textContent ?? "";
    const next_help = read_help();
    const help_changed = JSON.stringify(next_help) !== JSON.stringify(help);
    if (ghost === suggestion && !help_changed) return;
    suggestion = ghost;
    help = next_help;
    listeners.notify();
  });

  const stop_watching_on_input = (event: Event): void => {
    if (event.isTrusted) watching?.abort(new DOMException("The reader took over", "AbortError"));
  };

  const ready = (async () => {
    const shell = await mountShowcaseShell(
      host,
      { workbook: sales_workbook(host.clientWidth) },
      controller.signal,
      [formulaAssistAddon()],
    );
    if (!shell) return;
    grid = shell.grid;
    requireApplied(grid.applyRemoteOperations(sales_operations()), "The sales sheet");
    const stop_changes = grid.on("change", () => {
      const current = grid;
      if (current === null) return;
      // Tint each open cell as it gets its formula, so the fill is easy to see.
      const newly_filled = OPEN_IDS.filter((id) => !filled.has(id) && read_cell(id).formula);
      for (const id of OPEN_IDS) {
        if (read_cell(id).formula) filled.add(id);
        else filled.delete(id);
      }
      if (newly_filled.length > 0) {
        stop_flash();
        stop_flash = flashCells(
          current,
          newly_filled.map((id) => {
            const { row, col } = OPEN_CELLS[id];
            return { sheet: SALES_SHEET, start: { row, col }, end: { row, col } };
          }),
        );
      }
      listeners.notify();
    });
    const stop_selection = grid.on("selection", ({ sheetFocus: focus }) => {
      selected = focus === null ? null : cellA1(focus.row, focus.col);
      listeners.notify();
    });
    openAtTopLeft(grid);
    ghost_observer.observe(document.body, { childList: true, subtree: true, characterData: true });
    const options = { capture: true, signal: controller.signal };
    host.addEventListener("pointerup", on_pointer_up, options);
    host.addEventListener("keydown", on_key_down, options);
    host.addEventListener("input", on_input, options);
    document.addEventListener("pointerdown", stop_watching_on_input, options);
    document.addEventListener("keydown", stop_watching_on_input, options);
    dispose = () => {
      stop_changes();
      stop_flash();
      stop_selection();
      ghost_observer.disconnect();
      shell.dispose();
    };
    listeners.notify();
  })();

  /** Poll until `shown` holds: the bar's help loads with the first formula typed. */
  const wait_until = async (shown: () => boolean, what: string, signal: AbortSignal) => {
    const deadline = performance.now() + SUGGESTION_TIMEOUT_MS;
    while (!shown()) {
      if (performance.now() > deadline) throw new Error(`${what} did not show`);
      await pause(POLL_MS, signal);
    }
  };

  const wait_for_suggestion = (signal: AbortSignal) =>
    wait_until(() => suggestion !== "", "A suggestion for this cell", signal);

  /** Select a help cell and type `text` in the formula bar over what it holds. */
  const type_in = (id: HelpCellId, text: string): HTMLTextAreaElement => {
    const current = grid;
    if (current === null) throw new Error("The sheet is still loading");
    const addr = { sheet: SALES_SHEET, row: HELP_CELLS[id].row, col: HELP_CELLS[id].col };
    current.setSelection({ kind: "cell", addr });
    current.scrollToCell(addr);
    const field = formula_bar();
    field.focus();
    field.select();
    for (const char of text) type_char(field, char);
    return field;
  };

  /** Give the bar the focus back with the caret at the end, as a step's button took it. */
  const refocus_bar = (): HTMLTextAreaElement => {
    const field = formula_bar();
    field.focus();
    field.setSelectionRange(field.value.length, field.value.length);
    return field;
  };

  /**
   * Type `=` into an open cell's formula bar, wait for the suggestion, and
   * take it. Only `=`: a letter would open the function list, which hides a
   * suggestion that no list entry starts.
   */
  const fill_by_typing = async (id: OpenCellId, signal: AbortSignal) => {
    select(id);
    const field = formula_bar();
    await pause(KEY_PAUSE_MS, signal);
    type_char(field, "=");
    await wait_for_suggestion(signal);
    await pause(SUGGESTION_HOLD_MS, signal);
    press(field, "Tab");
    await pause(AFTER_ACCEPT_MS, signal);
    press(field, "Enter");
    await pause(AFTER_ACCEPT_MS, signal);
  };

  return {
    ready,
    subscribe: listeners.subscribe,
    snapshot: () => ({
      selected,
      suggestion,
      cells: {
        total: read_cell("total"),
        margin: read_cell("margin"),
        running: read_cell("running"),
      },
      keystrokesSaved: keystrokes_saved,
      watching: watching !== null,
      help,
    }),
    select,
    async pressTab() {
      // Pressing the step's button moved the focus off the bar, which hides
      // the suggestion. Give the bar the focus back, wait for the suggestion
      // to show again, then press Tab.
      const field = refocus_bar();
      await wait_for_suggestion(controller.signal);
      press(field, "Tab");
    },
    async typeFunctionStart() {
      type_in("average", HELP_CELLS.average.start);
      await wait_until(() => help.functions.length > 0, "The function list", controller.signal);
    },
    async typeArguments() {
      // Typed again: pressing this step's button took the focus from the bar,
      // which closed the list.
      const field = type_in("average", HELP_CELLS.average.start);
      await wait_until(
        () => field.getAttribute("aria-activedescendant") !== null,
        "The function list",
        controller.signal,
      );
      // Tab takes the highlighted name and opens its bracket, as in Excel.
      press(field, "Tab");
      for (const char of HELP_CELLS.average.args) type_char(field, char);
      await wait_until(() => help.argument !== "", "The argument guide", controller.signal);
    },
    async typeTypo() {
      type_in("check", HELP_CELLS.check.typo);
      await wait_until(() => help.fix !== "", "The error's fix", controller.signal);
    },
    async takeFix() {
      const field = type_in("check", HELP_CELLS.check.typo);
      await wait_until(
        () => document.querySelector(".sheetwrite-formula-fix") !== null,
        "The error's fix",
        controller.signal,
      );
      press(field, "Tab");
      help = { ...help, fixed: field.value };
      listeners.notify();
    },
    async watch() {
      if (watching !== null) return;
      const run = new AbortController();
      watching = run;
      listeners.notify();
      try {
        await fill_by_typing("total", run.signal);
        await fill_by_typing("margin", run.signal);
      } catch (cause) {
        // The reader pressing a key or the pointer stops the demo where it is.
        if (!run.signal.aborted) throw cause;
      } finally {
        watching = null;
        listeners.notify();
      }
    },
    reset() {
      const current = grid;
      if (current === null) return;
      watching?.abort(new DOMException("Start over", "AbortError"));
      current.applyTransaction({
        patches: [...Object.values(OPEN_CELLS), ...Object.values(HELP_CELLS)].map(
          ({ row, col }) => ({
            op: "set",
            addr: { sheet: SALES_SHEET, row, col },
            value: { kind: "literal", value: null },
          }),
        ),
      });
      openAtTopLeft(current);
      keystrokes_saved = 0;
      help = NO_HELP;
      listeners.notify();
    },
    dispose() {
      watching?.abort(new DOMException("Disposed", "AbortError"));
      controller.abort();
      dispose();
    },
  };
}
