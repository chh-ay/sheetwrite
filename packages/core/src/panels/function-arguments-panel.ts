// Function Arguments: a side panel with one field per argument of a call, as
// Excel's dialog of that name. It edits the draft the cell editor and the
// formula bar share, so a click or a drag over cells writes their reference
// into the field in use, and the bar shows every change. OK stores the
// formula; Cancel, Escape and the close button take the panel's changes back.

import { h } from "../dom.js";
import type { EditDraftChannel } from "../edit-draft.js";
import { EDIT_SURFACE_ATTRIBUTE } from "../editor-textarea.js";
import { onEngineFamilies } from "../engine.js";
import { analyzeFormula } from "../formula-analysis.js";
import { previewLine } from "../formula-preview-text.js";
import {
  type ArgumentField,
  argumentFields,
  argumentSpan,
  callText,
  closeCalls,
  type EditedCall,
  readCall,
  withArgument,
  withoutEmptyEnd,
} from "../function-arguments.js";
import type { FormulaArgumentMetadata, FormulaFunctionMetadata } from "../functions/types.js";
import { storeEngine } from "../store/engine-registry.js";
import type { FormulaPreview } from "../store/formula-preview-result.js";
import type { CellAddress } from "../types/coordinates.js";
import type { Grid, GridPanel } from "../types/grid.js";
import { panelActions, panelButton, panelControl, panelNote, panelTextInput } from "./panel-dom.js";

/** The pause after a change before the results are calculated, as formula help's. */
const PREVIEW_DELAY_MS = 120;

/** The most of the panel's height the pinned foot may take; in a lower panel it scrolls along. */
const FOOT_SHARE = 1 / 3;

export interface FunctionArgumentsOptions {
  readonly draft: EditDraftChannel;
  /** The cell being edited, in sheet rows. */
  readonly cell: CellAddress;
  readonly fn: FormulaFunctionMetadata;
  /** The formula, and where the name of the call to fill starts in it. */
  readonly text: string;
  readonly from: number;
  /** The panel closed. `cancelled` when the edit is still open, so its changes are to be taken back. */
  readonly onClose: (cancelled: boolean) => void;
}

interface Row {
  readonly element: HTMLElement;
  readonly input: HTMLInputElement;
  readonly result: HTMLElement;
  readonly field: ArgumentField;
}

let panel_serial = 0;

/** What an argument takes, in words. Custom functions name their own kinds, such as `number`. */
function kind_words(types: readonly string[]): string {
  const takes_cells = types.includes("range") || types.includes("array");
  if (types.includes("scalar")) {
    return takes_cells ? "a value or a range of cells" : "a value or a cell";
  }
  if (takes_cells) return "a range of cells";
  return types.join(" or ");
}

/** The line beside an argument, and whether it says that something is wrong. */
interface ArgumentResult {
  readonly text: string;
  readonly tone?: "danger";
}

function argument_result(preview: FormulaPreview): ArgumentResult {
  if (preview.status === "unavailable") {
    // For any other reason the formula's own line says why.
    return preview.reason === "syntax" ? { text: "Invalid", tone: "danger" } : { text: "" };
  }

  const value = preview.status === "value" ? preview.value : preview.first;
  const is_error = typeof value === "object" && value !== null;
  return { text: previewLine(preview), ...(is_error ? { tone: "danger" as const } : {}) };
}

/** What the focused argument is, its kind and whether the call needs it. */
function argument_lines({ name, meanings, required, metadata }: ArgumentField): HTMLElement[] {
  const kind = `${kind_words(metadata.types)}, ${required ? "required" : "optional"}`;
  const lines = meanings.flatMap(({ name: meant, description }) =>
    description === undefined
      ? []
      : [h("p", "sheetwrite-panel-note", h("strong", null, meant), `: ${description}`)],
  );

  if (lines.length > 0) {
    const sentence = `${kind.charAt(0).toUpperCase()}${kind.slice(1)}.`;
    lines.push(h("p", "sheetwrite-panel-note sheetwrite-arguments-kind", sentence));
  } else {
    lines.push(h("p", "sheetwrite-panel-note", h("strong", null, name), `: ${kind}`));
  }

  return lines;
}

/** The values the argument takes, unless its explanation already names them all. */
function choice_items({ choices = [], description = "" }: FormulaArgumentMetadata): HTMLElement[] {
  if (choices.every(({ value }) => description.includes(`${value} = `))) return [];

  return choices.map((choice) =>
    h("li", null, h("strong", null, choice.value), `: ${choice.description}`),
  );
}

export function functionArgumentsPanel(grid: Grid, options: FunctionArgumentsOptions): GridPanel {
  const { draft, cell, fn } = options;

  const render = (body: HTMLElement): (() => void) => {
    panel_serial += 1;
    const id = `sheetwrite-arguments-${panel_serial}`;

    // The whole panel is an edit surface: a press on its frame keeps the edit open too.
    const panel = body.closest<HTMLElement>(".sheetwrite-panel") ?? body;
    panel.setAttribute(EDIT_SURFACE_ATTRIBUTE, "");
    const frame = panel.parentElement;
    const frame_top = frame?.style.top ?? "";

    const text = closeCalls(options.text, analyzeFormula(options.text, 0, []).tokens);
    let call = readCall(text, analyzeFormula(text, 0, []).tokens, options.from);
    /** How many arguments the user's own text has; the commas of later ones are the panel's. */
    let own_count = call?.args.length ?? 0;
    let rows: Row[] = [];
    let active = 0;
    let is_over = false;
    let preview_timer: ReturnType<typeof setTimeout> | undefined;

    const fields = h("div", "sheetwrite-arguments-fields");
    const about = h("div", { class: "sheetwrite-arguments-about", id: `${id}-about` });
    // Can be long, as SUBTOTAL's, so it scrolls with the fields.
    const choices = h("ul", { class: "sheetwrite-arguments-choices", id: `${id}-choices` });
    const result = panelNote();
    result.classList.add("sheetwrite-arguments-result");
    // The line has its height before the first result, which would push OK and Cancel from under a press.
    result.textContent = "Formula result =";
    // Says the results after each change; the fields only link to theirs.
    const live = h("p", { class: "sheetwrite-arguments-live", role: "status" });

    const close = (): void => grid.openPanel(null);

    const calculate = (): void => {
      const engine = storeEngine(grid.store);
      if (call === null || engine === null || engine.isDisposed) return;

      for (const [index, row] of rows.entries()) {
        const value = call.args[index]?.trim() ?? "";
        const { text: shown, tone }: ArgumentResult =
          value === "" ? { text: "" } : argument_result(engine.previewFormula(cell, `=${value}`));
        row.result.textContent = shown;
        if (tone === undefined) delete row.result.dataset.tone;
        else row.result.dataset.tone = tone;
      }

      const line = previewLine(engine.previewFormula(cell, callText(call)));
      const is_result = line === "" || line.startsWith("=");
      result.textContent = is_result ? `Formula result ${line || "="}` : line;

      const current = rows[active];
      const argument = current?.result.textContent ?? "";
      const spoken = argument === "" ? [] : [`${current?.field.name} ${argument}`];
      if (line !== "") spoken.push(result.textContent);
      live.textContent = spoken.join(". ");
    };

    const schedule_results = (): void => {
      clearTimeout(preview_timer);
      preview_timer = setTimeout(calculate, PREVIEW_DELAY_MS);
    };

    /**
     * Show `next` in the cell and the bar, without the empty arguments the
     * panel added at its end, and argument `index` selected for the next
     * press on a cell.
     */
    const write = (next: EditedCall, index: number): void => {
      call = withoutEmptyEnd(next, own_count);
      const { from, to, commas } = argumentSpan(call, index);
      draft.setText(callText(call), from, to, commas);
      show();
    };

    const pick_button = (index: number): HTMLButtonElement =>
      h(
        "button",
        {
          type: "button",
          class: "sheetwrite-button sheetwrite-arguments-pick",
          on: { click: () => set_picking(!("picking" in body.dataset), index) },
        },
        "Select cells",
      );

    const add_row = (field: ArgumentField, index: number): Row => {
      const input = panelControl(panelTextInput());
      input.id = `${id}-field-${index}`;
      input.setAttribute("aria-describedby", `${about.id} ${choices.id} ${input.id}-result`);
      if (field.required) input.setAttribute("aria-required", "true");

      const label = h("label", { class: "sheetwrite-panel-label", htmlFor: input.id }, field.name);
      if (field.required) label.dataset.required = "";
      const value = h("span", { class: "sheetwrite-arguments-value", id: `${input.id}-result` });

      input.addEventListener("focus", () => {
        activate(index);
      });
      input.addEventListener("input", () => {
        if (call !== null) write(withArgument(call, index, input.value), index);
      });

      const head = h("div", "sheetwrite-arguments-head", label, value);
      const line = h("div", "sheetwrite-arguments-line", input, pick_button(index));
      const element = h("div", "sheetwrite-panel-field", head, line);
      fields.append(element);
      return { element, input, result: value, field };
    };

    const show = (): void => {
      if (call === null) return;

      const wanted = argumentFields(fn, call.args.length);
      const count = Math.max(wanted.length, active + 1);
      for (const row of rows.slice(count)) row.element.remove();
      rows = rows.slice(0, count);
      for (const [index, field] of wanted.entries()) {
        if (index >= rows.length) rows.push(add_row(field, index));
      }

      for (const [index, row] of rows.entries()) {
        const value = call.args[index]?.trim() ?? "";
        const is_typed = row.input === document.activeElement && row.input.value.trim() === value;
        if (!is_typed) row.input.value = value;
      }
      schedule_results();
    };

    /** The user moved to argument `index`: the next press on a cell fills it. */
    const activate = (index: number): void => {
      active = index;
      const field = rows[index]?.field;
      if (field !== undefined) {
        about.replaceChildren(...argument_lines(field));
        choices.replaceChildren(...choice_items(field.metadata));
      }
      for (const [at, row] of rows.entries())
        row.element.toggleAttribute("data-active", at === index);

      if (call !== null) write(call, index);
    };

    /**
     * On a grid too narrow to share, the panel covers the cells. Select cells
     * leaves only the field in use, at the bottom, until Done.
     */
    const set_picking = (next: boolean, index: number): void => {
      body.toggleAttribute("data-picking", next);
      if (frame !== null) frame.style.top = next ? "auto" : frame_top;
      const button = rows[index]?.element.querySelector<HTMLElement>(".sheetwrite-arguments-pick");
      if (button) button.textContent = next ? "Done" : "Select cells";

      activate(index);
      // The button keeps the focus while picking, so a phone's keyboard goes.
      if (!next) rows[index]?.input.focus();
    };

    // A formula that does not parse stays open, and the user is told why.
    const accept = (): void => {
      draft.commit();
    };

    const ok = panelButton("OK", accept, undefined, true);
    // Without fields the button gets the focus first: the call then shows in the cell.
    if (fn.arguments.length === 0) {
      ok.addEventListener("focus", () => {
        if (call !== null) write(call, 0);
      });
    }
    const cancel = panelButton("Cancel", close);
    const is_without = fn.arguments.length === 0;
    const foot = h(
      "div",
      "sheetwrite-arguments-foot",
      ...(is_without ? [] : [about]),
      result,
      panelActions(ok, cancel),
    );
    body.append(
      h("p", "sheetwrite-arguments-function", h("strong", null, fn.name), `: ${fn.description}`),
      fields,
      is_without ? panelNote("This function takes no arguments.") : choices,
      live,
      foot,
    );
    body.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" || event.target instanceof HTMLButtonElement) return;
      event.preventDefault();
      accept();
    });

    const stop = draft.subscribe({
      // A press on cells, or typing in the bar. The call may have moved, gone, or become another's.
      text: (next) => {
        if (call !== null && next === callText(call)) return;
        const read = readCall(next, analyzeFormula(next, 0, []).tokens, options.from);
        const name = read?.before.slice(options.from, -1).trim().toUpperCase();
        if (read === null || name !== fn.name.toUpperCase()) {
          is_over = true;
          close();
          return;
        }
        // A picked cell brings the panel's commas; arguments the user types or deletes are the user's.
        const count = read.args.length;
        const is_added = count > (call?.args.length ?? 0) && draft.read()?.isPointing !== true;
        own_count = is_added ? count : Math.min(own_count, count);
        call = read;
        show();
      },
      end: () => {
        is_over = true;
        close();
      },
    });

    let covers: ResizeObserver | null = null;
    if (typeof ResizeObserver === "function") {
      covers = new ResizeObserver(() => {
        const grid_width = panel.closest<HTMLElement>(".sheetwrite")?.clientWidth ?? 0;
        body.toggleAttribute("data-covers", panel.offsetWidth >= grid_width);
        body.toggleAttribute("data-low", foot.offsetHeight > FOOT_SHARE * panel.offsetHeight);
      });
      covers.observe(panel);
    }
    show();
    // The code of a function can arrive after its first preview.
    const stop_families = onEngineFamilies(schedule_results);

    return () => {
      stop();
      stop_families();
      covers?.disconnect();
      clearTimeout(preview_timer);
      if (frame !== null) frame.style.top = frame_top;
      options.onClose(!is_over);
    };
  };

  return { title: "Function Arguments", render };
}
