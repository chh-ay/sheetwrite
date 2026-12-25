/**
 * Tables after an edit that moves cells. The engine says where a table is and which columns
 * it has. The filter and sort rules of its file and the formulas of its columns are only in
 * the list of a `Sheet`, and go along with their columns.
 */
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, Sheet } from "../types/document.js";
import type { WorkbookTable } from "../types/table.js";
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
