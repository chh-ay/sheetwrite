// Excel's small conditional-format dialogs, which Home › Conditional
// Formatting › Highlight Cells Rules and Top/Bottom Rules open: a prompt, the
// value boxes or a choice, and "with" one of Excel's preset formats or a
// Custom Format… from Format Cells. They load with the first one opened.
//
// The dialog code and Format Cells are the grid's (`dialogCodeOf`,
// grid-dialogs.ts), never static imports: those would put the shared dialog
// code into this chunk too, and bundlers would then copy it into every
// dialog's own.

import type { BorderEdits } from "./border-edits.js";
import type { DialogSurface } from "./dialog.js";
import { h } from "./dom.js";
import { dropdown, type DropdownOption } from "./dropdown.js";
import type { DialogCodeLoads } from "./grid-dialogs.js";
import type { CellBorders, CellStyle } from "./types/cell.js";

/**
 * A host for a dialog opened from inside another, as Format Cells from a
 * rule dialog: the grid's own host would close the outer dialog when it
 * opens. The inner one is added to `closers`, for the outer one to close as
 * it closes, and gives the focus back to `focus`.
 */
export function nestedDialogHost(
  host: DialogSurface,
  closers: Set<() => void>,
  focus: () => void,
): DialogSurface {
  return {
    host: host.host,
    theme: () => host.theme(),
    icons: () => host.icons(),
    returnFocus: focus,
    adopt: (close) => closers.add(close),
  };
}

/**
 * Open Format Cells, nested in a rule dialog, on a rule's format `style`.
 * Resolves to the format OK makes, its outer border lines included, or to
 * null on Cancel.
 */
export async function ruleFormatDialog(
  code: DialogCodeLoads,
  host: DialogSurface,
  style: CellStyle,
): Promise<CellStyle | null> {
  const theme = host.theme();
  const [dialogs, format] = await Promise.all([code.dialogs(), code.formatCells()]);
  const change = await format.formatCellsDialog(
    { ...host, code: dialogs },
    {
      style,
      sample: 1234.5,
      font: theme.font,
      lineColor: theme.fg,
      tab: "font",
    },
  ).result;
  return change === null ? null : with_border_edits({ ...style, ...change.style }, change.borders);
}

function with_border_edits(style: CellStyle, edits: BorderEdits | null): CellStyle {
  if (edits === null) return style;
  const border: CellBorders = { ...style.border };
  for (const side of ["top", "bottom", "left", "right"] as const) {
    const line = edits[side];
    if (line === null) delete border[side];
    else if (line !== undefined) border[side] = line;
  }
  const { border: _old, ...rest } = style;
  return Object.keys(border).length === 0 ? rest : { ...rest, border };
}

/** Words between a dialog's controls on one line, as Excel's "and" and "with". */
function words(text: string): HTMLSpanElement {
  return h("span", "sheetwrite-rule-dialog-words", text);
}

/** One value box of a rule dialog. */
export interface RuleDialogValue {
  /** The words before the box ("and" for Between's second); empty for none. */
  readonly label: string;
  readonly value: string;
  /** A whole number from 1 to `max`, as Top 10's rank, or any text, a number or a formula. */
  readonly max?: number;
  /** The words after the box, as Top 10%'s "%". */
  readonly suffix?: string;
}

/** What a rule dialog asks for. */
export interface RuleDialogSpec {
  /** The dialog's title, as Excel's: "Greater Than", "Top 10 Items". */
  readonly title: string;
  /** The prompt over the fields: "Format cells that are GREATER THAN:". */
  readonly prompt: string;
  readonly values: readonly RuleDialogValue[];
  /** A list in place of the value boxes: A Date Occurring's period, Duplicate or Unique. */
  readonly choice?: { readonly options: readonly DropdownOption[]; readonly value: string };
  /** The words before the format list; "with" by default. */
  readonly with?: string;
}

export interface RuleDialogResult {
  /** The boxes' text, trimmed, in order. */
  readonly values: readonly string[];
  readonly choice: string | undefined;
  readonly style: CellStyle;
}

const LIGHT_RED = "#FFC7CE";
const DARK_RED = "#9C0006";

/** Excel's formats for these rules, in its order; the first is the default. */
const PRESETS: readonly (readonly [string, CellStyle])[] = [
  ["Light Red Fill with Dark Red Text", { backgroundColor: LIGHT_RED, color: DARK_RED }],
  ["Yellow Fill with Dark Yellow Text", { backgroundColor: "#FFEB9C", color: "#9C5700" }],
  ["Green Fill with Dark Green Text", { backgroundColor: "#C6EFCE", color: "#006100" }],
  ["Light Red Fill", { backgroundColor: LIGHT_RED }],
  ["Red Text", { color: DARK_RED }],
  ["Red Border", { border: { all: { color: "#FF0000" } } }],
];

/** Excel's longest value: a formula of 8,192 characters. */
const MAX_VALUE_LENGTH = 8_192;

/**
 * Open the dialog `spec` describes with the grid's dialog code `dialogs`. It
 * resolves to the boxes' values, the choice and the format, or to null on
 * Cancel. OK keeps the dialog open while a box is empty or a rank is out of
 * range, with Excel's message. While it is open, `preview` gets the answers
 * as they stand on every edit, or null while a box is not valid, so the
 * sheet can show the rule as Excel does.
 */
export async function ruleDialog(
  code: DialogCodeLoads,
  host: DialogSurface,
  spec: RuleDialogSpec,
  preview: (answer: RuleDialogResult | null) => void,
): Promise<RuleDialogResult | null> {
  const dialogs = await code.dialogs();
  const body = h(
    "div",
    "sheetwrite-dialog-section",
    h("p", "sheetwrite-dialog-message", spec.prompt),
  );

  const row = h("div", "sheetwrite-dialog-row sheetwrite-rule-dialog-row");
  const boxes = spec.values.map((field) => {
    const box = h("input", {
      className: "sheetwrite-dialog-control sheetwrite-input",
      maxLength: MAX_VALUE_LENGTH,
      value: field.value,
    });
    if (field.max !== undefined) {
      box.inputMode = "numeric";
      box.setAttribute("aria-valuemin", "1");
      box.setAttribute("aria-valuemax", String(field.max));
    }
    if (field.label !== "") row.append(words(field.label));
    box.setAttribute(
      "aria-label",
      field.label === "" ? spec.prompt : `${spec.prompt} ${field.label}`,
    );
    row.append(box);
    if (field.suffix !== undefined) row.append(words(field.suffix));
    return { field, box };
  });
  const choice =
    spec.choice === undefined ? undefined : dropdown(spec.choice.options, spec.choice.value);
  if (choice !== undefined) {
    choice.setAttribute("aria-label", spec.prompt);
    row.append(choice);
  }
  const CUSTOM = "custom";
  const preset = dropdown(
    [
      ...PRESETS.map(([label], index) => [String(index), label] as const),
      [CUSTOM, "Custom Format…"],
    ],
    "0",
  );
  preset.setAttribute("aria-label", `${spec.with ?? "with"} format`);
  // "with" and the format wrap together, so on a phone the sentence reads
  // "[value]", then "with [format]", never a "with" left at a line's end.
  row.append(h("span", "sheetwrite-rule-dialog-with", words(spec.with ?? "with"), preset));
  // Custom Format… opens Format Cells; Cancel there goes back to the last pick.
  const closers = new Set<() => void>();
  let custom: CellStyle | null = null;
  let last = "0";
  // Every edit previews the answers as they stand, until the dialog closes;
  // refused ones preview nothing. The lists send `input` too.
  let open = true;
  const answers = (): RuleDialogResult => ({
    values: boxes.map(({ box }) => box.value.trim()),
    choice: choice?.value,
    style:
      preset.value === CUSTOM
        ? (custom ?? {})
        : structuredClone(PRESETS[Number(preset.value)]?.[1] ?? {}),
  });
  const refresh = (): void => {
    if (!open) return;
    const valid = boxes.every(({ field, box }) => refused(field, box.value.trim()) === null);
    preview(valid ? answers() : null);
  };
  preset.addEventListener("change", () => {
    if (preset.value !== CUSTOM) {
      last = preset.value;
      return;
    }
    const inner = nestedDialogHost(host, closers, () => preset.focus());
    void ruleFormatDialog(code, inner, custom ?? {}).then((style) => {
      if (style === null) preset.value = last;
      else {
        custom = style;
        last = CUSTOM;
      }
      refresh();
    });
  });
  row.addEventListener("input", refresh);
  const error = h("p", { className: "sheetwrite-dialog-error", role: "alert" });
  body.append(row, error);

  /** Excel's message for the first box it refuses, or null. */
  const invalid = (): string | null => {
    for (const { field, box } of boxes) {
      const message = refused(field, box.value.trim());
      box.removeAttribute("aria-invalid");
      if (message === null) continue;
      box.setAttribute("aria-invalid", "true");
      box.focus();
      return message;
    }
    return null;
  };

  const dialog = dialogs.openDialog(host, {
    title: spec.title,
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    ...(boxes[0] === undefined ? {} : { initialFocus: boxes[0].box }),
    accept: () => {
      const message = invalid();
      error.textContent = message ?? "";
      return message === null;
    },
  });
  boxes[0]?.box.select();
  refresh();
  const answer = await dialog.result;
  open = false;
  for (const close of closers) close();
  return answer === "ok" ? answers() : null;
}

/** Excel's message when it refuses `text` in the box `field`, or null. */
function refused(field: RuleDialogValue, text: string): string | null {
  if (field.max === undefined) return text === "" ? "Enter a value." : null;
  return whole_in(text, field.max) ? null : `Enter a whole number between 1 and ${field.max}.`;
}

function whole_in(text: string, max: number): boolean {
  const value = Number(text);
  return /^\d+$/.test(text) && value >= 1 && value <= max;
}
