// What cells copied from elsewhere write: their texts are read as typed input,
// all of a block in one engine call.

import { entryStyle } from "./cell-entry.js";
import { type EntryColumn, PastedEntries } from "./cell-input.js";
import { CellTexts } from "./cell-texts.js";
import type { CellFormats } from "./data-window-reads.js";
import type { CellValue } from "./types/cell.js";
import type { Sheet } from "./types/document.js";
import type { PaintedStyle } from "./types/painted-style.js";
import type { Style } from "./types/style.js";

/** What a single paste target cell should become, or `null` to skip it. */
export interface CellWrite {
  value: CellValue;
  /** The cell's new format; `null` for none of its own. */
  style?: Style | null;
  /**
   * The source marks the cell as text, as Excel's Text format does, so it
   * pastes as text and not as a typed entry.
   */
  text?: true;
}

/** One style object per number format a paste gives, so a block's cells share it. */
const format_styles = new Map<string, Style>();

function format_style(number_format: string): Style {
  let style = format_styles.get(number_format);
  if (style === undefined) {
    style = { numberFormat: { code: number_format } };
    format_styles.set(number_format, style);
  }
  return style;
}

/** The writes of cells from elsewhere, whose texts are read as typed input all at once. */
export class ExternalWrites {
  private readonly entries: PastedEntries;

  constructor(private readonly texts: CellTexts) {
    this.entries = new PastedEntries(texts);
  }

  /**
   * What the text at `index` enters in a cell of `column` that shows
   * `target_format`: a formula is stored as its text and never runs, a number
   * gets the format Excel's General gives it (`12%` in `0%`), and in the Text
   * format every text stays one.
   */
  read(
    index: number,
    column: EntryColumn,
    target_format?: string,
  ): { value: CellValue; numberFormat?: string } {
    const entry = this.entries.at(index, column, target_format);
    return entry.value.kind === "formula"
      ? { value: { kind: "literal", value: this.texts.at(index) } }
      : entry;
  }

  /** The write of the text at `index` in a cell that takes over no format. */
  at(index: number, column: EntryColumn): CellWrite {
    const entry = this.read(index, column);
    const { value, numberFormat: number_format } = entry;
    // A paste reads many cells; the entry is the write when it has no format.
    return number_format === undefined ? entry : { value, style: format_style(number_format) };
  }
}

/** The writes of plain text, which lands as if typed: a cell keeps its own format. */
export class PlainTextWrites {
  private readonly writes: ExternalWrites;
  /** By look and entry format, so that a block's cells share their styles. */
  private readonly styles = new Map<PaintedStyle, Map<string, Style | undefined>>();

  constructor(
    texts: CellTexts,
    private readonly sheet: Sheet,
    private readonly formats: CellFormats,
    private readonly plain: Style | undefined,
  ) {
    this.writes = new ExternalWrites(texts);
  }

  /** The write of the text at `index` in the sheet's cell at `row` and `col`. */
  at(index: number, row: number, col: number): CellWrite {
    const { own, look } = this.formats.at(row, col);
    const column = pastedColumn(this.sheet, col);
    const read = this.writes.read(index, column, look.numberFormat);
    const { value, numberFormat: format } = read;
    if (format === undefined) return { value, style: own };

    let by_format = this.styles.get(look);
    if (by_format === undefined) this.styles.set(look, (by_format = new Map()));
    if (!by_format.has(format)) {
      by_format.set(format, entryStyle(own, look, this.sheet.columns[col], this.plain, format));
    }
    return { value, style: by_format.get(format) ?? own };
  }
}

/** The cells of another grid or an HTML table, with the writes of their texts. */
export class ExternalCells {
  private readonly row_starts: readonly number[];
  private readonly writes: ExternalWrites;

  constructor(private readonly rows: readonly (readonly CellWrite[])[]) {
    const texts: string[] = [];
    this.row_starts = rows.map((row) => {
      const start = texts.length;
      for (const cell of row) texts.push(external_source(cell) ?? "");
      return start;
    });
    this.writes = new ExternalWrites(CellTexts.from(texts));
  }

  /**
   * The write of one cell in `column`. Its formula or text is
   * re-read as typed input, so an external formula lands as inert text; other
   * values keep their kind. Undefined past the end of a short row.
   */
  at(row: number, col: number, column: EntryColumn): CellWrite | undefined {
    const cell = this.rows[row]?.[col];
    // Excel pastes a cell in its Text format as the text it holds.
    if (cell === undefined || cell.text) return cell;
    if (external_source(cell) === null) return { value: cell.value, style: cell.style };

    const read = this.writes.at((this.row_starts[row] ?? 0) + col, column);
    const style =
      read.style && cell.style?.numberFormat === undefined
        ? { ...cell.style, ...read.style }
        : cell.style;
    return { value: read.value, style };
  }
}

/** The text a cell from elsewhere is read from; null when its value stays. */
function external_source({ value }: CellWrite): string | null {
  if (value.kind === "formula") return value.src;
  return value.kind === "literal" && typeof value.value === "string" ? value.value : null;
}

const ADDED_COLUMN: EntryColumn = {};

/**
 * The column a pasted cell is read for; past the sheet's columns the paste
 * adds ones without a format.
 */
export function pastedColumn(sheet: Sheet, col: number): EntryColumn {
  return sheet.columns[col] ?? ADDED_COLUMN;
}
