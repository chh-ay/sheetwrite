// Gives a window that is ready to paint the texts its cells show in their number
// formats. The painter and the paint worker only read them, so neither calls the engine.

import { INDENT_STEP } from "./canvas-paint.js";
import {
  keepNarrowTexts,
  keepNumberText,
  limitNumberTexts,
  numberFormatTexts,
  NumberTextRequest,
  shownText,
  type NumberFormatTexts,
  type ShownNumber,
} from "./number-texts.js";
import { PLAIN_LOOK } from "./plain-look.js";
import type { TrialNumbers } from "./store/view-trial.js";
import type { Column } from "./types/cell.js";
import type { PaintedWindow, VisibleWindowView, WindowNumbers } from "./types/store.js";

/** A digit's width against its font size, more than any common font has. */
const WIDEST_DIGIT_EM = 0.75;

/**
 * What a cell's text can lose at zoom 1, in CSS pixels: its padding, a filter
 * button and a conditional format's icon. A cell without them asks for narrow
 * texts it may not need; one with them must not lack any.
 */
const TEXT_MARGIN_PX = 12 + 22 + 20;

/** The characters General fills when its cell is wide enough. */
const GENERAL_PLACES = 11;

/** A cell of the window that shows a number. */
interface NumberCell {
  readonly offset: number;
  readonly value: number;
  readonly format: NumberFormatTexts;
}

/**
 * `view` with the text and color of every number, in one engine call for the
 * texts not known yet. A General number that may not fit its column takes one
 * more, for the texts it has in less room.
 *
 * @param columns - The layout's columns, at `zoom`.
 * @param font_px - The size of text without its own, at `zoom`.
 */
export function withNumberTexts(
  view: VisibleWindowView,
  columns: readonly Column[],
  zoom: number,
  font_px: number,
): PaintedWindow {
  const given = (view as { trialNumbers?: TrialNumbers }).trialNumbers;
  if (given === undefined) limitNumberTexts();
  const { values, styleIds: style_ids, styles, cols } = view;
  const texts = given?.texts ?? new Array<string | undefined>(values.length);
  const colors = given?.colors ?? new Uint8Array(values.length);
  const numbers: WindowNumbers = { texts, colors, narrow: new Map() };

  const formats = new Map<number, NumberFormatTexts>();
  const format_at = (offset: number): NumberFormatTexts => {
    const position = offset % cols.length;
    const style_id = style_ids[offset] ?? 0;
    const key = position * (styles.length + 1) + style_id;
    let format = formats.get(key);
    if (format === undefined) {
      const column = columns[cols[position] ?? -1];
      format = numberFormatTexts(styles[style_id]?.numberFormat, column?.numberLocale);
      formats.set(key, format);
    }

    return format;
  };

  const may_overflow = (offset: number, text: string): boolean => {
    const column = columns[cols[offset % cols.length] ?? -1];
    const { fontSize: size, indent: level = 0 } = styles[style_ids[offset] ?? 0] ?? PLAIN_LOOK;
    const digit = WIDEST_DIGIT_EM * (size === undefined ? font_px : size * zoom);

    // Distributed text is indented on both sides.
    const indent = 2 * INDENT_STEP * level;
    return text.length * digit > (column?.width ?? 0) - (TEXT_MARGIN_PX + indent) * zoom;
  };

  const missing: NumberCell[] = [];
  const request = new NumberTextRequest();
  const tight: NumberCell[] = [];
  const place = (cell: NumberCell, shown: ShownNumber): void => {
    texts[cell.offset] = shown.text;
    colors[cell.offset] = shown.color;
    if (cell.format.code === "" && may_overflow(cell.offset, shown.text)) tight.push(cell);
  };

  if (given !== undefined) {
    for (const offset of given.general) {
      if (!may_overflow(offset, texts[offset] ?? "")) continue;
      tight.push({ offset, value: values[offset] as number, format: format_at(offset) });
    }
    add_narrow_texts(tight, numbers);
    return { ...view, numbers };
  }

  for (let offset = 0; offset < values.length; offset++) {
    const value = values[offset];
    if (typeof value === "string") {
      const error = (view.stringLocalIds?.[offset] ?? -1) >= 0;
      const format = format_at(offset);
      if (format.changesText && !error) texts[offset] = shownText(value, format);
      continue;
    }
    if (typeof value !== "number" || !Number.isFinite(value)) continue;

    const format = format_at(offset);
    const known = format.texts.get(value);
    if (known === undefined) {
      missing.push({ offset, value, format });
      request.add(value, format);
    } else {
      place({ offset, value, format }, known);
    }
  }

  for (const [index, shown] of request.read().entries()) {
    const cell = missing[index];
    if (cell === undefined) continue;

    keepNumberText(cell.format, cell.value, shown);
    place(cell, shown);
  }

  add_narrow_texts(tight, numbers);
  return { ...view, numbers };
}

/** Gives each General cell in `tight` its texts for one character up to all but one. */
function add_narrow_texts(tight: readonly NumberCell[], numbers: WindowNumbers): void {
  const request = new NumberTextRequest();
  const unknown = tight.filter(({ value, format }) => !format.narrow.has(value));
  for (const { value, format } of unknown) {
    for (let places = 1; places < GENERAL_PLACES; places++) request.add(value, format, places);
  }

  const shown = request.read();
  for (const [index, { value, format }] of unknown.entries()) {
    const first = index * (GENERAL_PLACES - 1);
    const texts = shown.slice(first, first + GENERAL_PLACES - 1).map(({ text }) => text);
    keepNarrowTexts(format, value, texts);
  }

  for (const { offset, value, format } of tight) {
    const texts = format.narrow.get(value);
    if (texts !== undefined) numbers.narrow.set(offset, texts);
  }
}
