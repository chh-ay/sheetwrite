/*
 * The data model as an Excel PivotTable over it names things: model tables
 * and their columns by name, measures by name, and the values a column
 * holds, which a report filter at (All) keeps and a member name resolves
 * against. Built once per imported workbook that has such a pivot.
 */

import type {
  CellScalar,
  StoredTable,
  TableColumnRef,
  WorkbookSnapshot,
  WorkbookTable,
} from "@sheetwrite/core";
import { workbookTableNameKey } from "@sheetwrite/core/codec";

import type { ExcelModelTables } from "../data-model.js";
import { type OpcPackage, relationshipTypeMatches } from "../opc.js";
import type { PivotSheetCells } from "../pivot-cells.js";
import type { XlsxCodecContext } from "../resources.js";
import { decodeStoredTables, isUnreadableStore } from "./stored-table-read.js";

/** Excel's data identifier of a blank in a stored column. */
const STORED_BLANK_ID = 2;
/** The data identifier of a stored column's first value. */
const STORED_FIRST_VALUE_ID = 3;

/** A column of the model, by stable IDs, with its model name. */
export interface PivotModelColumn {
  readonly ref: TableColumnRef;
  readonly name: string;
}

/** The data model as an Excel pivot over it names its parts. */
export interface PivotModel {
  /** The IDs of the connections to the model itself, which its pivot caches read. */
  readonly connections: ReadonlySet<string>;
  /** A column by model table and column name, ignoring case. */
  column(table: string, column: string): PivotModelColumn | undefined;
  /** The ID of a Sheetwrite measure by name, ignoring case. */
  measure(name: string): string | undefined;
  /** The home table of a measure, by measure ID. */
  measureTable(id: string): string | undefined;
  /** The tables an active relationship looks up from `table`: its one sides. */
  lookups(table: string): readonly string[];
  /** Every table of the model, by ID. */
  readonly tables: readonly string[];
  /**
   * Every value `column` holds, each once, a blank as `null`; undefined when
   * import does not know them, as for a calculated column or a formula cell.
   */
  values(column: TableColumnRef): Promise<readonly CellScalar[] | undefined>;
}

interface ModelTableEntry {
  readonly id: string;
  /** Column ID by lower-case name. */
  readonly columns: Map<string, PivotModelColumn>;
}

/** Each distinct value of `values`, by identity of text without case. */
function distinct(values: Iterable<CellScalar>): CellScalar[] {
  const seen = new Map<string, CellScalar>();
  for (const value of values) {
    const key = typeof value === "string" ? `s${value.toLowerCase()}` : `${typeof value}${value}`;
    if (!seen.has(key)) seen.set(key, value);
  }
  return [...seen.values()];
}

/**
 * The values of a worksheet table column as import read them: literals and
 * blanks; undefined when a data cell holds a formula or an error.
 */
function worksheet_values(
  cells: PivotSheetCells,
  table: WorkbookTable,
  column: number,
): CellScalar[] | undefined {
  const col = table.range.start.col + column;
  const first = table.range.start.row + (table.headerRow ? 1 : 0);
  const last = table.range.end.row - (table.totalsRow ? 1 : 0);
  if (last < first) return [];
  const area = { r0: first, c0: col, r1: last, c1: col };
  if (cells.hasFormulaIn(area)) return undefined;
  const held = new Map<number, CellScalar>();
  for (const { row, value } of cells.valuesIn(area)) {
    if (typeof value === "object") return undefined;
    held.set(row, value === "" ? null : value);
  }
  const values: CellScalar[] = [];
  for (let row = first; row <= last; row += 1) values.push(held.get(row) ?? null);
  return distinct(values);
}

/** Reads the values of stored columns from the workbook's model part, once per column. */
class StoredValues {
  private part: Promise<Uint8Array | undefined> | undefined;
  private readonly read = new Map<string, Promise<CellScalar[] | undefined>>();

  constructor(
    private readonly package_file: OpcPackage,
    private readonly context: XlsxCodecContext,
  ) {}

  private model_part(): Promise<Uint8Array | undefined> {
    this.part ??= (async () => {
      const target = this.package_file
        .relationships(this.package_file.officeDocumentPart())
        .find(
          (relationship) =>
            !relationship.external && relationshipTypeMatches(relationship.type, "powerPivotData"),
        )?.target;
      return target !== undefined && this.package_file.archive.has(target)
        ? this.package_file.readBytes(target)
        : undefined;
    })();
    return this.part;
  }

  values(table: StoredTable, column: string): Promise<CellScalar[] | undefined> {
    const key = `${table.id}\u0000${column}`;
    let pending = this.read.get(key);
    if (pending === undefined) {
      pending = this.decode(table, column);
      this.read.set(key, pending);
    }
    return pending;
  }

  private async decode(table: StoredTable, column: string): Promise<CellScalar[] | undefined> {
    const part = await this.model_part();
    const stored_column = table.columns.find((candidate) => candidate.id === column);
    if (part === undefined || stored_column === undefined) return undefined;
    let decoded;
    try {
      decoded = decodeStoredTables(
        part,
        [{ ...table, columns: [stored_column] }],
        this.context.limits.maxEntryUncompressedBytes,
      )[0]?.columns[0];
    } catch (error) {
      // Import already reported a store it cannot read; its pivots stay opaque.
      if (isUnreadableStore(error)) return undefined;
      throw error;
    }
    if (decoded === undefined) return undefined;
    const { values } = decoded;
    const value_of = (id: number): CellScalar => {
      if (id === STORED_BLANK_ID) return null;
      const at = id - STORED_FIRST_VALUE_ID;
      if (values.encoding === "arithmetic") return (id + values.base) / values.magnitude;
      if (values.encoding === "numbers") return values.numbers[at] ?? null;
      return values.text.slice(values.ends[at - 1] ?? 0, values.ends[at]);
    };
    return distinct([...new Set(decoded.ids)].map(value_of));
  }
}

/**
 * The model of `snapshot` as its Excel pivots name it, given Excel's model tables. `cellsOf` has
 * the cells of each sheet of the snapshot, by index.
 */
export function pivotModel(
  snapshot: WorkbookSnapshot,
  modelTables: ExcelModelTables,
  cellsOf: (index: number) => PivotSheetCells,
  packageFile: OpcPackage,
  context: XlsxCodecContext,
): PivotModel {
  const model = snapshot.workbook.dataModel;
  const tables = new Map<string, ModelTableEntry>();
  const worksheet = new Map<string, { sheet: number; table: WorkbookTable }>();
  const stored = new Map((model?.storedTables ?? []).map((table) => [table.id, table]));
  const add_table = (
    name: string,
    id: string,
    columns: readonly { id: string; name: string }[],
  ) => {
    const entry: ModelTableEntry = { id, columns: new Map() };
    for (const column of columns) {
      entry.columns.set(workbookTableNameKey(column.name), {
        ref: { table: id, column: column.id },
        name: column.name,
      });
    }
    tables.set(workbookTableNameKey(name), entry);
  };
  for (const [name, table] of modelTables.worksheet) {
    const sheet = snapshot.sheets.findIndex((candidate) => candidate.tables?.includes(table));
    if (sheet >= 0) worksheet.set(table.id, { sheet, table });
    add_table(name, table.id, table.columns);
  }
  for (const table of stored.values()) add_table(table.name, table.id, table.columns);
  for (const calculated of model?.calculatedColumns ?? []) {
    const entry = [...tables.values()].find((candidate) => candidate.id === calculated.table);
    entry?.columns.set(workbookTableNameKey(calculated.name), {
      ref: { table: calculated.table, column: calculated.id },
      name: calculated.name,
    });
  }
  const measures = new Map(
    (model?.measures ?? []).map((measure) => [workbookTableNameKey(measure.name), measure]),
  );
  const lookups = new Map<string, string[]>();
  for (const relationship of model?.relationships ?? []) {
    if (relationship.active === false) continue;
    const list = lookups.get(relationship.from.table) ?? [];
    list.push(relationship.to.table);
    lookups.set(relationship.from.table, list);
  }
  const stored_values = new StoredValues(packageFile, context);
  return {
    connections: modelTables.modelConnections,
    tables: [...tables.values()].map((entry) => entry.id),
    column: (table, column) =>
      tables.get(workbookTableNameKey(table))?.columns.get(workbookTableNameKey(column)),
    measure: (name) => measures.get(workbookTableNameKey(name))?.id,
    measureTable: (id) => model?.measures?.find((measure) => measure.id === id)?.table,
    lookups: (table) => lookups.get(table) ?? [],
    async values(column) {
      const source = worksheet.get(column.table);
      if (source !== undefined) {
        const index = source.table.columns.findIndex((entry) => entry.id === column.column);
        return index < 0 ? undefined : worksheet_values(cellsOf(source.sheet), source.table, index);
      }
      const table = stored.get(column.table);
      return table === undefined ? undefined : stored_values.values(table, column.column);
    },
  };
}
