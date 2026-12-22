// Gives a window that is ready to paint the texts of its numbers. The painter
// and the paint worker only read them, so neither calls the engine.

import {
  keepNarrowTexts,
  keepNumberText,
  limitNumberTexts,
  numberFormatTexts,
  NumberTextRequest,
  type NumberFormatTexts,
} from "./number-texts.js";
import type { Column } from "./types/cell.js";
import type { PaintedWindow, VisibleWindowView, WindowNumbers } from "./types/store.js";

/** A digit's width against its font size, more than any common font has. */
const WIDEST_DIGIT_EM = 0.75;

/** What a column loses to the text's padding at zoom 1, in CSS pixels. */
const TEXT_PADDING_PX = 12;

/** The characters General fills when its cell is wide enough. */
const GENERAL_PLACES = 11;

/** A missing cell of the window and where its text goes. */
interface Missing {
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
  limitNumberTexts();
  const { values, styleIds: style_ids, styles, cols } = view;
  const texts = new Array<string | undefined>(values.length);
  const colors = new Uint8Array(values.length);
  const numbers: WindowNumbers = { texts, colors, narrow: new Map() };

  const formats = new Map<number, NumberFormatTexts>();
  const format_at = (offset: number): NumberFormatTexts => {
    const position = offset % cols.length;
    const style_id = style_ids[offset] ?? 0;
    const key = position * (styles.length + 1) + style_id;
    let format = formats.get(key);
    if (format === undefined) {
      const column = columns[cols[position] ?? -1];
      format = numberFormatTexts(
        styles[style_id]?.numberFormat ?? column?.cellStyle?.numberFormat ?? column?.numberFormat,
        column?.numberLocale,
      );
      formats.set(key, format);
    }

    return format;
  };

  const may_overflow = (offset: number, text: string): boolean => {
    const column = columns[cols[offset % cols.length] ?? -1];
    const style = styles[style_ids[offset] ?? 0];
    const size = style?.fontSize ?? column?.cellStyle?.fontSize;
    const digit = WIDEST_DIGIT_EM * (size === undefined ? font_px : size * zoom);
    return text.length * digit > (column?.width ?? 0) - TEXT_PADDING_PX * zoom;
  };

  const missing: Missing[] = [];
  const request = new NumberTextRequest();
  const tight: Missing[] = [];
  const place = (offset: number, value: number, format: NumberFormatTexts): boolean => {
    const shown = format.texts.get(value);
    if (shown === undefined) return false;

    texts[offset] = shown.text;
    colors[offset] = shown.color;
    if (format.code === "" && may_overflow(offset, shown.text)) {
      tight.push({ offset, value, format });
    }
    return true;
  };

  for (let offset = 0; offset < values.length; offset++) {
    const value = values[offset];
    if (typeof value !== "number") continue;
    if (!Number.isFinite(value)) {
      texts[offset] = String(value);
      continue;
    }

    const format = format_at(offset);
    if (!place(offset, value, format)) {
      missing.push({ offset, value, format });
      request.add(value, format);
    }
  }

  const shown = request.read();
  for (const [index, cell] of missing.entries()) {
    const text = shown[index];
    if (text === undefined) continue;

    keepNumberText(cell.format, cell.value, text);
    place(cell.offset, cell.value, cell.format);
  }

  add_narrow_texts(tight, numbers);
  return { ...view, numbers };
}

/** Gives each General cell in `tight` its texts for one character up to all but one. */
function add_narrow_texts(tight: readonly Missing[], numbers: WindowNumbers): void {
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
