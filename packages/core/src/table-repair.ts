import { mapPredicateFormulas } from "./conditional-format.js";
import { availableEngine } from "./engine.js";
import type {
  CellBlock,
  NamedRangeSnapshot,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
} from "./types/document.js";
import type { WorkbookTable, WorkbookTableXmlElement } from "./types/table.js";
import { mapValidationFormulas } from "./validation-rule.js";
import { type DocumentValidationError, invalid } from "./validation-schema.js";
import { tableHasDataRow } from "./workbook-table.js";

interface RenamedTable {
  sheet: SheetSnapshot;
  table: WorkbookTable;
  before: string[];
  after: string[];
}

/** Without those that lost all rows of data, which Sheetwrite 0.8.1 let people delete. */
export function tablesWithData(
  tables: readonly WorkbookTable[] | undefined,
  path: string,
  repairs: DocumentValidationError[],
): WorkbookTable[] | undefined {
  return tables?.filter((table, index) => {
    if (tableHasDataRow(table)) return true;

    const problem = `Table ${table.name} had no row for data, so its cells are an ordinary range now`;
    invalid(repairs, `${path}.tables[${index}]`, problem);
    return false;
  });
}

/**
 * Gives each table of a saved workbook the column names that its header cells show, and
 * has the formulas follow. Until 0.9.0 a typed header didn't rename its column, and
 * Excel calls such a file damaged. Changes `sheets`, whose tables and lists of cells
 * are copies already, and returns the rest of the workbook.
 */
export function nameColumnsByHeaders(
  workbook: WorkbookSnapshot["workbook"],
  sheets: readonly SheetSnapshot[],
  repairs: DocumentValidationError[],
): WorkbookSnapshot["workbook"] {
  const renamed: RenamedTable[] = [];
  for (const [index, sheet] of sheets.entries()) {
    for (const table of sheet.tables ?? []) {
      const before = table.columns.map(({ name }) => name);
      if (!table.headerRow || !name_columns(sheet, table, `sheets[${index}]`, repairs)) continue;

      renamed.push({ sheet, table, before, after: table.columns.map(({ name }) => name) });
    }
  }
  if (renamed.length === 0) return workbook;

  for (const sheet of sheets) rename_in_sheet(sheet, renamed);
  const rename_in_name = (name: NamedRangeSnapshot): NamedRangeSnapshot =>
    name.formula === undefined ? name : { ...name, formula: with_new_names(name.formula, renamed) };
  const { namedRanges: names } = workbook;
  return names ? { ...workbook, namedRanges: names.map(rename_in_name) } : workbook;
}

/** Whether a column has another name afterwards. */
function name_columns(
  sheet: SheetSnapshot,
  table: WorkbookTable,
  path: string,
  repairs: DocumentValidationError[],
): boolean {
  const { row, col } = table.range.start;
  const positions: number[] = [];
  const texts: string[] = [];
  const numbers: number[] = [];
  for (const [position, column] of table.columns.entries()) {
    const value = cell_at(sheet, row, col + position)?.value;
    const shown = value?.kind === "literal" ? value.value : null;
    if (shown === column.name) continue;

    if (shown === null || shown === "") {
      put_text(sheet, row, col + position, column.name);
      const problem = `The header of column ${column.name} in table ${table.name} held no text and shows its name now`;
      invalid(repairs, `${path}.tables`, problem);
      continue;
    }

    positions.push(position);
    texts.push(typeof shown === "boolean" ? String(shown).toUpperCase() : String(shown));
    numbers.push(typeof shown === "number" ? shown : Number.NaN);
  }
  if (positions.length === 0) return false;

  const before = table.columns.map(({ name }) => name);
  const names = availableEngine().namesFromHeaders(
    before,
    Uint32Array.from(positions),
    texts,
    Float64Array.from(numbers),
  );
  if (!names) return false;

  for (const position of positions) {
    const name = names[position]!;
    table.columns[position]!.name = name;
    put_text(sheet, row, col + position, name);
    const problem = `Column ${before[position]} of table ${table.name} is called ${name} now, as its header cell says`;
    invalid(repairs, `${path}.tables`, problem);
  }
  return true;
}

function rename_in_sheet(sheet: SheetSnapshot, renamed: readonly RenamedTable[]): void {
  const rename = (formula: string): string => with_new_names(formula, renamed);
  for (const block of sheet.cells) {
    for (const [index, cell] of block.cells.entries()) {
      if (cell.value.kind !== "formula") continue;

      const row = block.startRow + cell.rowOffset;
      const col = block.startCol + cell.colOffset;
      const around = renamed.find(
        ({ sheet: own, table: { range } }) =>
          own === sheet &&
          range.start.row <= row &&
          row <= range.end.row &&
          range.start.col <= col &&
          col <= range.end.col,
      );
      const src = with_new_names(cell.value.src, renamed, around);
      if (src !== cell.value.src) block.cells[index] = { ...cell, value: { kind: "formula", src } };
    }
  }

  sheet.conditionalFormats = sheet.conditionalFormats?.map((rule) => ({
    ...rule,
    when: mapPredicateFormulas(rule.when, rename),
  }));
  sheet.validationRules = sheet.validationRules?.map((rule) => ({
    ...rule,
    condition: mapValidationFormulas(rule.condition, rename),
  }));
  if (!sheet.conditionalFormats) delete sheet.conditionalFormats;
  if (!sheet.validationRules) delete sheet.validationRules;

  for (const table of sheet.tables ?? []) {
    const own = renamed.find((other) => other.table === table);
    const rename_rule = (rule: WorkbookTableXmlElement): WorkbookTableXmlElement => ({
      ...rule,
      text: with_new_names(`=${rule.text}`, renamed, own).slice(1),
    });
    for (const column of table.columns) {
      if (column.calculatedColumnFormula) {
        column.calculatedColumnFormula = rename_rule(column.calculatedColumnFormula);
      }
      if (column.totalsRowFormula) column.totalsRowFormula = rename_rule(column.totalsRowFormula);
    }
  }
}

/** A formula in the table `around` can name its columns without the table. */
function with_new_names(
  formula: string,
  renamed: readonly RenamedTable[],
  around?: RenamedTable,
): string {
  if (!formula.includes("[")) return formula;

  return renamed.reduce(
    (text, own) =>
      availableEngine().renameTableColumns(
        text,
        own.table.name,
        own.before,
        own.after,
        own === around,
      ),
    formula,
  );
}

function cell_at(sheet: SheetSnapshot, row: number, col: number): SnapshotCell | undefined {
  const block = block_at(sheet, row, col);
  const cell = block?.cells[place_in(block, row, col)];
  return block && cell && is_at(block, cell, row, col) ? cell : undefined;
}

/** Keeps the style of the cell. */
function put_text(sheet: SheetSnapshot, row: number, col: number, text: string): void {
  let block = block_at(sheet, row, col);
  if (!block) {
    block = { startRow: row, startCol: col, rowCount: 1, colCount: 1, cells: [] };
    sheet.cells.push(block);
  }

  const place = place_in(block, row, col);
  const before = block.cells[place];
  const is_there = before !== undefined && is_at(block, before, row, col);
  const cell: SnapshotCell = {
    rowOffset: row - block.startRow,
    colOffset: col - block.startCol,
    value: { kind: "literal", value: text },
    ...(is_there && before.style !== undefined ? { style: before.style } : {}),
  };
  block.cells.splice(place, is_there ? 1 : 0, cell);
}

/** Of two blocks over one cell, the later one counts. */
function block_at(sheet: SheetSnapshot, row: number, col: number): CellBlock | undefined {
  return sheet.cells.findLast(
    ({ startRow, startCol, rowCount, colCount }) =>
      startRow <= row && row < startRow + rowCount && startCol <= col && col < startCol + colCount,
  );
}

/** Where the cell is in the sorted list, or belongs. */
function place_in(block: CellBlock, row: number, col: number): number {
  const position = ({ rowOffset, colOffset }: SnapshotCell): number =>
    rowOffset * block.colCount + colOffset;
  const wanted = (row - block.startRow) * block.colCount + (col - block.startCol);

  let low = 0;
  let high = block.cells.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (position(block.cells[middle]!) < wanted) low = middle + 1;
    else high = middle;
  }
  return low;
}

function is_at(block: CellBlock, cell: SnapshotCell, row: number, col: number): boolean {
  return block.startRow + cell.rowOffset === row && block.startCol + cell.colOffset === col;
}
