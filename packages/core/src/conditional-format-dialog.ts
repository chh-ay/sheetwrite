// Excel's small conditional-format dialogs, which Home › Conditional
// Formatting › Highlight Cells Rules and Top/Bottom Rules open: a prompt, the
// value boxes or a choice, and "with" one of Excel's preset formats. They load
// with the first one opened.
//
// The dialog code is the grid's (`dialogCodeOf`, grid-dialogs.ts), never a
// static import: that would put it, and the fields it shares a chunk with,
// into this chunk too, and bundlers would then copy that shared chunk into
// every dialog's own.

import type * as DialogCode from "./dialog.js";
import type { DialogHost } from "./dialog.js";
import { dropdown, type DropdownOption } from "./dropdown.js";
import type { CellStyle } from "./types/cell.js";

/** Words between a dialog's controls on one line, as Excel's "and" and "with". */
function words(text: string): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = "sheetwrite-dialog-label sheetwrite-rule-dialog-words";
  span.textContent = text;
  return span;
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
 * range, with Excel's message.
 */
export async function ruleDialog(
  dialogs: typeof DialogCode,
  host: DialogHost,
  spec: RuleDialogSpec,
): Promise<RuleDialogResult | null> {
  const body = document.createElement("div");
  const prompt = document.createElement("p");
  prompt.className = "sheetwrite-dialog-message";
  prompt.textContent = spec.prompt;
  body.append(prompt);

  const row = document.createElement("div");
  row.className = "sheetwrite-dialog-row sheetwrite-rule-dialog-row";
  const boxes = spec.values.map((field) => {
    const box = document.createElement("input");
    box.className = "sheetwrite-dialog-control sheetwrite-input";
    box.maxLength = MAX_VALUE_LENGTH;
    box.value = field.value;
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
  const preset = dropdown(
    PRESETS.map(([label], index) => [String(index), label] as const),
    "0",
  );
  const with_words = words(spec.with ?? "with");
  preset.setAttribute("aria-label", `${spec.with ?? "with"} format`);
  row.append(with_words, preset);
  const error = document.createElement("p");
  error.className = "sheetwrite-dialog-error";
  error.setAttribute("role", "alert");
  body.append(row, error);

  /** Excel's message for the first box it refuses, or null. */
  const invalid = (): string | null => {
    for (const { field, box } of boxes) {
      const text = box.value.trim();
      box.removeAttribute("aria-invalid");
      if (field.max === undefined ? text !== "" : whole_in(text, field.max)) continue;
      box.setAttribute("aria-invalid", "true");
      box.focus();
      return field.max === undefined
        ? "Enter a value."
        : `Enter a whole number between 1 and ${field.max}.`;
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
  if ((await dialog.result) !== "ok") return null;
  return {
    values: boxes.map(({ box }) => box.value.trim()),
    choice: choice?.value,
    style: structuredClone(PRESETS[Number(preset.value)]?.[1] ?? {}),
  };
}

function whole_in(text: string, max: number): boolean {
  const value = Number(text);
  return /^\d+$/.test(text) && value >= 1 && value <= max;
}
