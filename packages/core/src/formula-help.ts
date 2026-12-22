// Formula help in a formula editor: the function list as you type, the
// argument guide, live errors with their fixes and coloured references. This
// module is a chunk of its own: formula-assist.ts loads it on the first
// formula edit. Every feature reads one `analyzeFormula` result.

import { h } from "./dom.js";
import { EDIT_SURFACE_ATTRIBUTE } from "./editor-textarea.js";
import {
  analyzeFormula,
  argumentOf,
  functionCompletion,
  type FormulaAnalysis,
  type FormulaCall,
  type FormulaCompletion,
  type FormulaCompletionItem,
  type FormulaDiagnostic,
  type FormulaNames,
  type FormulaTableNames,
} from "./formula-analysis.js";
import { RANGE_FILL_ALPHA, referenceColor } from "./formula-colors.js";
import { FormulaGhost } from "./formula-ghost.js";
import { boxIn, layerParent, type MirrorMark, TextMirror } from "./formula-mirror.js";
import type { FormulaReference } from "./formula-references.js";
import { formulaEntry, formulaTokens } from "./formula-syntax.js";
import { storeFunctions } from "./functions/function-list.js";
import { argumentLabel, signature } from "./functions/signature.js";
import type { FormulaFunctionMetadata } from "./functions/types.js";
import { listStep } from "./list-step.js";
import { fillsScreen, POPUP_VIEWPORT_MARGIN } from "./menu-surface.js";
import { sheetNameKey } from "./name-key.js";
import { storeEngine } from "./store/engine-registry.js";
import type { FormulaPreview, FormulaPreviewValue } from "./store/formula-preview-result.js";
import { checkStylePart } from "./style-parts.js";
import { tableColumnText } from "./table-column-text.js";
import type { CellAddress, HighlightRange, SheetId } from "./types/coordinates.js";
import type { Theme } from "./types/render.js";
import type { Store } from "./types/store.js";
import { seedWidgetTheme } from "./widget-theme.js";

/** The text fields formula help works in: the cell editor and the formula bar. */
export type FormulaEditorElement = HTMLInputElement | HTMLTextAreaElement;

/**
 * What formula help needs from the grid. Deliberately small, so the built-in
 * editors stay thin defaults over public grid methods.
 */
export interface AssistDeps {
  /**
   * Paint (or, with `null`, clear) the ranges referenced by the formula being
   * edited. Backed by `Grid.highlightCells`; per-range color is honored.
   */
  highlightCells: (ranges: HighlightRange[] | null) => void;
  /** Sheet id the formula's unqualified references resolve against (the active sheet). */
  sheet: () => SheetId;
  /** The data address of the cell being edited, which the result preview evaluates in. */
  cell: () => Readonly<CellAddress> | null;
  /** The store whose sheets and functions the formula uses. */
  store: Store;
  /**
   * Show the suggestions of the store's formula suggester as ghost text: the
   * formula bar does; the cell editor keeps Excel's AutoComplete instead.
   */
  suggestions?: boolean;
}

/** The ARIA a text field gets while it controls the function list. */
const FIELD_ATTRIBUTES = [
  "role",
  "aria-autocomplete",
  "aria-expanded",
  "aria-controls",
  "aria-activedescendant",
  "aria-describedby",
  "aria-invalid",
] as const;

let help_serial = 0;

/** The pause after the last keystroke before the result preview calculates. */
const PREVIEW_DELAY_MS = 120;
/** Characters of a text result the preview shows before it shortens it. */
const PREVIEW_TEXT_CHARS = 80;
/** Significant digits of a number in the preview, as the grid shows them. */
const PREVIEW_DIGITS = 15;

function preview_value_text(value: FormulaPreviewValue): string {
  if (value === null) return "0";
  if (typeof value === "number") return String(Number(value.toPrecision(PREVIEW_DIGITS)));
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  if (typeof value === "object") return value.error;

  const shown =
    value.length > PREVIEW_TEXT_CHARS ? `${value.slice(0, PREVIEW_TEXT_CHARS)}…` : value;
  return `"${shown}"`;
}

/** The preview line for a result; empty when there is nothing to show. */
function preview_line(preview: FormulaPreview): string {
  switch (preview.status) {
    case "value":
      return `= ${preview_value_text(preview.value)}`;
    case "array":
      return `= ${preview_value_text(preview.first)} … (${preview.rows} × ${preview.cols} array)`;
    case "unavailable":
      switch (preview.reason) {
        case "unsafe-function":
          return "No preview: this formula calls a function that runs only in the cell.";
        case "cost-limit":
          return "No preview: this formula is too large to calculate while you type.";
        case "loading":
          return "No preview yet: the cells it reads are still loading.";
        case "syntax":
          return "";
      }
  }
}

/**
 * Whether the text at the caret is a name the user is still typing: the list
 * offers names for it, and it is not itself a defined name, table or value.
 * Such a formula has no preview, as in Excel: a function name without its
 * `(` would only show `#NAME?`.
 */
function unfinished_name(text: string, completion: FormulaCompletion | null): boolean {
  if (completion === null) return false;
  const typed = text.slice(completion.from, completion.to).toUpperCase();
  return !completion.matches.some(
    (item) => item.kind !== "function" && item.name.toUpperCase() === typed,
  );
}

/**
 * Errors to show now. An error that only says the formula is not finished
 * waits while the caret is at the end of the text, where the user is still
 * typing it.
 */
function shown_diagnostics(
  diagnostics: readonly FormulaDiagnostic[],
  cursor: number,
  length: number,
): FormulaDiagnostic[] {
  return diagnostics.filter((diagnostic) => !diagnostic.incomplete || cursor !== length);
}

function same_matches(
  left: readonly FormulaCompletionItem[],
  right: readonly FormulaCompletionItem[],
): boolean {
  return (
    left.length === right.length &&
    left.every((item, index) => item.kind === right[index]?.kind && item.name === right[index].name)
  );
}

/** A change that fixes a live error, offered under it in the guide. */
interface FormulaFix {
  /** The button's text, such as `Did you mean SUM?`. */
  readonly label: string;
  readonly from: number;
  readonly to: number;
  readonly insert: string;
}

/** Most edits between a typed name and a known name that a fix suggests. */
const MAX_FIX_EDITS = 2;

/**
 * Edits that turn `left` into `right`: a character added, removed or
 * changed, or two neighbours swapped. Stops counting past `limit`.
 */
function edit_distance(left: string, right: string, limit: number): number {
  if (Math.abs(left.length - right.length) > limit) return limit + 1;
  let before: number[] = [];
  let previous = Array.from({ length: right.length + 1 }, (_, index) => index);
  for (let row = 1; row <= left.length; row++) {
    const current = [row];
    let smallest = row;
    for (let col = 1; col <= right.length; col++) {
      const same = left[row - 1] === right[col - 1];
      let cost = Math.min(
        (previous[col] ?? 0) + 1,
        (current[col - 1] ?? 0) + 1,
        (previous[col - 1] ?? 0) + (same ? 0 : 1),
      );
      if (
        row > 1 &&
        col > 1 &&
        left[row - 1] === right[col - 2] &&
        left[row - 2] === right[col - 1]
      ) {
        cost = Math.min(cost, (before[col - 2] ?? 0) + 1);
      }
      current.push(cost);
      smallest = Math.min(smallest, cost);
    }
    if (smallest > limit) return limit + 1;
    before = previous;
    previous = current;
  }
  return previous[right.length] ?? limit + 1;
}

/** The name in `candidates` nearest to `typed`, ignoring case, within {@link MAX_FIX_EDITS}; null when none. */
function nearest_name(typed: string, candidates: Iterable<string>): string | null {
  const key = typed.toUpperCase();
  let nearest: string | null = null;
  let edits = MAX_FIX_EDITS + 1;
  for (const candidate of candidates) {
    const distance = edit_distance(key, candidate.toUpperCase(), edits - 1);
    if (distance < edits && distance > 0) {
      nearest = candidate;
      edits = distance;
    }
  }
  // A one-letter name is too short to guess from.
  return key.length > 1 ? nearest : null;
}

/**
 * Bare names that no defined name or table has but one comes within two
 * edits of, each a diagnostic with the fix that names the near one. A name
 * that ends the text is still being typed, so it waits like a missing `)`.
 * A formula with `LET` or `LAMBDA` names its own values, so it has none.
 */
function misspelled_names(
  text: string,
  analysis: FormulaAnalysis,
  names: FormulaNames,
): Map<FormulaDiagnostic, FormulaFix> {
  const fixes = new Map<FormulaDiagnostic, FormulaFix>();
  const known = [...names.names, ...names.tables.map((table) => table.name)];
  if (known.length === 0) return fixes;
  const keys = new Set(known.map((name) => name.toUpperCase()));
  for (const token of analysis.tokens) {
    if (token.kind !== "function") continue;
    const called = text.slice(token.from, token.to).toUpperCase();
    if (called === "LET" || called === "LAMBDA") return fixes;
  }
  for (const token of analysis.tokens) {
    const name = text.slice(token.from, token.to);
    if (token.kind !== "name" || keys.has(name.toUpperCase()) || text.charAt(token.to) === "[") {
      continue;
    }
    const near = nearest_name(name, known);
    if (near === null) continue;
    const diagnostic: FormulaDiagnostic = {
      from: token.from,
      to: token.to,
      message: `${name} is not a defined name. The cell shows #NAME?.`,
      incomplete: token.to === text.length,
    };
    fixes.set(diagnostic, { label: `Did you mean ${near}?`, ...token, insert: near });
  }
  return fixes;
}

/**
 * Columns that a table reference names exactly, but without the `'` that
 * Excel wants before some characters, so that it reads another column or
 * none. Each is a diagnostic with the fix that spells the column right.
 */
function unescaped_columns(
  text: string,
  analysis: FormulaAnalysis,
  names: FormulaNames,
): Map<FormulaDiagnostic, FormulaFix> {
  const fixes = new Map<FormulaDiagnostic, FormulaFix>();

  analysis.tokens.forEach((token, index) => {
    if (text.charAt(token.from) !== "[" || text.charAt(token.to - 1) !== "]") return;

    const before = analysis.tokens[index - 1];
    const table_name =
      before?.to === token.from ? text.slice(before.from, before.to) : names.cellTable;
    const table_key = table_name?.toUpperCase();
    const table = names.tables.find(({ name }) => name.toUpperCase() === table_key);

    const written = text.slice(token.from + 1, token.to - 1);
    const reads_row = written.startsWith("@");
    const column_key = (reads_row ? written.slice(1) : written).toUpperCase();
    const column = table?.columns.find((name) => name.toUpperCase() === column_key);
    // After `@`, a `:` joins two columns unless the name has its own brackets.
    const needs_escape = reads_row ? /['[\]#@:]/ : /['[\]#@]/;
    if (column === undefined || !needs_escape.test(column)) return;

    const spelled = tableColumnText(column);
    const insert = reads_row ? `[@[${spelled}]]` : `[${spelled}]`;
    const diagnostic: FormulaDiagnostic = {
      from: token.from,
      to: token.to,
      message: `Write the column ${column} as ${insert}.`,
      incomplete: false,
    };
    fixes.set(diagnostic, { label: `Write ${insert}`, from: token.from, to: token.to, insert });
  });

  return fixes;
}

/**
 * The fix of a syntax error or an unknown function: the missing `)` at the
 * end, as Enter adds them; a `)` that closes nothing removed; a function name
 * within two edits of a known one. Null when the error has no one clear fix.
 */
function syntax_fix(
  text: string,
  diagnostic: FormulaDiagnostic,
  functions: readonly FormulaFunctionMetadata[],
): FormulaFix | null {
  const { from, to } = diagnostic;
  if (diagnostic.incomplete) {
    const entry = formulaEntry(text);
    if (typeof entry !== "string" || entry === text) return null;
    const end = text.trimEnd().length;
    const insert = entry.slice(end);
    const label = insert.length === 1 ? "Add the missing )" : `Add the ${insert.length} missing )`;
    return { label, from: end, to: text.length, insert };
  }
  if (text.slice(from, to) === ")") {
    let open = 0;
    for (const token of formulaTokens(text.slice(0, from))) {
      if (token.kind === "lparen") open += 1;
      else if (token.kind === "rparen") open -= 1;
    }
    return open === 0 ? { label: "Remove the extra )", from, to, insert: "" } : null;
  }
  if (text.charAt(to) !== "(") return null;
  const near = nearest_name(
    text.slice(from, to),
    functions.map((fn) => fn.name),
  );
  return near === null ? null : { label: `Did you mean ${near}?`, from, to, insert: near };
}

/**
 * The defined names a formula on `sheet` sees, the workbook's tables, and
 * the table that holds `cell`, for the completion list.
 */
function formula_names(
  store: Store,
  sheet: SheetId,
  cell: Readonly<CellAddress> | null,
): FormulaNames {
  const workbook = store.getWorkbook();
  const names = new Set<string>();
  for (const defined of workbook.namedRanges ?? []) {
    if (defined.scope === undefined || defined.scope === sheet) names.add(defined.name);
  }
  const tables: FormulaTableNames[] = [];
  let cell_table: string | undefined;
  for (const entry of workbook.sheets) {
    for (const table of entry.tables ?? []) {
      tables.push({ name: table.name, columns: table.columns.map((column) => column.name) });
      const { range } = table;
      if (
        cell !== null &&
        range.sheet === cell.sheet &&
        cell.row >= range.start.row &&
        cell.row <= range.end.row &&
        cell.col >= range.start.col &&
        cell.col <= range.end.col
      ) {
        cell_table = table.name;
      }
    }
  }
  return {
    names: [...names],
    tables,
    ...(cell_table === undefined ? {} : { cellTable: cell_table }),
  };
}

/** `NAME(a, b, ...)` with the argument at `active` in bold. */
function signature_line(fn: FormulaFunctionMetadata, active: number | null): HTMLElement {
  const line = h("div", "sheetwrite-formula-signature", `${fn.name}(`);

  const current = active === null ? undefined : argumentOf(fn, active);
  fn.arguments.forEach((argument, index) => {
    if (index > 0) line.append(", ");
    const label = argumentLabel(argument);
    if (argument !== current) {
      line.append(label);
      return;
    }

    line.append(h("strong", null, label));
  });

  line.append(")");
  return line;
}

/** Fill alpha of the ranges a suggestion names: fainter than typed references until it is taken. */
const GHOST_FILL_ALPHA = "22";
/** A suggestion is announced to screen readers once it has held this long, not on every key. */
const ANNOUNCE_DELAY_MS = 400;

/** Rows the function list shows before it scrolls. A phone's rows have two lines. */
const LIST_ROWS = 8;
const PHONE_LIST_ROWS = 4;

/**
 * The lowest visible point of `layer`'s surroundings: above a phone's
 * keyboard, and inside every ancestor that clips it, as the grid does.
 */
function visible_bottom(layer: HTMLElement): number {
  const view = globalThis.visualViewport;
  let bottom = view ? view.offsetTop + view.height : document.documentElement.clientHeight;

  for (let parent = layer.parentElement; parent !== null; parent = parent.parentElement) {
    if (parent === document.body) break;
    if (getComputedStyle(parent).overflowY === "visible") continue;
    bottom = Math.min(bottom, parent.getBoundingClientRect().bottom);
  }

  return bottom;
}

/** Formula help bound to one editor field at a time. */
export class FormulaHelp {
  private readonly deps: AssistDeps;
  private readonly id: string;
  private field: FormulaEditorElement | null = null;
  private functions: readonly FormulaFunctionMetadata[] = [];
  /** The defined names and tables the list offers, read when the field is attached. */
  private names: FormulaNames = { names: [], tables: [] };

  private layer: HTMLDivElement | null = null;
  private guide: HTMLDivElement | null = null;
  private list: HTMLDivElement | null = null;
  /** The menu surface around the list: its inset stays put while the rows scroll. */
  private list_frame: HTMLDivElement | null = null;
  private preview: HTMLDivElement | null = null;
  private preview_timer: ReturnType<typeof setTimeout> | undefined;
  private mirror: TextMirror | null = null;
  /** The text the guide shows now, so an unchanged guide is not announced again. */
  private guide_text = "";
  /** The list's active entry when the ghost showed; null without a ghost. */
  private ghost_entry: number | null = null;

  private completion: FormulaCompletion | null = null;
  private active_index = 0;
  /** The text at which Escape closed the list; the list stays closed until the text changes. */
  private dismissed_text: string | null = null;
  /** The text at which every function is listed, until it changes or Escape closes the list. */
  private listing_text: string | null = null;
  /** The call at the caret and the errors shown, which the guide reads. */
  private call: FormulaCall | null = null;
  private diagnostics: readonly FormulaDiagnostic[] = [];
  /** Ghost text from the store's formula suggester, in fields that show suggestions. */
  private ghost: FormulaGhost | null = null;
  /** The analysis of the field's text at its last update, which the ghost's keys read. */
  private analysis: FormulaAnalysis | null = null;
  /** Tells screen readers about a suggestion once it has held for `ANNOUNCE_DELAY_MS`. */
  private ghost_status: HTMLDivElement | null = null;
  private announce_timer: ReturnType<typeof setTimeout> | undefined;
  private announced = "";
  /** The fix of the first error shown, which the guide offers and Tab applies. */
  private fix: FormulaFix | null = null;

  constructor(deps: AssistDeps) {
    help_serial += 1;
    this.deps = deps;
    this.id = `sheetwrite-formula-help-${help_serial}`;
  }

  get isOpen(): boolean {
    return this.completion !== null;
  }

  /** Bind to `field`, read the store's function list, and show help for its text. */
  attach(field: FormulaEditorElement, theme: Theme | null): void {
    this.detach();
    this.field = field;
    this.names = formula_names(this.deps.store, this.deps.sheet(), this.deps.cell());
    this.mount_layer(field, theme);
    if (this.deps.suggestions === true) {
      this.ghost = new FormulaGhost({
        store: this.deps.store,
        cell: this.deps.cell,
        functions: () => this.functions,
        refresh: () => this.update(),
      });
      const status = h("div", { class: "sheetwrite-formula-ghost-status", role: "status" });
      this.layer?.append(status);
      this.ghost_status = status;
    }
    field.setAttribute("aria-autocomplete", "list");
    if (field instanceof HTMLInputElement) {
      field.setAttribute("role", "combobox");
      field.setAttribute("aria-expanded", "false");
    }
    field.addEventListener("scroll", this.on_scroll);
    document.addEventListener("selectionchange", this.on_selection_change);
    globalThis.visualViewport?.addEventListener("resize", this.on_viewport_change);
    this.update();

    // Host functions can change between edits, so every edit reads the list.
    storeFunctions(this.deps.store).then(
      (functions) => {
        if (this.field !== field) return;
        this.functions = functions;
        this.update();
      },
      (error: unknown) => {
        // Help without names still shows references and syntax errors.
        console.warn("Sheetwrite: formula help could not read the function list", error);
      },
    );
  }

  /** Remove the help, the reference colours and the field's ARIA. */
  detach(): void {
    const field = this.field;
    if (field === null) return;

    this.cancel_preview();
    field.removeEventListener("scroll", this.on_scroll);
    document.removeEventListener("selectionchange", this.on_selection_change);
    globalThis.visualViewport?.removeEventListener("resize", this.on_viewport_change);
    for (const name of FIELD_ATTRIBUTES) field.removeAttribute(name);
    this.mirror?.remove();
    this.layer?.remove();
    this.deps.highlightCells(null);

    this.field = null;
    this.mirror = null;
    this.layer = null;
    this.guide = null;
    this.list = null;
    this.list_frame = null;
    this.preview = null;
    this.guide_text = "";
    this.completion = null;
    this.dismissed_text = null;
    this.listing_text = null;
    this.ghost?.close();
    clearTimeout(this.announce_timer);
    this.ghost_status = null;
    this.announced = "";
    this.ghost = null;
    this.analysis = null;
  }

  /** List every function at the caret, as if the start of its name were typed. */
  listFunctions(): void {
    this.dismissed_text = null;
    this.listing_text = this.field?.value ?? null;
    this.update();
  }

  /** Show help for the field's current text and caret. */
  update(): void {
    const field = this.field;
    if (field === null) return;

    const text = field.value;
    if (!text.startsWith("=")) {
      this.clear();
      return;
    }

    const cursor = field.selectionStart ?? text.length;
    const analysis = analyzeFormula(text, cursor, this.functions, this.names);
    this.analysis = analysis;
    const name_fixes = new Map([
      ...unescaped_columns(text, analysis, this.names),
      ...misspelled_names(text, analysis, this.names),
    ]);
    // At the same place, a name with a fix comes before the plain syntax error.
    const diagnostics = shown_diagnostics(
      [...name_fixes.keys(), ...analysis.diagnostics].sort((left, right) => left.from - right.from),
      cursor,
      text.length,
    );
    if (this.dismissed_text !== null && this.dismissed_text !== text) this.dismissed_text = null;
    if (this.listing_text !== text) this.listing_text = null;
    const collapsed = field.selectionStart === field.selectionEnd;
    const ghost = this.ghost?.update(text, collapsed ? cursor : -1, analysis) ?? null;

    this.announce(ghost?.text ?? "");
    const painted =
      ghost === null
        ? analysis
        : analyzeFormula(text + ghost.text, text.length, this.functions, this.names);
    this.paint_references(painted.references, text.length);
    this.paint_text(field, text, analysis.references, diagnostics, ghost?.text ?? "");
    const completion =
      analysis.completion ??
      (this.listing_text === null ? null : functionCompletion(this.functions, cursor));
    this.show_completion(this.dismissed_text === null ? completion : null);
    if (ghost !== null && ghost.listIndex !== null && this.completion !== null) {
      this.active_index = ghost.listIndex;
      this.render_active();
    }
    this.ghost_entry = ghost === null ? null : this.active_index;
    this.call = analysis.call;
    this.diagnostics = diagnostics;
    const first = diagnostics[0];
    this.fix =
      first === undefined
        ? null
        : (name_fixes.get(first) ?? syntax_fix(text, first, this.functions));
    this.show_guide();
    this.schedule_preview(
      text,
      analysis.diagnostics.length === 0 && !unfinished_name(text, analysis.completion),
    );
    field.setAttribute("aria-invalid", diagnostics.length > 0 ? "true" : "false");
    this.reposition();
  }

  /**
   * Keys that drive the open function list; while it is closed, the ghost's
   * keys, then Tab, which applies the fix the guide offers. A shown ghost
   * takes Tab first, as the user sees it, also while the list is open, until
   * the user moves to another entry. Returns true only when help used the
   * key, so the editor's own Enter, Tab and Escape still work.
   */
  handleKeyDown(event: KeyboardEvent): boolean {
    if (this.completion === null) {
      if (this.ghost_key(event)) return true;
      const fix = this.fix;
      if (event.key !== "Tab" || event.shiftKey || fix === null) return false;
      event.preventDefault();
      this.apply_fix(fix);
      return true;
    }

    switch (event.key) {
      case "ArrowDown":
      case "ArrowUp":
        event.preventDefault();
        this.move(event.key);
        return true;
      case "Tab":
        // A ghost takes Tab until the user moves in the list: the list's entry is theirs then.
        if (this.ghost_entry === this.active_index && this.ghost_key(event)) return true;
        event.preventDefault();
        this.accept();
        return true;
      case "Enter":
        event.preventDefault();
        this.accept();
        return true;
      case "Escape":
        event.preventDefault();
        if (this.field !== null) this.ghost?.dismiss(this.field.value);
        this.dismissed_text = this.field?.value ?? null;
        this.update();
        return true;
      default:
        return false;
    }
  }

  /** The ghost's keys, while the caret is at the end of the text. */
  private ghost_key(event: KeyboardEvent): boolean {
    const field = this.field;
    const analysis = this.analysis;
    if (this.ghost === null || field === null || analysis === null) return false;

    const text = field.value;
    if (field.selectionStart !== text.length || field.selectionEnd !== text.length) return false;
    const next = this.ghost.keyDown(event, text, analysis);
    if (next === null) return false;

    event.preventDefault();
    if (next === text) {
      this.update();
      return true;
    }
    field.value = next;
    field.setSelectionRange(next.length, next.length);
    // The editor and the formula bar react to input: drafts, sizing, help.
    field.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  }

  /** Announce `ghost` once it has held for a moment; a cleared ghost clears the status at once. */
  private announce(ghost: string): void {
    clearTimeout(this.announce_timer);
    const status = this.ghost_status;
    if (status === null || ghost === this.announced) return;
    if (ghost === "") {
      this.announced = "";
      status.textContent = "";
      return;
    }
    this.announce_timer = setTimeout(() => {
      this.announced = ghost;
      status.textContent = `Suggestion: ${ghost}. Tab to accept.`;
    }, ANNOUNCE_DELAY_MS);
  }

  /** Follow the field after it moves (scroll, resize). */
  reposition(): void {
    const field = this.field;
    const layer = this.layer;
    if (field === null || layer === null) return;

    // Under the whole formula bar, whose buttons take a phone's row half.
    const surface = field.closest<HTMLElement>(`[${EDIT_SURFACE_ATTRIBUTE}]`) ?? field;
    const box = boxIn(surface, layerParent(field));
    layer.style.left = `${box.left}px`;
    layer.style.top = `${box.top + box.height}px`;
    layer.style.minWidth = `min(${box.width}px, var(--sheetwrite-width-md))`;
    this.mirror?.sync();
    this.fit_list();
  }

  /** Make the list as tall as the whole rows that fit, so no row is cut. */
  private fit_list(): void {
    const { layer, list, list_frame: frame } = this;
    const row = list?.firstElementChild;
    if (layer === null || list === null || frame === null || !row) return;

    const row_height = row.getBoundingClientRect().height;
    if (row_height === 0) return;

    const inset = frame.getBoundingClientRect().bottom - list.getBoundingClientRect().bottom;
    const top = list.getBoundingClientRect().top;
    const room = visible_bottom(layer) - top - inset - POPUP_VIEWPORT_MARGIN;
    const most = fillsScreen() ? PHONE_LIST_ROWS : LIST_ROWS;
    const rows = Math.max(1, Math.min(most, Math.floor(room / row_height)));
    list.style.maxHeight = `${rows * row_height}px`;
  }

  /** The window or a phone's keyboard changed the room under the field. */
  private readonly on_viewport_change = (): void => {
    this.reposition();
    this.render_active();
  };

  private readonly on_scroll = (): void => {
    this.mirror?.sync();
  };

  private readonly on_selection_change = (): void => {
    if (this.field !== null && document.activeElement === this.field) this.update();
  };

  /** The layer under the field that holds the guide and the function list. */
  private mount_layer(field: FormulaEditorElement, theme: Theme | null): void {
    const layer = h("div", "sheetwrite-formula-help sheetwrite-scope");
    // The layer may sit outside the grid, where the grid's seeded colours do not reach.
    if (theme !== null) seedWidgetTheme(layer, theme);

    // The guide is a live region from the start, so its first text is announced.
    const guide = h("div", {
      class: "sheetwrite-popover sheetwrite-formula-guide",
      id: `${this.id}-guide`,
      role: "status",
    });
    // The preview is not a live region: it changes on every keystroke.
    const preview = h("div", {
      class: "sheetwrite-popover sheetwrite-formula-preview",
      id: `${this.id}-preview`,
    });
    layer.append(guide, preview);
    field.setAttribute("aria-describedby", `${guide.id} ${preview.id}`);

    layerParent(field).appendChild(layer);
    checkStylePart(layer, "formula-help", "Formula help");
    this.layer = layer;
    this.guide = guide;
    this.preview = preview;
  }

  /**
   * Calculates the result preview once typing pauses. A formula with a
   * problem has no preview; its error is in the guide instead.
   */
  private schedule_preview(text: string, complete: boolean): void {
    this.cancel_preview();
    if (!complete) {
      this.show_preview("");
      return;
    }

    this.preview_timer = setTimeout(() => {
      this.preview_timer = undefined;
      const engine = storeEngine(this.deps.store);
      const cell = this.deps.cell();
      if (this.field?.value !== text || engine === null || cell === null) return;
      // The host may have disposed the store, or deleted the cell's sheet,
      // while typing paused: a cell that is gone has no result to show.
      if (engine.isDisposed || !this.has_sheet(cell.sheet)) {
        this.show_preview("");
        return;
      }

      this.show_preview(preview_line(engine.previewFormula(cell, text)));
    }, PREVIEW_DELAY_MS);
  }

  private has_sheet(sheet: SheetId): boolean {
    return this.deps.store.getWorkbook().sheets.some((candidate) => candidate.id === sheet);
  }

  private cancel_preview(): void {
    if (this.preview_timer === undefined) return;

    clearTimeout(this.preview_timer);
    this.preview_timer = undefined;
  }

  private show_preview(line: string): void {
    if (this.preview !== null && this.preview.textContent !== line) this.preview.textContent = line;
  }

  private clear(): void {
    this.deps.highlightCells(null);
    this.ghost?.hide();
    this.announce("");
    this.mirror?.remove();
    this.mirror = null;
    this.cancel_preview();
    this.show_preview("");
    this.show_completion(null);
    this.call = null;
    this.diagnostics = [];
    this.show_guide();
    this.field?.removeAttribute("aria-invalid");
  }

  /**
   * Fill each referenced range on the grid with its reference's colour; the
   * ranges a suggestion names, from `suggested_from` on, more faintly.
   */
  private paint_references(references: readonly FormulaReference[], suggested_from: number): void {
    const ranges: HighlightRange[] = [];
    for (const reference of references) {
      const sheet =
        reference.sheet === null ? this.deps.sheet() : this.sheet_named(reference.sheet);
      if (sheet === null) continue;

      const alpha = reference.from >= suggested_from ? GHOST_FILL_ALPHA : RANGE_FILL_ALPHA;
      const color = `${referenceColor(reference)}${alpha}`;
      ranges.push({ sheet, start: reference.start, end: reference.end, color });
    }

    this.deps.highlightCells(ranges.length > 0 ? ranges : null);
  }

  private sheet_named(name: string): SheetId | null {
    const key = sheetNameKey(name);
    const sheet = this.deps.store
      .getWorkbook()
      .sheets.find((entry) => sheetNameKey(entry.name) === key);
    return sheet?.id ?? null;
  }

  private paint_text(
    field: FormulaEditorElement,
    text: string,
    references: readonly FormulaReference[],
    diagnostics: readonly FormulaDiagnostic[],
    ghost: string,
  ): void {
    const marks: MirrorMark[] = [
      ...references.map((reference) => ({ ...reference, color: referenceColor(reference) })),
      ...diagnostics.map((diagnostic) => ({ ...diagnostic, error: true })),
    ];
    this.mirror ??= new TextMirror(field);
    this.mirror.render(text, marks, ghost);
  }

  private show_completion(completion: FormulaCompletion | null): void {
    const previous = this.completion;
    this.completion = completion;
    if (completion === null) {
      this.list_frame?.remove();
      this.list_frame = null;
      this.list = null;
      this.field?.removeAttribute("aria-controls");
      this.field?.removeAttribute("aria-activedescendant");
      if (this.field instanceof HTMLInputElement) this.field.setAttribute("aria-expanded", "false");
      return;
    }

    const unchanged = previous !== null && same_matches(previous.matches, completion.matches);
    if (unchanged && this.list !== null) return;

    this.active_index = 0;
    this.render_list(completion.matches);
  }

  private render_list(matches: readonly FormulaCompletionItem[]): void {
    const field = this.field;
    if (field === null || this.layer === null) return;

    const list =
      this.list ??
      h("div", {
        class: "sheetwrite-assist",
        id: `${this.id}-list`,
        role: "listbox",
        "aria-label": "Formula AutoComplete",
      });
    list.replaceChildren(
      ...matches.map((item, index) => {
        // Excel writes an argument's value and its meaning on one line: `FALSE - Exact match`.
        // A phone shows a function's description as the row's second line
        // (formula-help.css), so the label alone names the option.
        const label = item.kind === "choice" ? `${item.name} - ${item.description}` : item.name;
        const option = h(
          "div",
          {
            class: "sheetwrite-row",
            id: `${this.id}-option-${index}`,
            role: "option",
            "data-kind": item.kind,
            title: item.description,
            "aria-label": label,
          },
          label,
        );

        // mousedown, not click, so the pick lands before the field blurs.
        option.addEventListener("mousedown", (event) => {
          event.preventDefault();
          this.active_index = index;
          this.accept();
        });
        return option;
      }),
    );
    if (this.list === null) {
      this.list_frame = h("div", { class: "sheetwrite-menu", "data-density": "compact" }, list);
      this.layer.append(this.list_frame);
    }
    this.list = list;

    field.setAttribute("aria-controls", list.id);
    if (field instanceof HTMLInputElement) field.setAttribute("aria-expanded", "true");
    this.render_active();
  }

  private move(key: string): void {
    const next = listStep(key, this.active_index, this.completion?.matches.length ?? 0, {
      wrap: true,
    });
    if (next === null) return;

    this.active_index = next;
    this.render_active();
    this.show_guide();
  }

  private render_active(): void {
    const list = this.list;
    if (list === null) return;

    for (const [index, option] of [...list.children].entries()) {
      option.setAttribute("aria-selected", index === this.active_index ? "true" : "false");
    }

    const active = list.children[this.active_index];
    if (active instanceof HTMLElement) {
      this.field?.setAttribute("aria-activedescendant", active.id);
      if (typeof active.scrollIntoView === "function") active.scrollIntoView({ block: "nearest" });
    }
  }

  /** Replace the text at the caret with the active item; a function opens its call. */
  private accept(): void {
    const field = this.field;
    const completion = this.completion;
    const item = completion?.matches[this.active_index];
    if (field === null || completion === null || item === undefined) return;

    const text = field.value;
    // A function before an existing `(` keeps it; the caret goes after it either way.
    const opened = item.kind === "function" && text.charAt(completion.to) === "(";
    const insert = opened ? item.name : item.insert;
    const caret = completion.from + insert.length + (opened ? 1 : 0);
    field.value = `${text.slice(0, completion.from)}${insert}${text.slice(completion.to)}`;
    field.setSelectionRange(caret, caret);
    field.focus();

    // The editor and the formula bar react to input: drafts, point mode, help.
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }

  /** Make the change `fix` names; the caret goes after the changed text. */
  private apply_fix(fix: FormulaFix): void {
    const field = this.field;
    if (field === null) return;

    const text = field.value;
    const caret = fix.from + fix.insert.length;
    field.value = `${text.slice(0, fix.from)}${fix.insert}${text.slice(fix.to)}`;
    field.setSelectionRange(caret, caret);
    // A fixed function name ends at the caret; listing functions for it would
    // take the next Enter or Tab, which should commit as without a fix.
    this.dismissed_text = field.value;
    field.focus();
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }

  /**
   * The guide shows the active function in the open list, else the call at
   * the caret with its current argument in bold, then the first error and
   * the button that fixes it. On a phone the list's own rows describe their
   * functions, so the guide does not say it again.
   */
  private show_guide(): void {
    const guide = this.guide;
    if (guide === null) return;

    const call = this.call;
    const listed = this.completion?.matches[this.active_index]?.function;
    const is_in_row = listed !== undefined && fillsScreen();
    const fn = is_in_row ? undefined : (listed ?? call?.function);
    const active = listed === undefined ? (call?.argumentIndex ?? null) : null;
    const error = this.diagnostics[0]?.message;
    const fix = this.fix;

    const lines: HTMLElement[] = [];
    if (fn !== undefined) {
      lines.push(signature_line(fn, active));
      lines.push(h("div", "sheetwrite-formula-description", fn.description));
    }
    if (error !== undefined) lines.push(h("div", "sheetwrite-formula-error", error));
    if (fix !== null) {
      const button = h(
        "button",
        {
          type: "button",
          class: "sheetwrite-button sheetwrite-formula-fix",
          "data-density": "compact",
          title: "Tab",
        },
        fix.label,
      );
      // mousedown, not click, so the fix lands before the field blurs.
      button.addEventListener("mousedown", (event) => {
        event.preventDefault();
        this.apply_fix(fix);
      });
      lines.push(button);
    }

    const key = `${fn === undefined ? "" : signature(fn)}|${active ?? ""}|${error ?? ""}|${fix === null ? "" : `${fix.label}@${fix.from}`}`;
    if (key === this.guide_text) return;

    this.guide_text = key;
    guide.replaceChildren(...lines);
  }
}
