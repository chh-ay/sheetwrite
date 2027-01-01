import type {
  WorkbookSnapshot,
  XlsxWorkbookBackend,
  XlsxWorkbookExportContext,
  XlsxWorkbookOptions,
  XlsxWorkbookWarning,
} from "@sheetwrite/core";
import {
  borrowEngine,
  cellsOfSnapshot,
  isDevelopmentBuild,
  XlsxStoreCells,
} from "@sheetwrite/core/codec";

import {
  admitPreserved,
  keptDataModelFresh,
  preparePreserved,
  withoutModelConnections,
} from "./preservation.js";
import { readCheckedWorkbook, readWorkbook } from "./reader.js";
import {
  createCodecContext,
  emitWarning,
  engineSnapshotLimits,
  type XlsxCodecContext,
  xlsxFailure,
} from "./resources.js";
import { withRowsInTables } from "./tables-without-rows.js";
import {
  checkedSnapshot,
  joined,
  streamWorkbook,
  type WorkbookWriteHookResolver,
} from "./writer.js";

/**
 * Whether the workbook has a data model to write: relationships, measures,
 * a model pivot, or tables only Excel's model holds.
 */
function has_data_model(snapshot: WorkbookSnapshot): boolean {
  const model = snapshot.workbook.dataModel;
  if ((model?.relationships.length ?? 0) > 0 || (model?.measures?.length ?? 0) > 0) return true;
  if ((model?.storedTables?.length ?? 0) > 0) return true;
  return has_model_pivot(snapshot);
}

function has_model_pivot(snapshot: WorkbookSnapshot): boolean {
  return snapshot.sheets.some((sheet) => sheet.pivots?.some((pivot) => "model" in pivot.source));
}

/**
 * Hook for retained parts plus, when the workbook has saved queries, the
 * Power Query parts, and when it has a data model, Excel's data model parts.
 * Those modules load only for such workbooks, so the XLSX chunk every import
 * and export loads stays small. When the model is written as Excel's own,
 * it writes the queries' connections, and the queries that fill its tables
 * load them. When Excel's model part no longer fits the workbook, the rows
 * of the tables only that part holds are read from it first, to be written
 * back with Sheetwrite's model.
 */
async function write_hook(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  source_tracked: boolean,
): Promise<WorkbookWriteHookResolver> {
  const power_query = snapshot.workbook.queries?.length
    ? await import("./power-query.js")
    : undefined;
  const data_model = has_data_model(snapshot) ? await import("./model/model-export.js") : undefined;
  const stored =
    data_model &&
    snapshot.workbook.dataModel?.storedTables?.length &&
    (has_model_pivot(snapshot) || !keptDataModelFresh(snapshot))
      ? await import("./model/stored-table-write.js").then(({ readStoredWrites: read }) =>
          read(snapshot, context),
        )
      : undefined;

  return (validated, content) => {
    const fresh = keptDataModelFresh(validated);
    // If the file gets another model or none, the parts are prepared again, and only that counts.
    const told: XlsxWorkbookWarning[] = [];
    const onWarning = (warning: XlsxWorkbookWarning) => void told.push(warning);
    const first = { ...context, options: { ...context.options, onWarning } };
    let preserved = fresh ? preparePreserved(validated, first, source_tracked) : undefined;
    // Excel's own model part, kept from the file, holds what Sheetwrite's model cannot.
    const kept = preserved?.keptDataModel;
    const tell = () => {
      for (const warning of told) emitWarning(context, warning);
    };
    if (preserved && kept && data_model && has_model_pivot(validated)) {
      tell();
      const queried =
        power_query?.withPowerQuery(preserved, validated, context, undefined) ?? preserved;
      return data_model.slopPivotsOverKeptModel(queried, kept, validated, content, context);
    }

    // A kept model that this save can't write back, such as one over its size limit, is written anew.
    const model = kept
      ? undefined
      : data_model?.prepareDataModel(validated, content, context, stored);
    const source = kept || model ? validated : withoutModelConnections(validated, context);
    if (fresh && source === validated) tell();
    else preserved = preparePreserved(source, context, source_tracked);
    const queried = power_query
      ? power_query.withPowerQuery(preserved, source, context, model?.queryTables)
      : preserved;
    return model && data_model
      ? data_model.withDataModel(queried, model, validated, content, context)
      : queried;
  };
}

/** `import_workbook` with an engine for the texts of a filter's numbers. */
async function with_engine<T>(import_workbook: () => Promise<T>): Promise<T> {
  const release = await borrowEngine();
  try {
    return await import_workbook();
  } finally {
    release();
  }
}

let has_told_of_two_cores = false;

/** Tells once, in development, about a second copy of core: a page then downloads both, engines too. */
function tell_of_two_cores(cells: XlsxStoreCells): void {
  if (has_told_of_two_cores || cells instanceof XlsxStoreCells || !isDevelopmentBuild()) return;

  has_told_of_two_cores = true;
  console.warn(
    "Sheetwrite: this app has two copies of @sheetwrite/core, one of its own and one for @sheetwrite/xlsx. " +
      "`npm ls @sheetwrite/core` shows their versions. Install both packages in the same version.",
  );
}

async function* workbook_bytes(
  input: WorkbookSnapshot,
  options: XlsxWorkbookOptions | undefined,
  export_context: XlsxWorkbookExportContext = {},
): AsyncGenerator<Uint8Array> {
  const release = await borrowEngine();
  let copy: XlsxStoreCells | undefined;
  try {
    const context = createCodecContext("export", options);
    const checked = checkedSnapshot(input, context);
    const { snapshot, hasLostTables: has_lost_tables } = await withRowsInTables(checked, context);
    const hook = await write_hook(snapshot, context, export_context.sourceTracked === true);
    // The formulas in the store's cells still name the tables that the file leaves out.
    const own_cells = has_lost_tables ? undefined : export_context.cells;
    if (own_cells === undefined) {
      copy = await cellsOfSnapshot(snapshot, engineSnapshotLimits(context));
    } else {
      tell_of_two_cores(own_cells);
    }
    const cells = own_cells ?? copy;
    yield* streamWorkbook(snapshot, context, hook, export_context, cells);
  } finally {
    copy?.dispose();
    release();
  }
}

/** Deterministic optional OOXML workbook backend implemented by Sheetwrite. */
export const sheetwriteWorkbookBackend: XlsxWorkbookBackend &
  Required<
    Pick<XlsxWorkbookBackend, "toXlsxWorkbookStream" | "fromXlsxWorkbookFile" | "readCheckedFile">
  > = {
  name: "sheetwrite-ooxml",
  writesStoreCells: true,
  verifySource(snapshot) {
    return admitPreserved(snapshot, createCodecContext("import"));
  },
  async toXlsxWorkbook(snapshot, options, export_context) {
    try {
      return await joined(workbook_bytes(snapshot, options, export_context));
    } catch (error) {
      throw xlsxFailure(error, "export", "sheetwrite-ooxml", options?.signal);
    }
  },
  async *toXlsxWorkbookStream(snapshot, options, export_context) {
    try {
      yield* workbook_bytes(snapshot, options, export_context);
    } catch (error) {
      throw xlsxFailure(error, "export", "sheetwrite-ooxml", options?.signal);
    }
  },
  async fromXlsxWorkbookFile(file, options) {
    try {
      return await with_engine(() => readWorkbook(file, createCodecContext("import", options)));
    } catch (error) {
      throw xlsxFailure(error, "import", "sheetwrite-ooxml", options?.signal);
    }
  },
  async fromXlsxWorkbook(data, options) {
    try {
      return await with_engine(() => readWorkbook(data, createCodecContext("import", options)));
    } catch (error) {
      throw xlsxFailure(error, "import", "sheetwrite-ooxml", options?.signal);
    }
  },
  async readCheckedFile(file, options) {
    try {
      const check = await with_engine(() =>
        readCheckedWorkbook(file, createCodecContext("import", options)),
      );
      return () => {
        try {
          return check();
        } catch (error) {
          throw xlsxFailure(error, "import", "sheetwrite-ooxml", options?.signal);
        }
      };
    } catch (error) {
      throw xlsxFailure(error, "import", "sheetwrite-ooxml", options?.signal);
    }
  },
};
