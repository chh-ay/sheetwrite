/**
 * Tables after an edit that moves cells. The engine says where a table is and which columns
 * it has. The filter and sort rules of its file and the formulas of its columns are only in
 * the list of a `Sheet`, and go along with their columns.
 */
import { getEngine } from "../engine.js";
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, Sheet } from "../types/document.js";
import type { WorkbookTable, WorkbookTableXmlElement } from "../types/table.js";
import { remapWorkbookTableRuleColumns } from "../workbook-table.js";
import { rangeOf } from "./object-changes.js";

/** See `crates/document/src/table.rs`. */
export interface TableObject {
  readonly id: string;
  readonly name: string;
  readonly area: string;
  readonly hideHeader?: boolean;
  readonly totals?: boolean;
  readonly columns: readonly { readonly id: string; readonly name: string }[];
}

export type TableChange = { readonly type: "table"; readonly sheetId: SheetId } & (
  | { readonly put: TableObject }
  | { readonly remove: string }
);

function table_after(sheet: SheetId, object: TableObject, before?: WorkbookTable): WorkbookTable {
  const range = rangeOf(sheet, object.area);
  const own = new Map(before?.columns.map((column) => [column.id, column]));
  const columns = object.columns.map(({ id, name }) => {
    const column = own.get(id);
    return column?.name === name ? column : { ...column, id, name };
  });
  const flags = { headerRow: object.hideHeader !== true, totalsRow: object.totals === true };
  if (!before) return { id: object.id, name: object.name, range, columns, ...flags };

  const first = before.range.start.col;
  const start = range.start.col;
  const keeps_its_columns =
    start === first &&
    columns.length === before.columns.length &&
    columns.every((column, place) => column.id === before.columns[place]?.id);
  if (keeps_its_columns) return { ...before, range, columns, ...flags };

  const places = new Map(columns.map(({ id }, place) => [id, start + place]));
  const remap = (col: number): number | null =>
    places.get(before.columns[col - first]?.id ?? "") ?? null;
  const { autoFilter: _filter, sortState: _sort, ...rest } = before;

  return {
    ...rest,
    range,
    columns,
    ...flags,
    ...remapWorkbookTableRuleColumns(before, remap, start, range.end.col),
  };
}

/** The tables of the engine's list, in the order that they had. */
export function tablesAfter(
  sheet: SheetId,
  objects: readonly TableObject[],
  before: ReadonlyMap<string, WorkbookTable>,
): WorkbookTable[] {
  const order = new Map([...before.keys()].map((id, place) => [id, place]));
  const place_of = ({ id }: TableObject): number => order.get(id) ?? order.size;

  return objects
    .toSorted((one, other) => place_of(one) - place_of(other))
    .map((object) => table_after(sheet, object, before.get(object.id)));
}

export const tablesById = (sheets: readonly Sheet[]): Map<string, WorkbookTable> =>
  new Map(sheets.flatMap(({ tables }) => tables ?? []).map((table) => [table.id, table]));

/**
 * The formulas of columns that the file keeps, after columns got other names than in `before`.
 * Excel calls a file damaged when one names no column. This goes when the document owns these
 * formulas, with the move of tables to `Workbook` (XlsxFormats).
 */
export function renameInColumnFormulas(
  sheets: readonly Sheet[],
  before: ReadonlyMap<string, WorkbookTable>,
): void {
  const names = ({ columns }: WorkbookTable): string[] => columns.map(({ name }) => name);
  const all = sheets.flatMap(({ tables }) => tables ?? []);
  const renamed = all.filter((table) =>
    before.get(table.id)?.columns.some(({ name }, place) => name !== table.columns[place]?.name),
  );

  for (const table of all) {
    const follow = (kept: WorkbookTableXmlElement): WorkbookTableXmlElement => {
      const text = renamed.reduce((formula, own) => {
        const change = [names(before.get(own.id)!), names(own)] as const;
        const named = getEngine().renameStructuredReference(formula, own.name, ...change);
        // In its own table, a formula can leave the name of the table out.
        return own === table ? getEngine().renameStructuredReference(named, "", ...change) : named;
      }, `=${kept.text}`);
      return { ...kept, text: text.slice(1) };
    };
    table.columns = table.columns.map((column) => {
      const { calculatedColumnFormula: calculated, totalsRowFormula: total } = column;
      return {
        ...column,
        ...(calculated ? { calculatedColumnFormula: follow(calculated) } : {}),
        ...(total ? { totalsRowFormula: follow(total) } : {}),
      };
    });
  }
}

/**
 * The operations that restore tables which moving the cells back doesn't; `after` has the
 * tables that the edit left.
 */
export function tableRestores(
  undo: readonly TableChange[],
  before: ReadonlyMap<string, WorkbookTable>,
  after: ReadonlyMap<string, WorkbookTable>,
): DocumentOp[] {
  return undo.flatMap((change): DocumentOp[] => {
    const table = "put" in change ? before.get(change.put.id) : undefined;
    if (!table) return [];
    if (!after.has(table.id)) return [{ op: "addTable", table }];

    return [
      {
        op: "updateTable",
        sheet: change.sheetId,
        tableId: table.id,
        patch: {
          range: table.range,
          headerRow: table.headerRow,
          totalsRow: table.totalsRow,
          columns: table.columns,
          autoFilter: table.autoFilter ?? null,
          sortState: table.sortState ?? null,
        },
      },
    ];
  });
}
