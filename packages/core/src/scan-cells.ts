import { cellScalarToText } from "./cell-input.js";
import { CellLooks } from "./cell-look.js";
import {
  type FindScanOptions,
  findsFilledDate,
  formattedNumberText,
  isFilledText,
} from "./find-formatted-texts.js";
import { findMatcher } from "./search-replace.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import type { CellScalar } from "./types/cell.js";
import type { CellAddress, SheetId } from "./types/coordinates.js";
import type { Sheet } from "./types/document.js";
import type { Store } from "./types/store.js";

/** A cell's value as the engine's search reads it: numbers with all digits, never an exponent. */
function searched_text(value: CellScalar): string {
  const text = cellScalarToText(value);
  if (typeof value !== "number") return text;

  const [, sign = "", whole = "", fraction = "", exponent] =
    /^(-?)(\d+)(?:\.(\d+))?e([+-]\d+)$/u.exec(text) ?? [];
  if (exponent === undefined) return text;

  const digits = whole + fraction;
  const point = whole.length + Number(exponent);
  return point <= 0
    ? `${sign}0.${"0".repeat(-point)}${digits}`
    : `${sign}${digits.padEnd(point, "0")}`;
}

/**
 * Row-major `[row, col, ...]` pairs of the cells whose text matches, as the
 * engine's search returns them. It reads the whole sheet in JavaScript, for a
 * store without the engine and until the engine's search code has loaded.
 *
 * `reads_formats` compares a number in a number format by the text it shows.
 */
export function scanCells(
  store: Store,
  sheet: Sheet,
  query: string,
  opts: FindScanOptions,
  reads_formats: boolean,
): Uint32Array {
  const cols = opts.columns
    ? [...opts.columns].sort((left, right) => left - right)
    : sheet.columns.map((_, i) => i);
  if (query === "" || sheet.rowCount === 0 || cols.length === 0) return new Uint32Array(0);

  const look_in = opts.lookIn === "values" ? "values" : "formulas";
  const matches = findMatcher(query, opts);
  const finds_filled = findsFilledDate(query, opts);
  const pairs: number[] = [];

  // Matches are data addresses. A custom store's visible window can follow its
  // own sort or filter, so read canonical data rows when the store offers them.
  const rows = { start: 0, end: sheet.rowCount };
  const view =
    store.getDataWindow?.(sheet.id, rows, cols) ?? store.getVisibleWindow(sheet.id, rows, cols);
  const n = cols.length;
  const looks = new CellLooks();

  for (let r = 0; r < sheet.rowCount; r++) {
    for (let c = 0; c < n; c++) {
      const index = r * n + c;
      const v = view.values[index];
      if (v === null || v === undefined || v === "") continue;

      const col = cols[c]!;
      const column = sheet.columns[col];
      const formula =
        look_in === "formulas" ? store.getFormula({ sheet: sheet.id, row: r, col }) : null;
      const shown = reads_formats
        ? formattedNumberText(
            v,
            looks.of(column, view.styles[view.styleIds[index] ?? 0]).numberFormat,
            column?.numberLocale,
            look_in,
          )
        : null;

      // A date Excel fills with `#` is found only by a query of `#`.
      const found =
        formula === null && shown !== null && isFilledText(shown)
          ? finds_filled
          : matches(formula ?? shown ?? searched_text(v));
      if (found) pairs.push(r, col);
    }
  }

  return Uint32Array.from(pairs);
}

/**
 * The cells of `store` that match, from its engine's search, or from
 * {@link scanCells} until the engine's search code has loaded.
 */
export function searchStore(
  store: Store,
  engine: StoreDataEngine,
  sheet: SheetId,
  query: string,
  opts: FindScanOptions,
): Uint32Array {
  if (engine.askForSearchCode()) return engine.searchCellsFlat(sheet, query, opts);

  engine.requireCompleteQuery(sheet);
  return scanCells(store, engine.sheets.sheetMeta(sheet), query, opts, false);
}

/** The addresses of `[row, col, ...]` pairs on `sheet`. */
export function cellAddresses(sheet: SheetId, pairs: Uint32Array): CellAddress[] {
  const addresses: CellAddress[] = [];
  for (let i = 0; i + 1 < pairs.length; i += 2) {
    addresses.push({ sheet, row: pairs[i]!, col: pairs[i + 1]! });
  }

  return addresses;
}
