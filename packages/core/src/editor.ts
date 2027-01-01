import { cellPadding } from "./canvas-paint.js";
import type { DateEntry } from "./date-entry.js";
import { datePickerModule } from "./date-picker-module.js";
import type { DatePicker } from "./date-picker.js";
import { h } from "./dom.js";
import {
  EDIT_SURFACE_ATTRIBUTE,
  editorLineCount as lineCount,
  insertEditorLineBreak,
  MAX_VISIBLE_EDITOR_LINES,
} from "./editor-textarea.js";
import { FormulaAssist } from "./formula-assist.js";
import type { AssistDeps } from "./formula-help.js";
import { toggleReferenceAnchors } from "./formula-references.js";
import { type FormulaDiagnostic, formulaEntry } from "./formula-syntax.js";
import type { FormulaFunctionMetadata } from "./functions/types.js";
import { paintedLines } from "./text-lines.js";
import type { CellMode } from "./types/grid.js";
import type { PaintedAlign, PaintedVerticalAlign } from "./types/painted-style.js";
import type { Theme } from "./types/render.js";

export type { AssistDeps };

/** Room the caret takes past a line's last glyph, in CSS pixels. */
const CARET_WIDTH = 2;
/** The editor's border, which lies inside the cell (grid.css). */
const EDITOR_BORDER = 2;

/**
 * Where the active cell goes after a commit. Enter (`down`, `up`) and Tab
 * (`right`, `left`) move within a selection of several cells; an arrow key
 * (`arrow-*`) leaves it; `stay` is Ctrl+Enter, which also fills the selection.
 */
export type EditNavigate =
  | "down"
  | "up"
  | "right"
  | "left"
  | "arrow-down"
  | "arrow-up"
  | "arrow-right"
  | "arrow-left"
  | "stay"
  | "none";

/** Row step, column step and commit direction of each arrow key. */
const ARROW_STEPS: Readonly<Record<string, readonly [number, number, EditNavigate]>> = {
  ArrowDown: [1, 0, "arrow-down"],
  ArrowUp: [-1, 0, "arrow-up"],
  ArrowRight: [0, 1, "arrow-right"],
  ArrowLeft: [0, -1, "arrow-left"],
};

/** Text before the caret after which an arrow key points at a cell, as in Excel. */
const POINTABLE = /[=(,;+\-*/^&<>:]$/;

/** Excel's AutoComplete for one edit (`autocomplete.ts`), with its list of matching entries. */
export interface EditCompletion {
  /**
   * After each change to the text, list the entries that begin it. When
   * `typed` (a typed character, the key that opened the editor, or an IME
   * composition that ended), also complete the text in place with the added
   * text selected. Returns the entry the text then shows, or null.
   */
  complete(field: HTMLTextAreaElement, typed: boolean): string | null;
  /**
   * A key pressed in the editor; true when the list used it. Enter and Tab
   * in the list put its entry in the field and return false, so the editor
   * commits the entry as usual.
   */
  keyDown(event: KeyboardEvent, field: HTMLTextAreaElement): boolean;
  /** Follow the field after it moves. */
  reposition(field: HTMLTextAreaElement): void;
  /** Remove the list: the edit ended. */
  close(): void;
}

export interface EditRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * How the edited cell looks, which the editor keeps while it is open, as
 * Excel's in-cell editor does: the text's alignment, its CSS font and
 * colour, and its underline or strikethrough.
 */
export interface EditorLook {
  readonly align: PaintedAlign;
  readonly font: string;
  readonly color: string;
  readonly decoration: string;
  readonly verticalAlign: PaintedVerticalAlign;
  readonly zoom: number;
}

/**
 * The CSS `text-align` the editor shows each cell alignment with: Fill and
 * Center Across Selection edit as the text they repeat or center does.
 */
const EDITOR_TEXT_ALIGN: Readonly<Record<PaintedAlign, string>> = {
  left: "left",
  center: "center",
  right: "right",
  fill: "left",
  justify: "justify",
  centerAcrossSelection: "center",
  distributed: "center",
};

/**
 * Put on the declarations of `look` that differ from what `.sheetwrite-editor`
 * (grid.css) already gives the editor: the theme's font and colour, left
 * alignment, no decoration and the cell padding at zoom 1.
 */
function write_look(style: CSSStyleDeclaration, look: EditorLook, theme: Theme): void {
  if (look.font !== theme.font) style.font = look.font;
  if (look.color !== theme.fg) style.color = look.color;
  if (look.align !== "left") style.textAlign = EDITOR_TEXT_ALIGN[look.align];
  if (look.decoration !== "none") style.textDecoration = look.decoration;
  if (look.zoom !== 1) style.setProperty("--sheetwrite-cell-pad", `${cellPadding(look.zoom)}px`);
}

export interface BeginEditOptions {
  row: number;
  col: number;
  initial: string;
  /** Select the whole text when the editor opens; otherwise the caret goes to the end. */
  selectAll: boolean;
  /**
   * Excel's Enter mode: typing opened the editor, so arrow keys commit and
   * move, or point at cells in a formula. False is Edit mode (F2, double-click),
   * where arrows move the caret. F2 switches between the two.
   */
  entering: boolean;
  /** The cell has a percent format, so a new entry gets its sign with the first digit. */
  percent: boolean;
  rect: EditRect;
  /** Accessible name derived from the semantic or positional column header. */
  label: string;
  theme: Theme;
  /** The cell's look; without it the editor shows the theme's font, left-aligned. */
  look?: EditorLook;
  /**
   * Focus the editor. False opens it as the cell's view of a draft that
   * another edit surface, such as a formula bar, is typing; it takes focus
   * only when the user moves into it.
   */
  focus: boolean;
  /** False while nothing can be stored; the editor then stays open with its text. */
  canCommit?: () => boolean;
  onCommit: (value: string, navigate: EditNavigate) => void;
  onCancel: () => void;
  /** Every change the user makes to the text: typing, paste, IME, undo, a picked reference. */
  onText: (value: string) => void;
  /** Runs a host command bound to this key combination; true when one ran. */
  onShortcut?: (event: KeyboardEvent) => boolean;
  /** An arrow key in Enter mode points from the last pointed cell by (`dRow`, `dCol`); Shift extends. */
  onPoint?: (dRow: number, dCol: number, extend: boolean) => void;
  /**
   * Excel's AutoComplete, asked after each change to the text, and given the
   * keys first.
   */
  complete?: EditCompletion;
  /** The editor's cell mode changed: Enter, Edit, or Point after a picked reference. */
  onMode?: (mode: EditorMode) => void;
  /**
   * Excel refuses to store a formula that does not parse, calls a function
   * with the wrong number of arguments, or gives a value where a reference
   * must be: show `message`, which explains the problem, and resolve once
   * the user has closed it. The edit stays open meanwhile.
   */
  onRefuse?: (message: string) => Promise<void>;
  /**
   * The functions formulas can call, by upper-case name, for the argument
   * counts Enter checks; empty until the list has loaded.
   */
  functions?: () => ReadonlyMap<string, FormulaFunctionMetadata>;
  /**
   * A date or time cell's picker (`date-picker.ts`), which opens under the
   * editor in Edit mode (F2, double-click, a tap) and on Alt+Down. Typed
   * entry shows none until Alt+Down, so typing down a column stays plain.
   */
  date?: DateEntry;
  /** The sheet is right-to-left: the row headers are on the right, and the picker aligns to the cell's right. */
  rightToLeft?: boolean;
}

/** Where the editor sits: its cell's box, widened when its text needs more room. */
interface EditorSpan {
  readonly x: number;
  readonly w: number;
}

/** What the textarea's last sizing depended on; equal inputs give the same height. */
interface EditorSizing {
  readonly width: string;
  readonly minimumHeight: number;
  /** Explicit lines of the text when it was sized. */
  readonly lines: number;
}

/** The cell modes of an open text editor. */
export type EditorMode = Exclude<CellMode, "ready">;

/** Whether focus moving to `target` keeps the edit open in another surface. */
function is_edit_surface(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(`[${EDIT_SURFACE_ATTRIBUTE}]`) !== null;
}

/** A text whose first digit has nothing before it but a sign. */
const STARTS_WITH_DIGIT = /^[-+]?\d/;

/** Whether `event` typed text, not deleted, pasted or composed it. */
function typed_text(event: Event): boolean {
  return event instanceof InputEvent && !event.isComposing && event.inputType === "insertText";
}

/**
 * Owns Layer 3: a single real `<textarea>` mounted over the active cell only
 * while editing, never recycled — so IME composition and focus survive scroll.
 */
export class EditController {
  private readonly host: HTMLElement;
  /** Takes the focus when an edit that holds it closes; without one it leaves for the page. */
  private readonly focus_home: HTMLElement | null;
  private textarea: HTMLTextAreaElement | null = null;
  private opts: BeginEditOptions | null = null;
  private composing = false;
  private tearing_down = false;
  private ref_start = -1;
  private ref_end = -1;
  /** Text a reference picked at `caret` needs in front of it, such as the comma before its argument. */
  private before_reference: { readonly text: string; readonly caret: number } | null = null;
  private readonly assist: FormulaAssist | null;
  private assist_attached = false;
  /** Height of a line in pixels, and the space over the first one. */
  private line_height = 0;
  private padding_top = 0;
  private sizing: EditorSizing | null = null;
  /** Excel's Enter mode; see {@link BeginEditOptions.entering}. */
  private entering = false;
  /**
   * The entry AutoComplete shows, while the text still reads as it; a commit
   * then stores the entry's own letter case, as Excel does.
   */
  private completion: string | null = null;
  /** Excel's `%` of a new entry in a percent cell, which the first digit brings. */
  private percent_sign: "none" | "waiting" | "added" = "none";
  /** The mode `onMode` last reported. */
  private reported_mode: EditorMode | null = null;
  /** A refused formula's message is open: commits and blur wait for it. */
  private refusing = false;
  /** Measures the edited line's width without laying the page out; see {@link reveal_line_end}. */
  private measure_context: CanvasRenderingContext2D | null | undefined;
  /** The edited cell's box, which {@link position} last gave. */
  private cell_rect: EditRect | null = null;
  /** The editor's left edge and width as last written. */
  private span: EditorSpan | null = null;
  /** The viewport's room for a widened editor, read once per position; see {@link fit}. */
  private room: { readonly low: number; readonly high: number } | null = null;
  /** The date picker, made when a date cell's edit first shows it. */
  private picker: DatePicker | null = null;
  /** A touch screen's date edit: the keyboard stays down until the picker's Type. */
  private touch_date = false;
  /** The editor's focus is moved on purpose: the blur that causes ends no edit. */
  private refocusing = false;

  constructor(host: HTMLElement, assist?: AssistDeps, focusHome?: HTMLElement) {
    this.host = host;
    this.assist = assist ? new FormulaAssist(assist) : null;
    this.focus_home = focusHome ?? null;
  }

  get isEditing(): boolean {
    return this.textarea !== null;
  }

  /** Whether the user is typing in this editor, not in another edit surface. */
  get isFocused(): boolean {
    return this.textarea !== null && document.activeElement === this.textarea;
  }

  /**
   * Excel's cell mode: Point while a picked reference stays replaceable,
   * else Enter or Edit.
   */
  get mode(): EditorMode {
    if (this.ref_start >= 0) return "point";
    return this.entering ? "enter" : "edit";
  }

  private report_mode(): void {
    const mode = this.mode;
    if (this.textarea === null || mode === this.reported_mode) return;
    this.reported_mode = mode;
    this.opts?.onMode?.(mode);
  }

  begin(opts: BeginEditOptions): void {
    this.teardown();

    const ta = h("textarea", {
      class: "sheetwrite-editor",
      value: opts.initial,
      spellcheck: false,
      wrap: "off",
      "aria-multiline": "true",
      "aria-label": opts.label,
    });
    // Cosmetics live in styles.css (`.sheetwrite-editor`). The effective theme
    // (which may come from the `theme` option, not host CSS) is bridged as
    // inline CSS VARIABLES: the stylesheet rule resolves them, and host CSS can
    // still override the rule without `!important`.
    ta.style.setProperty("--sheetwrite-selection-border", opts.theme.selectionBorder);
    ta.style.setProperty("--sheetwrite-font", opts.theme.font);
    ta.style.setProperty("--sheetwrite-fg", opts.theme.fg);
    ta.style.setProperty("--sheetwrite-bg", opts.theme.bg);
    // The cell's own formatting is content, not theme: it goes on inline, as
    // the canvas paints it, so the text does not jump when the edit starts or
    // ends. Only what differs from the stylesheet goes on: inline declarations
    // make the style recalculation that focusing the editor forces slower.
    if (opts.look !== undefined) write_look(ta.style, opts.look, opts.theme);

    this.host.appendChild(ta);
    this.textarea = ta;
    this.opts = opts;
    this.entering = opts.entering;
    this.position(opts.rect);

    ta.addEventListener("compositionstart", this.on_composition_start);
    ta.addEventListener("compositionend", this.on_composition_end);
    ta.addEventListener("keydown", this.on_key_down);
    ta.addEventListener("focus", this.on_focus);
    ta.addEventListener("blur", this.on_blur);
    ta.addEventListener("input", this.on_input);

    // The grid scrolls its cells itself; the browser would scroll its box.
    if (opts.focus) ta.focus({ preventScroll: true });
    if (opts.selectAll) {
      ta.select();
    } else {
      const end = ta.value.length;
      ta.setSelectionRange(end, end);
      this.reveal_line_end(ta, opts);
    }
    // Typing over a cell starts a new entry, F2 and Backspace don't. A phone has no key
    // to type over a cell, so there a tap that opens an empty one counts.
    const is_new = (): boolean =>
      opts.entering
        ? opts.initial.length === 1
        : opts.initial === "" && matchMedia("(pointer: coarse)").matches;
    this.percent_sign = opts.percent && opts.focus && is_new() ? "waiting" : "none";
    // The key that opened the editor is the first typed character.
    this.write_percent_sign(ta);
    if (opts.focus && opts.entering) this.auto_complete(ta);
    if (opts.focus) this.attach_assist();
    this.report_mode();
    if (opts.date !== undefined && opts.focus && !opts.entering) {
      // A phone keeps its keyboard down for the picker; its Type brings it up.
      this.touch_date = matchMedia("(pointer: coarse)").matches;
      if (this.touch_date) ta.inputMode = "none";
      this.open_picker(false);
    }
  }

  /** Show the date picker under the editor, with the focus in it when `focus`. */
  private open_picker(focus: boolean): void {
    const ta = this.textarea;
    const opts = this.opts;
    const entry = opts?.date;
    if (ta === null || opts === null || entry === undefined) return;
    if (this.picker?.isOpen) {
      if (focus) this.picker.focus();
      return;
    }
    datePickerModule.load().then(
      (module) => {
        if (this.textarea !== ta) return;
        const picker = (this.picker ??= new module.DatePicker(this.host));
        picker.open({
          entry,
          text: ta.value,
          rect: this.editor_box(ta),
          focus,
          touch: this.touch_date,
          rightToLeft: opts.rightToLeft === true,
          onPick: this.on_pick,
          onCommit: (navigate) => this.commit(navigate),
          onCancel: () => this.cancel(),
          onReturn: this.on_picker_return,
          onLeave: this.on_picker_leave,
        });
      },
      (error: unknown) => {
        // Without its picker, a phone's date edit needs the keyboard back.
        if (this.textarea === ta) ta.inputMode = "text";
        reportError(error);
      },
    );
  }

  /** The editor's box, which the picker opens under. */
  private editor_box(ta: HTMLTextAreaElement): EditRect {
    const rect = this.cell_rect ?? this.opts?.rect;
    const span = this.span;
    return {
      x: span?.x ?? rect?.x ?? 0,
      y: rect?.y ?? 0,
      w: span?.w ?? rect?.w ?? 0,
      h: Number.parseFloat(ta.style.height) || (rect?.h ?? 0),
    };
  }

  /** A day or time chosen in the picker: the editor shows its text, as if typed. */
  private readonly on_pick = (text: string): void => {
    const ta = this.textarea;
    if (ta === null) return;
    ta.value = text;
    ta.setSelectionRange(text.length, text.length);
    this.ref_start = -1;
    this.completion = null;
    this.resize();
    this.opts?.onText(text);
    this.report_mode();
  };

  /**
   * Back from the picker to the text; Type on a touch screen also brings the
   * keyboard up, and closes a bottom sheet, which would cover the editor.
   */
  private readonly on_picker_return = (type: boolean): void => {
    const ta = this.textarea;
    if (ta === null) return;
    if (type && this.picker?.isSheet) this.picker.close();
    if (type && ta.inputMode === "none") {
      ta.inputMode = "text";
      // A field the keyboard was down for shows it only when it is focused again.
      this.refocusing = true;
      ta.blur();
      this.refocusing = false;
    }
    ta.focus({ preventScroll: true });
  };

  /** The focus left the picker: the edit stays open in the editor or another edit surface, else commits. */
  private readonly on_picker_leave = (next: EventTarget | null): void => {
    if (next === this.textarea || is_edit_surface(next)) return;
    this.commit("none");
  };

  /**
   * Scroll the editor so the caret at the end of a last line wider than the
   * editor shows. Chromium scrolls to the caret when the selection is set;
   * Firefox and WebKit do not. Focusing the editor laid it out, so a focused
   * single line reads its own box at no cost. Otherwise the last line is
   * measured on a canvas, so a line that fits reads no layout; only a wider
   * one costs the layout that setting the scroll needs.
   */
  private reveal_line_end(ta: HTMLTextAreaElement, opts: BeginEditOptions): void {
    const line_start = ta.value.lastIndexOf("\n") + 1;
    const line = ta.value.slice(line_start);
    if (line === "") return;
    if (line_start === 0 && this.isFocused) {
      if (ta.scrollWidth > ta.clientWidth) ta.scrollLeft = ta.scrollWidth;
      return;
    }
    this.measure_context ??= h("canvas").getContext("2d");
    const context = this.measure_context;
    if (context === null) return;
    context.font = opts.look?.font ?? opts.theme.font;
    // The text box: the cell less the editor's padding and border on each side (grid.css).
    const room = (this.span?.w ?? opts.rect.w) - 2 * cellPadding(opts.look?.zoom ?? 1);
    const overflow = context.measureText(line).width + CARET_WIDTH - room;
    if (overflow > 0) ta.scrollLeft = overflow;
  }

  /**
   * Show `value`, typed in another edit surface or written by Insert Function,
   * with that surface's caret. `beforeReference` as in `EditDraftChannel`.
   */
  setText(value: string, selectionStart: number, selectionEnd: number, beforeReference = ""): void {
    const ta = this.textarea;
    if (!ta) return;
    // The other surface moved its caret, so the next pick goes there.
    this.ref_start = -1;
    if (ta.value !== value) {
      ta.value = value;
      this.completion = null;
      // Mirrored text resizes only when it gains or loses a line or outgrows
      // its box, so typing in the other surface lays this one out rarely.
      this.resize();
      this.picker?.sync(value);
    }
    ta.setSelectionRange(selectionStart, selectionEnd);
    this.before_reference =
      beforeReference === "" ? null : { text: beforeReference, caret: selectionStart };
    this.report_mode();
  }

  /** Follow the cell. A move that keeps the cell's size only writes the position. */
  position(rect: EditRect): void {
    const ta = this.textarea;
    if (!ta) return;
    this.cell_rect = rect;
    this.room = null;
    ta.style.top = `${rect.y}px`;
    this.place(ta, rect, true);
    this.assist?.reposition();
    this.opts?.complete?.reposition(ta);
  }

  /**
   * Lay the editor over its cell, widened over its neighbours while its
   * text is wider than the cell, as Excel's editor grows; nothing is laid
   * out unless its width or lines changed. `moved`: the cell moved, so the
   * left edge is written even when the span is the same.
   */
  private place(ta: HTMLTextAreaElement, rect: EditRect, moved: boolean): void {
    const span = this.fit(ta, rect);
    if (moved || span.x !== this.span?.x) ta.style.left = `${span.x}px`;
    const width = `${span.w}px`;
    const sizing = this.sizing;
    if (
      sizing === null ||
      sizing.width !== width ||
      sizing.minimumHeight !== rect.h ||
      sizing.lines !== lineCount(ta.value)
    ) {
      ta.style.width = width;
      const {
        font,
        verticalAlign: vertical_align,
        zoom,
      } = this.opts?.look ?? {
        font: this.opts?.theme.font ?? "",
        verticalAlign: "bottom",
        zoom: 1,
      };
      const lines = Math.min(MAX_VISIBLE_EDITOR_LINES, lineCount(ta.value));
      const painted = paintedLines(font, vertical_align, rect.h, lines, zoom);
      const padding_top = Math.max(0, painted.top - EDITOR_BORDER);
      if (painted.lineHeight !== this.line_height || padding_top !== this.padding_top) {
        ta.style.lineHeight = `${painted.lineHeight}px`;
        ta.style.paddingTop = `${padding_top}px`;
        this.line_height = painted.lineHeight;
        this.padding_top = padding_top;
      }
      this.size(rect.h);
    }
    const resized = span.x !== this.span?.x || span.w !== this.span.w;
    this.span = span;
    if ((moved || resized) && this.picker?.isOpen) this.picker.position(this.editor_box(ta));
  }

  /**
   * The editor's span for its text. Text that fits the cell keeps the cell's
   * box and reads no layout. Wider text widens the editor to fit, up to the
   * viewport less its row headers: right-aligned text grows to the left and
   * centred text both ways, as in Excel, and an editor that would cross the
   * viewport's edge moves inside it, so the text near the edge stays seen.
   */
  private fit(ta: HTMLTextAreaElement, rect: EditRect): EditorSpan {
    const opts = this.opts;
    if (opts === null) return { x: rect.x, w: rect.w };
    const pad = cellPadding(opts.look?.zoom ?? 1);
    const needed = Math.ceil(this.widest_line(ta.value, opts) + 2 * pad + CARET_WIDTH);
    if (needed <= rect.w) return { x: rect.x, w: rect.w };

    const is_rtl = opts.rightToLeft === true;
    if (this.room === null) {
      const header = opts.theme.rowHeaderWidth;
      this.room = {
        low: is_rtl ? 0 : header,
        high: this.host.clientWidth - (is_rtl ? header : 0),
      };
    }
    const { low, high } = this.room;
    const w = Math.min(needed, high - low);
    if (w <= rect.w) return { x: rect.x, w: rect.w };
    const align = opts.look?.align ?? "left";
    const centred = EDITOR_TEXT_ALIGN[align] === "center";
    const grows_left = align === "right" || (is_rtl && EDITOR_TEXT_ALIGN[align] === "left");
    let x = rect.x;
    if (centred) x = rect.x - (w - rect.w) / 2;
    else if (grows_left) x = rect.x + rect.w - w;
    return { x: Math.max(low, Math.min(x, high - w)), w };
  }

  /** The width of the text's widest line in the editor's font, measured off the page. */
  private widest_line(text: string, opts: BeginEditOptions): number {
    if (text === "") return 0;
    this.measure_context ??= h("canvas").getContext("2d");
    const context = this.measure_context;
    if (context === null) return 0;
    context.font = opts.look?.font ?? opts.theme.font;
    let widest = 0;
    for (const line of text.split("\n")) widest = Math.max(widest, context.measureText(line).width);
    return widest;
  }

  get value(): string {
    return this.textarea?.value ?? "";
  }

  focus(): void {
    this.textarea?.focus();
  }

  /** The text, the caret where the next typed character goes, and whether a pick changed it last. */
  get draft(): { readonly text: string; readonly caret: number; readonly isPointing: boolean } {
    const caret = this.textarea?.selectionEnd ?? 0;
    return { text: this.value, caret, isPointing: this.isPointing };
  }

  /** Where the selected text begins, such as what AutoComplete added; the caret without any. */
  get selectionStart(): number {
    return this.textarea?.selectionStart ?? 0;
  }

  /**
   * Insert (or, while dragging, replace) an A1 reference at the caret — the
   * "point mode" a spreadsheet enters after you type `=`. A formula bar that
   * holds the draft keeps focus; it hears the new text through `onText`.
   */
  setReference(ref: string): void {
    const ta = this.textarea;
    if (!ta) return;
    const start = this.ref_start >= 0 ? this.ref_start : (ta.selectionStart ?? ta.value.length);
    const end = this.ref_start >= 0 ? this.ref_end : (ta.selectionEnd ?? start);
    const needed = this.before_reference;
    const before = needed !== null && needed.caret === start ? needed.text : "";
    this.before_reference = null;

    ta.value = ta.value.slice(0, start) + before + ref + ta.value.slice(end);
    this.ref_start = start + before.length;
    this.ref_end = this.ref_start + ref.length;
    ta.setSelectionRange(this.ref_end, this.ref_end);
    if (!is_edit_surface(document.activeElement)) ta.focus({ preventScroll: true });
    this.resize();
    if (this.assist_attached) this.assist?.update();
    this.opts?.onText(ta.value);
    this.report_mode();
  }

  /** Finish a reference pick; the next pick inserts fresh at the caret. */
  endReference(): void {
    this.ref_start = -1;
    this.ref_end = -1;
    this.report_mode();
  }

  /** Whether the last change was a picked reference, which the next pick or arrow replaces. */
  get isPointing(): boolean {
    return this.ref_start >= 0;
  }

  /** Whether an arrow key would point at a cell: in a formula, after an operator or a picked reference. */
  private can_point(): boolean {
    const ta = this.textarea;
    if (!ta?.value.startsWith("=")) return false;
    if (this.ref_start >= 0) return true;
    if (ta.selectionStart !== ta.selectionEnd) return false;
    return POINTABLE.test(ta.value.slice(0, ta.selectionStart));
  }

  /** F4: cycle the reference at the caret through A1, $A$1, A$1 and $A1. */
  private toggle_anchors(): void {
    const ta = this.textarea;
    if (!ta?.value.startsWith("=")) return;
    const toggled = toggleReferenceAnchors(ta.value, ta.selectionStart);
    if (toggled === null) return;
    ta.value = toggled.text;
    ta.setSelectionRange(toggled.caret, toggled.caret);
    this.ref_start = -1;
    this.resize();
    if (this.assist_attached) this.assist?.update();
    this.opts?.onText(ta.value);
    this.report_mode();
  }

  private readonly on_input = (event: Event): void => {
    const ta = this.textarea;
    if (!ta) return;
    this.ref_start = -1;
    this.before_reference = null;
    this.completion = null;
    if (!this.composing) {
      this.write_percent_sign(ta);
      if (typed_text(event)) this.auto_complete(ta);
      else this.opts?.complete?.complete(ta, false);
    }
    this.resize();
    if (this.assist_attached) this.assist?.update();
    this.opts?.onText(ta.value);
    this.picker?.sync(ta.value);
    this.report_mode();
  };

  /**
   * Adds Excel's `%` behind the caret with the first digit, so `7` is 7% in a percent
   * cell, and lets a typed `%` take its place.
   */
  private write_percent_sign(ta: HTMLTextAreaElement): void {
    const { value, selectionStart: caret } = ta;
    if (this.percent_sign === "added" && value.endsWith("%%")) {
      this.percent_sign = "none";
      ta.value = value.slice(0, -1);
      ta.setSelectionRange(caret, caret);
    } else if (this.percent_sign === "waiting" && /\d/.test(value)) {
      this.percent_sign = "none";
      if (!STARTS_WITH_DIGIT.test(value) || value.includes("%")) return;

      this.percent_sign = "added";
      ta.value = `${value}%`;
      ta.setSelectionRange(caret, caret);
    }
  }

  /** AutoComplete (`autocomplete.ts`): complete the text, with the added text selected. */
  private auto_complete(ta: HTMLTextAreaElement): void {
    this.completion = this.opts?.complete?.complete(ta, true) ?? null;
  }

  /** The user moved into the cell editor: formula help follows the caret here. */
  private readonly on_focus = (): void => {
    this.attach_assist();
  };

  private attach_assist(): void {
    if (!this.assist || !this.textarea || !this.opts || this.assist_attached) return;
    this.assist.attach(this.textarea, this.opts.theme);
    this.assist_attached = true;
  }

  private detach_assist(): void {
    if (!this.assist_attached) return;
    this.assist?.detach();
    this.assist_attached = false;
  }

  private resize(): void {
    const rect = this.cell_rect;
    if (this.textarea && rect) this.place(this.textarea, rect, false);
  }

  /**
   * Fit the explicit lines, up to eight. One line is the cell's height. The
   * editor has no horizontal scrollbar (`overflow: hidden` in grid.css), so
   * no line can hide under one and its box is never read back. Only text past
   * eight lines scrolls vertically: a box that may show a scrollbar makes the
   * layout of every open slower.
   */
  private size(minimum_height: number): void {
    const ta = this.textarea;
    if (!ta) return;
    const lines = lineCount(ta.value);
    const shown = Math.min(MAX_VISIBLE_EDITOR_LINES, lines) * this.line_height;
    const height = lines > 1 ? Math.max(minimum_height, shown + 2 * EDITOR_BORDER) : minimum_height;
    ta.style.height = `${height}px`;
    const scrolls = lines > MAX_VISIBLE_EDITOR_LINES;
    const scrolled = (this.sizing?.lines ?? 0) > MAX_VISIBLE_EDITOR_LINES;
    if (scrolls !== scrolled) ta.style.overflowY = scrolls ? "auto" : "";
    this.sizing = { width: ta.style.width, minimumHeight: minimum_height, lines };
  }

  /**
   * Store the text and close the editor. A formula that does not parse is
   * not stored, as in Excel: the editor stays open and false is returned.
   * Missing closing parentheses at the end are added, as Excel adds them.
   */
  commit(navigate: EditNavigate): boolean {
    const opts = this.opts;
    const ta = this.textarea;
    if (!opts || !ta || this.refusing || opts.canCommit?.() === false) return false;
    // A phone's keyboard may still be composing the number.
    this.write_percent_sign(ta);
    const completion = this.completion;
    let value =
      completion !== null && ta.value.toLowerCase() === completion.toLowerCase()
        ? completion
        : ta.value;
    const formula = value.trim();
    if (formula.length > 1 && formula.startsWith("=")) {
      const entry = formulaEntry(formula, opts.functions?.());
      if (typeof entry !== "string") {
        this.refuse(entry, value.length - value.trimStart().length);
        return false;
      }
      value = entry;
    }
    this.teardown();
    opts.onCommit(value, navigate);
    return true;
  }

  /**
   * Excel's answer to a formula that does not parse: the message, then the
   * problem selected in the field the user committed from (this editor or a
   * formula bar), so they can fix it. `offset` is the blank space before the
   * formula, which `problem`'s offsets do not count.
   */
  private refuse(problem: FormulaDiagnostic, offset: number): void {
    const ta = this.textarea;
    if (ta === null) return;
    const active = document.activeElement;
    const field =
      is_edit_surface(active) &&
      (active instanceof HTMLTextAreaElement || active instanceof HTMLInputElement)
        ? active
        : ta;
    const show = (): void => {
      if (this.textarea !== ta) return;
      this.refusing = false;
      field.focus({ preventScroll: true });
      field.setSelectionRange(problem.from + offset, problem.to + offset);
    };
    const message = this.opts?.onRefuse?.(problem.message);
    if (message === undefined) {
      show();
      return;
    }
    this.refusing = true;
    void message.then(show, (error: unknown) => {
      show();
      throw error;
    });
  }

  cancel(): void {
    const opts = this.opts;
    if (!opts) return;
    this.teardown();
    opts.onCancel();
  }

  destroy(): void {
    this.teardown(false);
  }

  private readonly on_composition_start = (): void => {
    this.composing = true;
    this.completion = null;
  };

  private readonly on_composition_end = (): void => {
    this.composing = false;
    // Browsers differ on whether the composed text's input event comes before
    // or after compositionend; complete once both have passed.
    const ta = this.textarea;
    setTimeout(() => {
      if (this.textarea === ta) this.completeNow();
    }, 0);
  };

  /**
   * Complete the typed text now: after an IME composition, or when
   * AutoComplete's code arrives after the key that opened the editor.
   */
  completeNow(): void {
    const ta = this.textarea;
    if (ta === null || this.composing || this.completion !== null) return;
    const before = ta.value;
    this.write_percent_sign(ta);
    this.auto_complete(ta);
    if (ta.value === before) return;
    this.resize();
    this.opts?.onText(ta.value);
  }

  private readonly on_key_down = (e: KeyboardEvent): void => {
    // While the IME is composing, every keystroke belongs to the composition.
    if (this.composing || e.isComposing) {
      e.stopPropagation();
      return;
    }
    // A date cell's Alt+Down opens its picker, with the focus in the calendar.
    if (
      this.opts?.date !== undefined &&
      e.key === "ArrowDown" &&
      e.altKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.shiftKey
    ) {
      e.preventDefault();
      e.stopPropagation();
      this.open_picker(true);
      return;
    }
    // AutoComplete's list takes its keys once Alt+Down moved into it.
    if (this.textarea && this.opts?.complete?.keyDown(e, this.textarea)) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (this.textarea && insertEditorLineBreak(e, this.textarea)) {
      e.stopPropagation();
      return;
    }
    if (this.assist_attached && this.assist?.handleKeyDown(e)) {
      e.stopPropagation();
      return;
    }
    if (this.opts?.onShortcut?.(e)) {
      e.stopPropagation();
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      // Excel: Enter moves down, Shift+Enter up, and Ctrl+Enter stays (filling a selection).
      this.commit(e.ctrlKey || e.metaKey ? "stay" : e.shiftKey ? "up" : "down");
    } else if (e.key === "Tab") {
      e.preventDefault();
      this.commit(e.shiftKey ? "left" : "right");
    } else if (e.key === "Escape") {
      e.preventDefault();
      this.cancel();
    } else if (e.key === "F2" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
      // F2 switches between Enter mode (arrows leave the cell) and Edit mode (arrows move the caret).
      e.preventDefault();
      this.entering = !this.entering;
      this.report_mode();
    } else if (e.key === "F4" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      this.toggle_anchors();
    } else if (this.entering && !e.ctrlKey && !e.metaKey && !e.altKey) {
      // Enter mode: an arrow points at a cell in a formula, or commits and moves.
      const step = ARROW_STEPS[e.key];
      if (step && this.can_point()) {
        e.preventDefault();
        this.opts?.onPoint?.(step[0], step[1], e.shiftKey);
      } else if (step && !e.shiftKey) {
        e.preventDefault();
        this.commit(step[2]);
      }
    }
    // Keep arrows/typing inside the textarea, never bubbling to grid nav.
    e.stopPropagation();
  };

  private readonly on_blur = (event: FocusEvent): void => {
    if (!this.textarea || this.tearing_down || this.refusing || this.refocusing) return;
    // Moving into a formula bar keeps the edit open there, as in Excel.
    if (is_edit_surface(event.relatedTarget)) {
      this.detach_assist();
      return;
    }
    this.commit("none");
  };

  /**
   * Close the open edit. With `return_focus`, focus the editor holds goes to
   * the grid before the editor leaves the page: removing a focused element
   * makes the browser update the page's style at once, and the grid takes
   * the focus back after every commit and cancel anyway.
   */
  private teardown(return_focus = true): void {
    const ta = this.textarea;
    if (!ta) return;
    this.tearing_down = true;
    this.detach_assist();
    this.opts?.complete?.close();
    this.picker?.close();
    ta.removeEventListener("compositionstart", this.on_composition_start);
    ta.removeEventListener("compositionend", this.on_composition_end);
    ta.removeEventListener("keydown", this.on_key_down);
    ta.removeEventListener("focus", this.on_focus);
    ta.removeEventListener("blur", this.on_blur);
    ta.removeEventListener("input", this.on_input);
    if (return_focus && this.focus_home !== null && document.activeElement === ta) {
      this.focus_home.focus({ preventScroll: true });
    }
    ta.remove();
    this.textarea = null;
    this.opts = null;
    this.composing = false;
    this.ref_start = -1;
    this.ref_end = -1;
    this.line_height = 0;
    this.padding_top = 0;
    this.sizing = null;
    this.cell_rect = null;
    this.span = null;
    this.room = null;
    this.touch_date = false;
    this.entering = false;
    this.completion = null;
    this.reported_mode = null;
    this.refusing = false;
    this.tearing_down = false;
  }
}
