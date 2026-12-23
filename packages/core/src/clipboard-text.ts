// The clipboard's plain text: rows of fields split by tabs, as spreadsheets
// write it. A file goes through the engine (`csv/`); a paste is small text that
// becomes strings here anyway and must work before any engine module loads.

import { cellScalarToText } from "./cell-input.js";
import { CellTexts } from "./cell-texts.js";
import { errorMessage, type SheetwriteErrorMessage } from "./error-text.js";
import type { CellScalar } from "./types/cell.js";
import { utf8ByteLength } from "./utf8.js";

const PASTE_MEGABYTES_MAX = 32;
const PASTE_ROWS_MAX = 1_048_576;
const PASTE_COLUMNS_MAX = 16_384;
const PASTE_CELLS_MAX = 4_194_304;

/** What a UTF-16 unit takes in UTF-8 at most. */
const UTF8_BYTES_PER_UNIT_MAX = 3;

/** A paste larger than a paste may be; the message is what the user reads. */
export class PasteTooLargeError extends Error {
  override readonly name = "PasteTooLargeError";

  constructor(message: SheetwriteErrorMessage) {
    super(message.text);
  }
}

/** Refuses text, HTML or JSON that is too large to parse. */
export function assertPasteBytes(text: string): void {
  const most = PASTE_MEGABYTES_MAX * 1024 * 1024;
  // Counting reads the whole text, and most texts can't be that long.
  const may_be_too_large = text.length * UTF8_BYTES_PER_UNIT_MAX > most;
  if (may_be_too_large && utf8ByteLength(text, most) > most) {
    throw new PasteTooLargeError(
      errorMessage(
        "paste-has-too-much-text",
        `this paste has more than ${PASTE_MEGABYTES_MAX} MB of text, the most a paste can have.`,
      ),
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
        errorMessage(
          "paste-has-too-many-cells",
          `this paste has ${count.toLocaleString("en-US")} ${unit}, and a paste can have at most ${most.toLocaleString("en-US")}.`,
        ),
      );
    }
  }

  return total;
}

/** The text of a copied block; text cells are copied exactly as they are. */
export function rowsToTsv(rows: readonly (readonly CellScalar[])[]): string {
  const lines = rows.map((row) => {
    const line = row
      .map((value) => {
        const text = cellScalarToText(value);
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
const SPACE = 0x20;
const QUOTE = 0x22;

/** The cells of pasted text, row by row. */
export class PastedText {
  private constructor(
    readonly cells: CellTexts,
    /** The first cell of each row, and one past the last cell. */
    private readonly row_starts: readonly number[],
  ) {}

  /**
   * Cuts pasted text into cells, by the rules CSV files are read with: a field
   * may be quoted and then hold tabs, line breaks and doubled quotes, and rows
   * end at CR, LF or CRLF.
   *
   * @throws {@link PasteTooLargeError}
   */
  static read(text: string): PastedText {
    assertPasteBytes(text);
    const spans = new SpanList();
    const row_starts = [0];
    // Quoted fields lose their quotes, so their cells come from a list instead.
    const fields: string[] | null = text.includes('"') ? [] : null;
    let row_start = 0;
    let index = text.startsWith("\ufeff") ? 1 : 0;

    while (index < text.length) {
      let quoted = "";
      if (fields !== null && text.charCodeAt(index) === QUOTE) {
        const field = read_quoted(text, index);
        quoted = field.content;
        index = field.end;
      }

      let end = index;
      let code = text.charCodeAt(end);
      // Every sign that ends a cell is below the space. NaN is past the text.
      while (code >= SPACE || (code !== TAB && code !== LINE_FEED && code !== CARRIAGE_RETURN)) {
        if (end === text.length) break;
        end += 1;
        code = text.charCodeAt(end);
      }

      spans.push(index, end);
      fields?.push(quoted + text.slice(index, end));
      index = end + 1;

      if (code === TAB) {
        const columns = spans.count - row_start;
        if (columns > PASTE_COLUMNS_MAX) countPasteRow(row_starts.length, columns, row_start);
        if (index < text.length) continue;

        spans.push(text.length, text.length);
        fields?.push("");
      }

      if (code === CARRIAGE_RETURN && text.charCodeAt(index) === LINE_FEED) index += 1;
      countPasteRow(row_starts.length, spans.count - row_start, row_start);
      row_start = spans.count;
      row_starts.push(row_start);
    }

    const cells = fields === null ? new CellTexts(text, spans.take()) : CellTexts.from(fields);
    return new PastedText(cells, row_starts);
  }

  get rowCount(): number {
    return this.row_starts.length - 1;
  }

  widthAt(row: number): number {
    return this.indexOf(row + 1, 0) - this.indexOf(row, 0);
  }

  /** The place in {@link cells} of a row's cell. */
  indexOf(row: number, col: number): number {
    return (this.row_starts[row] ?? 0) + col;
  }
}

/** What a quoted field that starts at `start` holds, and where it ends. */
function read_quoted(text: string, start: number): { content: string; end: number } {
  let content = "";
  let index = start + 1;
  for (;;) {
    const quote = text.indexOf('"', index);
    if (quote < 0) return { content: content + text.slice(index), end: text.length };

    content += text.slice(index, quote);
    if (text.charCodeAt(quote + 1) !== QUOTE) return { content, end: quote + 1 };

    content += '"';
    index = quote + 2;
  }
}

/** Starts and ends in a typed array that grows, since only the text's end tells how many. */
class SpanList {
  private spans = new Uint32Array(1024);
  count = 0;

  push(start: number, end: number): void {
    if (2 * this.count === this.spans.length) {
      const grown = new Uint32Array(2 * this.spans.length);
      grown.set(this.spans);
      this.spans = grown;
    }

    this.spans[2 * this.count] = start;
    this.spans[2 * this.count + 1] = end;
    this.count += 1;
  }

  take(): Uint32Array {
    return this.spans.subarray(0, 2 * this.count);
  }
}
