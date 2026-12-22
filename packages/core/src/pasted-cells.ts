// What cells copied from elsewhere write: their texts are read as typed input,
// all of a block in one engine call.

import { PastedEntries } from "./cell-input.js";
import { CellTexts } from "./cell-texts.js";
import type { CellStyle, CellValue } from "./types/cell.js";
import type { Sheet } from "./types/document.js";

/** What a single paste target cell should become, or `null` to skip it. */
export interface CellWrite {
  value: CellValue;
  style?: CellStyle;
  /**
   * The source marks the cell as text, as Excel's Text format does, so it
   * pastes as text and not as a typed entry.
   */
  text?: true;
}

/** One style object per number format a paste gives, so a block's cells share it. */
const format_styles = new Map<string, CellStyle>();

function format_style(number_format: string): CellStyle {
  let style = format_styles.get(number_format);
  if (style === undefined) {
    style = { numberFormat: number_format };
    format_styles.set(number_format, style);
  }
  return style;
}

type ColumnFormat = Sheet["columns"][number]["type"];

/** The writes of cells from elsewhere, whose texts are read as typed input all at once. */
export class ExternalWrites {
  private readonly entries: PastedEntries;

  constructor(private readonly texts: CellTexts) {
    this.entries = new PastedEntries(texts);
  }

  /**
   * The write of the text at `index` in a column of `type`: a formula is
   * stored as its text and never runs, and in a `general` column a number gets
   * the format Excel's General gives it (`12%` in `0%`).
   */
  at(index: number, type: ColumnFormat): CellWrite {
    const entry = this.entries.at(index, type);
    const { value, numberFormat: number_format } = entry;
    if (value.kind === "formula") {
      return { value: { kind: "literal", value: this.texts.at(index) } };
    }

    // A paste reads many cells; the entry is the write when it has no format.
    return number_format === undefined ? entry : { value, style: format_style(number_format) };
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
   * The write of one cell in a column of `type`. Its formula or text is
   * re-read as typed input, so an external formula lands as inert text; other
   * values keep their kind. Undefined past the end of a short row.
   */
  at(row: number, col: number, type: ColumnFormat): CellWrite | undefined {
    const cell = this.rows[row]?.[col];
    // Excel pastes a cell in its Text format as the text it holds.
    if (cell === undefined || cell.text) return cell;
    if (external_source(cell) === null) return { value: cell.value, style: cell.style };

    const read = this.writes.at((this.row_starts[row] ?? 0) + col, type);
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

/**
 * The type a pasted cell is read for: its column's, or `general` past the
 * sheet's columns, which the paste adds as `general` columns.
 */
export function pastedColumnType(sheet: Sheet, col: number): ColumnFormat {
  return sheet.columns[col]?.type ?? "general";
}
