// Really wanted: `Workbook::edit` with `setObject` and `removeObject` for each object of the data model.

import type { CellStore, ExcelModelTables } from "@sheetwrite/wasm";

import { availableEngine } from "../engine.js";
import type {
  DataModel,
  RelationshipStatus,
  TableColumnRef,
  TableRelationship,
} from "../types/data-model.js";

/** A table of the workbook that Excel's model has, by its name there. */
export interface SlopModelTable {
  readonly id: string;
  readonly name: string;
  readonly excelName: string;
  /** Without the calculated ones. */
  readonly columns: readonly { readonly id: string; readonly name: string }[];
  /** What the sheet's columns were called when the file was opened. */
  readonly namesAtOpening?: readonly string[];
}

/** The tables as the engine takes them. Somebody has to free them. */
export function slopEngineTables(tables: readonly SlopModelTable[]): ExcelModelTables {
  const known = new (availableEngine().ExcelModelTables)();
  for (const { id, name, excelName, columns, namesAtOpening = [] } of tables) {
    const ids = columns.map((column) => column.id);
    const names = columns.map((column) => column.name);
    // What names a table without a usable ID is told as a problem.
    known.add(id, name, excelName, ids, names, [...namesAtOpening]);
  }
  return known;
}

const slop_column = ({ table, column }: TableColumnRef) => ({ tableId: table, columnId: column });

const slop_relationship = ({ id, from, to, active }: TableRelationship) => ({
  id,
  foreignKey: slop_column(from),
  primaryKey: slop_column(to),
  ...(active === false ? { inactive: true } : {}),
});

/** Each object as the document reads it, by its type and ID. */
function slop_objects(
  model: DataModel | undefined,
  date_keys: readonly TableColumnRef[],
): Map<string, { type: string; id: string; put: object }> {
  const objects = new Map<string, { type: string; id: string; put: object }>();
  const add = (type: string, id: string, put: object) =>
    objects.set(`${type} ${id}`, { type, id, put });
  // No person made this mark, so it must never be saved. It goes when the engine knows the number
  // formats of whole columns, which comes with the sheets' settings.
  for (const key of date_keys) add("dateTable", key.table, slop_column(key));
  for (const mark of model?.dateTables ?? []) add("dateTable", mark.table, slop_column(mark));
  for (const one of model?.relationships ?? []) add("relationship", one.id, slop_relationship(one));
  for (const [position, measure] of (model?.measures ?? []).entries()) {
    const { id, name, table, formula } = measure;
    add("measure", id, { id, name, tableId: table, formula, position });
  }
  for (const [position, column] of (model?.calculatedColumns ?? []).entries()) {
    const { id, name, table, formula } = column;
    add("calculatedColumn", id, { id, name, tableId: table, formula, position });
  }
  for (const { id, name, table, levels } of model?.hierarchies ?? []) {
    add("hierarchy", id, { id, name, tableId: table, levels });
  }
  return objects;
}

/** The objects of `model` as changes for the document. */
export function slopModelChanges(model: DataModel | undefined): string {
  return JSON.stringify(
    [...slop_objects(model, []).values()].map(({ type, put }) => ({ type, put })),
  );
}

interface SlopColumn {
  tableId: string;
  columnId: string;
}

type SlopObject = SlopColumn & {
  id: string;
  name: string;
  formula: string;
  position: number;
  levels: string[];
  foreignKey: SlopColumn;
  primaryKey: SlopColumn;
  inactive?: boolean;
};

/** The way back from `slopModelChanges`. */
export function slopModelOf(changes: string): DataModel {
  const objects = JSON.parse(changes) as { type: string; put: SlopObject }[];
  const all = (type: string) => objects.filter((one) => one.type === type).map(({ put }) => put);
  const column = ({ tableId, columnId }: SlopColumn) => ({ table: tableId, column: columnId });
  const formulas = (type: string) =>
    all(type)
      .sort((one, other) => one.position - other.position)
      .map(({ id, name, tableId, formula }) => ({ id, name, table: tableId, formula }));
  const lists = {
    measures: formulas("measure"),
    calculatedColumns: formulas("calculatedColumn"),
    dateTables: all("dateTable").map(column),
    hierarchies: all("hierarchy").map(({ id, name, tableId, levels }) => ({
      id,
      name,
      table: tableId,
      levels,
    })),
  };
  return {
    relationships: all("relationship").map(({ id, foreignKey, primaryKey, inactive }) => ({
      id,
      from: column(foreignKey),
      to: column(primaryKey),
      ...(inactive ? { active: false } : {}),
    })),
    ...Object.fromEntries(Object.entries(lists).filter(([, list]) => list.length > 0)),
  };
}

/** Sends the document what changed since the last model. */
export class SlopDataModel {
  private sent = new Map<string, string>();

  /** False when the document refuses the model; it then keeps the last one. */
  send(
    wasm: CellStore,
    model: DataModel | undefined,
    date_keys: readonly TableColumnRef[],
  ): boolean {
    const objects = slop_objects(model, date_keys);
    const next = new Map([...objects].map(([key, { put }]) => [key, JSON.stringify(put)]));
    const changes: object[] = [];
    for (const [key, { type, put }] of objects) {
      if (this.sent.get(key) !== next.get(key)) changes.push({ type, put });
    }
    for (const key of this.sent.keys()) {
      if (next.has(key)) continue;
      const [type = ""] = key.split(" ", 1);
      changes.push({ type, remove: key.slice(type.length + 1) });
    }
    if (changes.length > 0) {
      const answer = JSON.parse(wasm.changeObjects(JSON.stringify(changes), false)) as object;
      if ("refused" in answer) return false;
    }
    this.sent = next;
    return true;
  }
}

/** Undefined while the module for it isn't loaded. */
export function slop_relationship_status(
  wasm: CellStore,
  relationship: TableRelationship,
): RelationshipStatus | undefined {
  const text = wasm.checkRelationship(JSON.stringify(slop_relationship(relationship)));
  if (text === undefined) return undefined;
  const answer = JSON.parse(text) as { unmatched: number } | { problem: string; rows: number[] };
  if ("unmatched" in answer) return { status: "ok", unmatched: answer.unmatched };
  const [first = 0, second = 0] = answer.rows;
  switch (answer.problem) {
    case "missing-table":
      return { status: "missingTable" };
    case "missing-column":
      return { status: "missingColumn" };
    case "primary-key-type":
      return { status: "typeMismatch", side: "to", row: first };
    case "foreign-key-type":
      return { status: "typeMismatch", side: "from", row: first };
    case "duplicate-key":
      return { status: "duplicateKey", rows: [first, second] };
    default:
      throw new Error(`Sheetwrite: unknown problem of a relationship: ${answer.problem}`);
  }
}
