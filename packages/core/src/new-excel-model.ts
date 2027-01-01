import type {
  CellStore,
  ExcelModelRows,
  NewExcelModel as EngineModel,
  XlsxExport,
} from "@sheetwrite/wasm";

import { shownNumberFormat } from "./cell-look.js";
import { availableEngine, type EngineFamily } from "./engine.js";
import { numberFormatDateKind } from "./number-texts.js";
import {
  slopEngineTables,
  slopModelChanges,
  type SlopModelTable,
} from "./store/data-model.slop.js";
import type { Column } from "./types/cell.js";
import type { DataModel, StoredColumnType } from "./types/data-model.js";
import type { SheetSnapshot, WorkbookSnapshot } from "./types/document.js";
import type { XlsxWrittenPart } from "./xlsx-file.js";

/** The engine's code that a new model needs. */
export const MODEL_SAVE_FAMILIES: readonly EngineFamily[] = [
  "pivot",
  "dax",
  "objects",
  "dataModel",
];

/** The query that loads a model table. */
export interface ExcelModelQuery {
  readonly name: string;
  readonly connection: string;
  readonly dataSource: string;
}

/** The names and types of a new model. */
export interface ExcelModelPlan {
  readonly tables: readonly {
    /** Absent for a table that only the old model had. */
    readonly id?: string;
    readonly name: string;
    readonly query?: ExcelModelQuery;
    readonly columns: readonly {
      readonly id?: string;
      readonly name: string;
      readonly type: StoredColumnType;
    }[];
  }[];
  readonly relationships: readonly {
    readonly fromTable: string;
    readonly fromColumn: string;
    readonly toTable: string;
    readonly toColumn: string;
    readonly active: boolean;
  }[];
  readonly measures: readonly { readonly table: string; readonly name: string }[];
  /** What the model of the opened file had and the new one hasn't. */
  readonly losses: readonly string[];
}

/** A column that a pivot summarizes, by the names of the model. */
export interface ExcelModelSummary {
  readonly name: string;
  readonly table: string;
  readonly column: string;
  readonly summary: "Sum" | "Count" | "Average" | "Min" | "Max";
}

type ModelSource = {
  readonly sheets: readonly Pick<SheetSnapshot, "pivots">[];
  readonly workbook: Pick<WorkbookSnapshot["workbook"], "dataModel" | "xlsxSource">;
};

/** The ids of the tables that Excel's data model needs: for its objects, its pivots, and the file's own model. */
// Really wanted: the engine asks its document.
export function slopModelTableIds({ sheets, workbook }: ModelSource): ReadonlySet<string> {
  const { dataModel: model, xlsxSource: source } = workbook;
  const ids = new Set<string>();
  for (const { from, to } of model?.relationships ?? []) ids.add(from.table).add(to.table);
  for (const list of [
    model?.measures,
    model?.dateTables,
    model?.calculatedColumns,
    model?.hierarchies,
  ]) {
    for (const { table } of list ?? []) ids.add(table);
  }
  for (const { source: of_pivot } of sheets.flatMap((sheet) => sheet.pivots ?? [])) {
    if (!("model" in of_pivot)) continue;
    ids.add(of_pivot.model.table);
    for (const { table } of of_pivot.model.fields) ids.add(table);
  }
  for (const { id } of model?.storedTables ?? []) ids.add(id);
  // Nothing needs the file's own tables by themselves, but they stay in a model that is written.
  if (ids.size === 0 && model === undefined) return ids;
  for (const { dataModel: kept } of source?.graphs ?? []) {
    for (const { worksheetTable: table } of kept?.tables ?? [])
      if (table !== undefined) ids.add(table);
  }
  return ids;
}

/** The rows of the model's tables as `store` has them now. Later edits don't change them. */
export function modelRowsOf(
  snapshot: WorkbookSnapshot,
  wanted: ReadonlySet<string>,
  store: CellStore,
): ExcelModelRows | undefined {
  if (wanted.size === 0) return undefined;
  const shows_date = (column: Column | undefined) =>
    numberFormatDateKind(shownNumberFormat(null, column)) === "date";
  const tables = snapshot.sheets.flatMap((sheet) =>
    (sheet.tables ?? []).flatMap((table) => (wanted.has(table.id) ? [{ sheet, table }] : [])),
  );
  const date_columns = tables.flatMap(({ sheet, table }) =>
    table.columns.flatMap(({ id }, index) =>
      shows_date(sheet.columns[table.range.start.col + index]) ? [table.id, id] : [],
    ),
  );
  const ids = tables.map(({ table }) => table.id);
  return new (availableEngine().ExcelModelRows)(store, ids, date_columns);
}

function summary_texts(summaries: readonly ExcelModelSummary[]): string[] {
  return summaries.flatMap(({ name, table, column, summary }) => [name, table, column, summary]);
}

/** A new `xl/model/item.data`, written by the engine. */
export class NewExcelModel implements XlsxWrittenPart {
  readonly #model: EngineModel;

  constructor(
    private readonly rows: ExcelModelRows,
    private readonly store: CellStore,
    old: Uint8Array | undefined,
    unpackedBytesMax: number,
  ) {
    this.#model = new (availableEngine().NewExcelModel)(old, unpackedBytesMax);
  }

  /** The queries that load the tables of the opened file's model. */
  queries(): string[] {
    return this.#model.queries();
  }

  /**
   * Changes the measures of the opened file's model, if nothing else of it was changed, and leaves
   * everything else in it as Excel wrote it. Gives the measures that lose their key performance
   * indicator, or undefined if `plan` has to make the model.
   */
  changeMeasures(
    tables: readonly SlopModelTable[],
    model: DataModel | undefined,
    writtenQueries: readonly string[],
    summaries: readonly ExcelModelSummary[],
  ): readonly string[] | undefined {
    const known = slopEngineTables(tables);
    try {
      return this.#model.changeMeasures(
        this.rows,
        this.store,
        known,
        slopModelChanges(model),
        [...writtenQueries],
        summary_texts(summaries),
      );
    } finally {
      known.free();
    }
  }

  /**
   * Decides what the model will hold, or says why Excel can't hold it. `writtenQueries` are all
   * queries that the file will have.
   */
  plan(
    tables: readonly SlopModelTable[],
    model: DataModel | undefined,
    writtenQueries: readonly string[],
  ): ExcelModelPlan | { readonly refused: readonly string[] } {
    const known = slopEngineTables(tables);
    try {
      const answer = this.#model.plan(this.rows, this.store, known, slopModelChanges(model), [
        ...writtenQueries,
      ]);
      if (answer === undefined) throw new Error("The code for the data model isn't loaded");
      return JSON.parse(answer) as ExcelModelPlan | { readonly refused: readonly string[] };
    } finally {
      known.free();
    }
  }

  /** Packs all rows. `queries` are those of tables that weren't loaded by them before. */
  build(
    summaries: readonly ExcelModelSummary[],
    queries: ReadonlyMap<string, ExcelModelQuery>,
  ): void {
    this.#model.build(
      summary_texts(summaries),
      [...queries].flatMap(([table, query]) => [
        table,
        query.name,
        query.connection,
        query.dataSource,
      ]),
    );
  }

  writeInto(file: XlsxExport, name: string, contentType: string): void {
    this.#model.writeInto(file, name, contentType);
  }

  dispose(): void {
    this.#model.free();
  }
}
