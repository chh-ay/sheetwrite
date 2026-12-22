// The clipboard's plain text: rows of fields split by tabs, as spreadsheets
// write it. A file goes through the engine (`csv/`); a paste is small text that
// becomes strings here anyway and must work before any engine module loads.

import { cellScalarToText } from "./cell-input.js";
import type { CellScalar } from "./types/cell.js";
import { utf8ByteLength } from "./utf8.js";

const PASTE_MEGABYTES_MAX = 32;
const PASTE_ROWS_MAX = 1_048_576;
const PASTE_COLUMNS_MAX = 16_384;
const PASTE_CELLS_MAX = 4_194_304;

/** A paste larger than a paste may be; the message is what the user reads. */
export class PasteTooLargeError extends Error {
  override readonly name = "PasteTooLargeError";
}

/** Refuses text, HTML or JSON that is too large to parse. */
export function assertPasteBytes(text: string): void {
  const most = PASTE_MEGABYTES_MAX * 1024 * 1024;
  if (utf8ByteLength(text, most) > most) {
    throw new PasteTooLargeError(
      `this paste has more than ${PASTE_MEGABYTES_MAX} MB of text, the most a paste can have.`,
    );
  }
}

/**
 * The cells read once row `rows` (counting from 1) adds its `columns` cells
 * to the `cells` before it. Refuses a row that makes the paste too large.
 */
export function countPasteRow(rows: number, columns: number, cells: number): number {
  const total = cells + columns;
  for (const [count, most, unit] of [
    [rows, PASTE_ROWS_MAX, "rows"],
    [columns, PASTE_COLUMNS_MAX, "columns"],
    [total, PASTE_CELLS_MAX, "cells"],
  ] as const) {
    if (count > most) {
      throw new PasteTooLargeError(
        `this paste has ${count.toLocaleString("en-US")} ${unit}, and a paste can have at most ${most.toLocaleString("en-US")}.`,
      );
    }
  }
  return total;
}

// Text beginning with `=`, `+`, `-`, `@`, tab or carriage return gets a leading
// apostrophe wherever a copy hands text to another application, so
// "=cmd|..." cannot run as a formula there.
const INJECTION = /^[=+\-@\t\r]/;

export function neutralizeInjection(value: string): string {
  return INJECTION.test(value) ? `'${value}` : value;
}

/** The text of a copied block. */
export function rowsToTsv(rows: readonly (readonly CellScalar[])[]): string {
  const lines = rows.map((row) => {
    const line = row
      .map((value) => {
        if (typeof value !== "string") return cellScalarToText(value);
        const text = neutralizeInjection(value);
        return /["\t\r\n]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
      })
      .join("\t");
    // An empty line would read back as no row at the end of the text.
    return line === "" ? '""' : line;
  });
  return lines.join("\r\n");
}

const TAB = 0x09;
const LINE_FEED = 0x0a;
const CARRIAGE_RETURN = 0x0d;

/**
 * The rows of pasted text, by the rules CSV files are read with: a field may
 * be quoted and then hold tabs, line breaks and doubled quotes, and rows end
 * at CR, LF or CRLF.
 *
 * @throws {@link PasteTooLargeError}
 */
export function parseTsv(text: string): string[][] {
  assertPasteBytes(text);
  const rows: string[][] = [];
  let row: string[] = [];
  let cells = 0;
  let index = text.startsWith("\ufeff") ? 1 : 0;

  while (index < text.length) {
    let field = "";
    let is_open = text[index] === '"';
    if (is_open) index += 1;
    while (is_open) {
      const quote = text.indexOf('"', index);
      const end = quote < 0 ? text.length : quote;
      field += text.slice(index, end);
      const is_doubled = text[end + 1] === '"';
      if (is_doubled) field += '"';
      index = Math.min(text.length, end + (is_doubled ? 2 : 1));
      is_open = is_doubled;
    }

    let end = index;
    let code = text.charCodeAt(end);
    while (end < text.length && code !== TAB && code !== LINE_FEED && code !== CARRIAGE_RETURN) {
      end += 1;
      code = text.charCodeAt(end);
    }
    row.push(field + text.slice(index, end));
    index = end + 1;

    if (code === TAB) {
      if (row.length > PASTE_COLUMNS_MAX) countPasteRow(rows.length + 1, row.length, cells);
      if (index === text.length) row.push("");
      else continue;
    }
    if (code === CARRIAGE_RETURN && text.charCodeAt(index) === LINE_FEED) index += 1;
    cells = countPasteRow(rows.length + 1, row.length, cells);
    rows.push(row);
    row = [];
  }
  return rows;
}
