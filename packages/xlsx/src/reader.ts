import type {
  DataModel,
  SheetSnapshot,
  SnapshotCell,
  StoredTable,
  WorkbookFont,
  WorkbookSnapshot,
  XlsxFormulaEngine,
} from "@sheetwrite/core";
import {
  cellA1,
  type CheckedSnapshot,
  mapPredicateFormulas,
  withXlsxFormulaEngine,
} from "@sheetwrite/core/codec";

import { CHART_CONTENT } from "./chart-xml.js";
import {
  type ExcelModelPart,
  type ExcelModelTables,
  hasExcelDataModel,
  readExcelDataModel,
  readExcelModelTables,
} from "./data-model.js";
import { type ChartReader, readDrawings } from "./drawing-read.js";
import { FALLBACK_DEFAULT_FONT } from "./format.js";
import {
  addFormulaSource,
  convertFormulaSources,
  type FormulaSources,
  formulaSpelling,
  formulaTable,
  ruleFormulaSpelling,
  workbookFormulaSources,
} from "./formula.js";
import { OpcPackage, relationshipTypeMatches } from "./opc.js";
import { readPivotSlicers } from "./pivot-slicers.js";
import { readPivots } from "./pivot.js";
import { capturePreserved } from "./preservation.js";
import { buildWorkbookSheets } from "./reader-assembly.js";
import {
  loadWorkbookPackage,
  readSourceSheets,
  type LoadedWorkbookPackage,
} from "./reader-package.js";
import { restoreSidecarFields } from "./reader-sidecar.js";
import type { SavedFormulaValue, WorkbookSheetReference } from "./reader-types.js";
import { literalFromCell } from "./reader-values.js";
import {
  workbookActiveSheet,
  parseNativeDefinedNames,
  reconcileDefinedNames,
  workbookCalculation,
  extendSheet,
} from "./reader-workbook.js";
import {
  boundedErrorText,
  checkReadSnapshot,
  emitWarning,
  validateReadSnapshot,
  warnRepairs,
  type XlsxCodecContext,
} from "./resources.js";
import { expandSharedFormulas, type SharedFormulaGroup } from "./shared-formula.js";
import { xmlAttribute, xmlChild, xmlDescendants } from "./xml.js";

/** Excel links customXml items from the workbook part; other writers may link them from the root. */
function has_custom_xml(package_file: OpcPackage): boolean {
  return [
    ...package_file.relationships(package_file.officeDocumentPart()),
    ...package_file.relationships(""),
  ].some(
    (relationship) =>
      !relationship.external && relationshipTypeMatches(relationship.type, "customXml"),
  );
}

/**
 * The workbook default font: the Normal style font, except in a file
 * Sheetwrite wrote for a workbook without one. There font 0 is Calibri 11
 * only because XLSX needs a font, so while it still is, the workbook keeps
 * no default font and its cells keep the theme font.
 */
function workbook_default_font(
  normal_font: WorkbookFont | undefined,
  metadata: WorkbookSnapshot | null,
): WorkbookFont | undefined {
  const written_without_one =
    metadata !== null &&
    metadata.workbook.defaultFont === undefined &&
    normal_font?.fontFamily === FALLBACK_DEFAULT_FONT.fontFamily &&
    normal_font.fontSize === FALLBACK_DEFAULT_FONT.fontSize;
  return written_without_one ? undefined : normal_font;
}

/**
 * Convert every formula source to editor spelling. A cell formula that the
 * file does not mark as a dynamic array is a legacy one, which Excel reads
 * with implicit intersection: it gains `@` where that applies, as Excel
 * shows it. A defined name, and a conditional format's formulas, are read
 * as written. Only spelling changes: a rule's relative references stay
 * written for the top-left cell of its first area, as in the file.
 */
function import_formula_sources(
  engine: XlsxFormulaEngine,
  snapshot: WorkbookSnapshot,
  dynamic_arrays: ReadonlySet<SnapshotCell>,
): void {
  const named_ranges = snapshot.workbook.namedRanges ?? [];
  const plain_sources: FormulaSources = new Map();
  const legacy_sources: FormulaSources = new Map();
  /** Each cell formula's value, whether it is a legacy one, and its table. */
  const cell_formulas = function* () {
    for (const sheet of snapshot.sheets) {
      for (const block of sheet.cells) {
        for (const cell of block.cells) {
          const { value } = cell;
          if (value.kind !== "formula") continue;
          const row = block.startRow + cell.rowOffset;
          const col = block.startCol + cell.colOffset;
          const table = formulaTable(sheet, value.src, row, col);
          yield { value, table, legacy: !dynamic_arrays.has(cell) };
        }
      }
    }
  };

  for (const { value, table, legacy } of cell_formulas()) {
    addFormulaSource(legacy ? legacy_sources : plain_sources, value.src, table);
  }
  for (const sheet of snapshot.sheets) {
    for (const rule of sheet.conditionalFormats ?? []) {
      mapPredicateFormulas(rule.when, (formula) => {
        addFormulaSource(plain_sources, formula);
        return formula;
      });
    }
  }
  for (const named of named_ranges) {
    if (named.formula !== undefined) addFormulaSource(plain_sources, named.formula);
  }

  const plain = convertFormulaSources(engine, plain_sources, "import");
  const legacy_spellings = convertFormulaSources(engine, legacy_sources, "import-legacy");
  for (const { value, table, legacy } of cell_formulas()) {
    value.src = formulaSpelling(legacy ? legacy_spellings : plain, value.src, table);
  }
  for (const sheet of snapshot.sheets) {
    for (const rule of sheet.conditionalFormats ?? []) {
      rule.when = mapPredicateFormulas(rule.when, (formula) => ruleFormulaSpelling(plain, formula));
    }
  }
  for (const named of named_ranges) {
    if (named.formula !== undefined) named.formula = formulaSpelling(plain, named.formula);
  }
}

/** The saved values of a workbook's formula cells, and what reading one needs. */
interface SavedFormulaCells {
  readonly values: ReadonlyMap<SnapshotCell, SavedFormulaValue>;
  readonly sharedStrings: readonly string[];
  readonly date1904: boolean;
}

/**
 * Each cell formula the engine reads but refuses becomes the cell's saved
 * value, as Excel removes a formula it refuses and keeps the cell's value
 * when it opens the workbook: one that does not parse, or a call Excel
 * refuses at entry, such as `=COUNTIF(1,1)`. Each is a `formula-loss`
 * warning. A formula the engine's lexer cannot read stays as written, with
 * the warning the shared-formula expansion gives it.
 */
function drop_refused_formulas(
  engine: XlsxFormulaEngine,
  snapshot: WorkbookSnapshot,
  saved: SavedFormulaCells,
  context: XlsxCodecContext,
): void {
  const sources = new Set<string>();
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const cell of block.cells)
        if (cell.value.kind === "formula") sources.add(cell.value.src);
    }
  }
  const listed = [...sources];
  const refused = engine.refusedFormulas(listed);
  if (refused.size === 0) return;
  const reasons = new Map<string, string>();
  for (const [index, reason] of refused) {
    const source = listed[index];
    if (source !== undefined && engine.lexes(source)) reasons.set(source, reason);
  }
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        if (cell.value.kind !== "formula") continue;
        const reason = reasons.get(cell.value.src);
        if (reason === undefined) continue;
        const kept = saved.values.get(cell);
        const address =
          kept?.address ?? cellA1(block.startRow + cell.rowOffset, block.startCol + cell.colOffset);
        emitWarning(context, {
          code: "formula-loss",
          message: `Formula ${cell.value.src} was dropped because Excel refuses it (${reason}); the cell keeps its saved value`,
          sheet: sheet.name,
          cell: address,
        });
        const value =
          kept === undefined
            ? null
            : literalFromCell(
                kept.cell,
                saved.sharedStrings,
                kept.style,
                context,
                sheet.name,
                address,
                saved.date1904,
              );
        cell.value = value ?? { kind: "literal", value: null };
      }
    }
  }
}

/**
 * Keeps the value the file saved for each formula Excel calculates always,
 * the `ca="1"` formulas, among them every circular reference and every
 * formula that reads one. A formula a circular reference keeps from
 * calculating shows it, as Excel does when it opens the file; any other
 * formula's result replaces it.
 */
function keep_saved_values(
  snapshot: WorkbookSnapshot,
  saved: SavedFormulaCells,
  context: XlsxCodecContext,
): void {
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        if (cell.value.kind !== "formula") continue;
        const kept = saved.values.get(cell);
        if (!kept?.always) continue;
        const value = literalFromCell(
          kept.cell,
          saved.sharedStrings,
          kept.style,
          context,
          sheet.name,
          kept.address,
          saved.date1904,
        );
        if (value?.kind === "literal" || value?.kind === "error") cell.saved = value;
      }
    }
  }
}

/**
 * Expand shared formulas, convert every formula source to editor spelling,
 * drop each cell formula the engine refuses, then drop each defined name a
 * store would refuse, in one engine session. Each dropped formula or name is
 * a warning, so one never fails the workbook. A workbook without formulas or
 * names leaves the engine unloaded.
 */
async function import_workbook_formulas(
  snapshot: WorkbookSnapshot,
  shared_formulas: readonly SharedFormulaGroup[],
  dynamic_arrays: ReadonlySet<SnapshotCell>,
  saved: SavedFormulaCells,
  context: XlsxCodecContext,
): Promise<void> {
  const named_ranges = snapshot.workbook.namedRanges ?? [];
  if (
    shared_formulas.length === 0 &&
    named_ranges.length === 0 &&
    workbookFormulaSources(snapshot).size === 0
  ) {
    return;
  }

  const refused = await withXlsxFormulaEngine((engine) => {
    expandSharedFormulas(engine, shared_formulas, context);
    import_formula_sources(engine, snapshot, dynamic_arrays);
    drop_refused_formulas(engine, snapshot, saved, context);
    return engine.refusedNames(snapshot);
  });
  keep_saved_values(snapshot, saved, context);
  if (refused.size === 0) return;

  for (const [named, reason] of refused) {
    const scope_sheet = snapshot.sheets.find((sheet) => sheet.id === named.scope);
    emitWarning(context, {
      code: "unsupported-feature",
      message: `Defined name ${named.name} was dropped because ${reason}`,
      name: named.name,
      ...(scope_sheet ? { sheet: scope_sheet.name } : {}),
    });
  }
  const kept = named_ranges.filter((named) => !refused.has(named));
  if (kept.length > 0) snapshot.workbook.namedRanges = kept;
  else delete snapshot.workbook.namedRanges;
}

/**
 * The workbook's data model, merged from Sheetwrite's metadata and Excel's
 * model, and the tables of Excel's model when the file has one.
 */
async function workbook_data_model(
  loaded: LoadedWorkbookPackage,
  metadata: WorkbookSnapshot | null,
  sheets: readonly SheetSnapshot[],
  context: XlsxCodecContext,
  with_stored_tables: boolean,
): Promise<{ model: DataModel | undefined; tables?: ExcelModelTables }> {
  const {
    packageFile: package_file,
    workbookRoot: workbook_root,
    workbookRelationships: workbook_relationships,
  } = loaded;
  // Sheetwrite's own metadata holds the model by stable IDs; Excel's data
  // model holds the relationships and measures Excel added or kept, merged in by name.
  const saved = metadata?.workbook.dataModel;
  if (!hasExcelDataModel(workbook_root)) return { model: saved };
  const connections_part = workbook_relationships.find(
    (relationship) =>
      relationshipTypeMatches(relationship.type, "connections") && !relationship.external,
  )?.target;
  // A relationship can name a part the package lacks; such a file has no connections to read.
  const readable =
    connections_part !== undefined && package_file.contentType(connections_part) !== undefined;
  if (readable) await package_file.load([connections_part]);
  const connections = readable ? package_file.readXml(connections_part) : undefined;
  if (readable) package_file.release([connections_part]);
  const excel_part = await model_part(loaded, context);
  // The worksheet tables a model fills are named by connections to the model.
  const filled = connections
    ? await import("./model/model-keep.js").then(({ modelFilledTables: filled_tables }) =>
        filled_tables(loaded, connections, context),
      )
    : undefined;
  const tables = readExcelModelTables(workbook_root, connections, sheets, filled);
  const stored = with_stored_tables ? await stored_tables(excel_part?.bytes, tables, context) : [];
  const model = readExcelDataModel(workbook_root, tables, saved, context, excel_part?.part, stored);
  return tables ? { model, tables } : { model };
}

/**
 * The read-only tables of the model tables only Excel's model holds, from
 * the column store of the model part `bytes`: none, and reported, when it
 * cannot be read; the model part is then kept as written all the same.
 */
async function stored_tables(
  bytes: Uint8Array | undefined,
  tables: ExcelModelTables | undefined,
  context: XlsxCodecContext,
): Promise<StoredTable[]> {
  if (bytes === undefined || tables === undefined || tables.modelOnly.length === 0) return [];
  const { isUnreadableStore: is_unreadable, readStoredTables: read_stored } =
    await import("./model/stored-table-read.js");
  const listed = tables.modelOnly.map((name) => ({
    id: tables.modelOnlyIds.get(name) ?? name,
    name,
  }));
  try {
    return read_stored(bytes, listed, context.limits.maxEntryUncompressedBytes);
  } catch (error) {
    if (!is_unreadable(error)) throw error;
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The tables only the Excel data model holds were not imported as read-only tables because its column store could not be read (${error.message}); the model is kept as written`,
    });
    return [];
  }
}

/**
 * The measures, inactive relationships, date tables and calculated columns of the workbook's
 * `item.data`, read by modules loaded only when the file has one;
 * undefined, and reported, when its measures cannot be read.
 */
async function model_part(
  loaded: LoadedWorkbookPackage,
  context: XlsxCodecContext,
): Promise<{ part: ExcelModelPart; bytes: Uint8Array } | undefined> {
  const { packageFile: package_file, workbookRelationships: workbook_relationships } = loaded;
  const part = workbook_relationships.find(
    (relationship) =>
      relationshipTypeMatches(relationship.type, "powerPivotData") && !relationship.external,
  )?.target;
  if (part === undefined || package_file.contentType(part) === undefined) return undefined;
  const [
    { measureFormula: measure_formula, readExcelMeasures: read_excel_measures },
    { readExcelTableDefinitions: read_table_definitions },
  ] = await Promise.all([
    import("./model/measure-import.js"),
    import("./model/relationship-import.js"),
  ]);
  const bytes = await package_file.readBytes(part);
  const limit = context.limits.maxEntryUncompressedBytes;
  const measures = read_excel_measures(bytes, limit);
  if (measures === undefined) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "The measures of the Excel data model were not imported because its model part could not be read",
    });
    return undefined;
  }
  const definitions = read_table_definitions(bytes, limit);
  if (definitions === undefined) {
    emitWarning(context, {
      code: "unsupported-feature",
      message:
        "The inactive relationships, date tables, calculated columns and hierarchies of the Excel data model were not imported because its table definitions could not be read",
    });
  }
  return {
    part: {
      measures,
      formula: measure_formula,
      inactiveRelationships: definitions?.inactiveRelationships ?? [],
      dateTables: definitions?.dateTables ?? [],
      calculatedColumns: definitions?.calculatedColumns ?? [],
      hierarchies: definitions?.hierarchies ?? [],
    },
    bytes,
  };
}

async function load_workbook_objects(
  loaded: LoadedWorkbookPackage,
  snapshot: WorkbookSnapshot,
  source_references: readonly WorkbookSheetReference[],
  metadata: WorkbookSnapshot | null,
  model_tables: ExcelModelTables | undefined,
  chart_reader: Promise<ChartReader> | undefined,
  context: XlsxCodecContext,
  read_options: { readonly preserveOpaqueParts?: boolean },
): Promise<void> {
  const { packageFile: package_file, styles, externalLinks: external_links } = loaded;
  const sheet_parts = source_references.map((reference) => reference.relationship.target);
  // Caches name a sheet by the `sheetId` of its workbook `<sheet>`, matched by relationship.
  const sheet_ids = new Map(
    [...xmlDescendants(loaded.workbookRoot, "sheet")].map((sheet) => [
      xmlAttribute(sheet, "id"),
      xmlAttribute(sheet, "sheetId") ?? "",
    ]),
  );
  const sheet_id_list = source_references.map(
    (reference) => sheet_ids.get(reference.relationship.id) ?? "",
  );
  const read_pivots = await readPivots(
    package_file,
    {
      snapshot,
      sheetParts: sheet_parts,
      metadata,
      extendSheet,
      numberFormat: (num_fmt_id) => styles.numberFormat(num_fmt_id),
      sheetIds: sheet_id_list,
      modelTables: model_tables,
    },
    context,
  );
  await readPivotSlicers(
    package_file,
    {
      snapshot,
      sheetParts: sheet_parts,
      sheetIds: sheet_id_list,
      workbookPart: package_file.officeDocumentPart(),
      tables: read_pivots.tables,
      metadata,
      extendSheet,
    },
    context,
  );
  const drawing_parts = await readDrawings(
    package_file,
    {
      snapshot,
      sheetParts: sheet_parts,
      metadata: metadata ?? undefined,
      extendSheet,
      pivots: [...read_pivots.tables.values()],
      chartReader: chart_reader,
    },
    context,
  );
  if (read_options.preserveOpaqueParts !== false)
    await capturePreserved(
      package_file,
      snapshot,
      context,
      new Set([...read_pivots.modelled, ...drawing_parts.modelled]),
      drawing_parts.replacements,
      external_links.parts,
    );
  // The Power Query module loads only for workbooks that can hold queries:
  // saved definitions in the hidden metadata, or a customXml item.
  const sidecar_queries = metadata?.workbook.queries;
  if (sidecar_queries?.length || has_custom_xml(package_file)) {
    const { readPowerQuery: read_power_query } = await import("./power-query.js");
    await read_power_query(package_file, snapshot, sidecar_queries, context);
  }
}

/** Read a preflighted OOXML workbook into Sheetwrite's implementation-neutral snapshot. */
export async function readWorkbook(
  data: Blob | ArrayBuffer | Uint8Array,
  context: XlsxCodecContext,
  readOptions: { readonly preserveOpaqueParts?: boolean } = {},
): Promise<WorkbookSnapshot> {
  const snapshot = await assemble_workbook(data, context, readOptions);
  const checked = validateReadSnapshot(snapshot, context);
  if (!checked.ok) throw invalid_import(checked.errors);

  warnRepairs(checked.repairs, snapshot, context);
  return checked.value;
}

/**
 * `readWorkbook` for the grid's File > Open, up to its last step: calling
 * the result validates the snapshot and returns core's check of it. Core
 * calls it and admits the check in one synchronous step, so nothing runs
 * between the validation and the admission.
 */
export async function readCheckedWorkbook(
  data: Blob,
  context: XlsxCodecContext,
): Promise<() => CheckedSnapshot> {
  const snapshot = await assemble_workbook(data, context, {});
  return () => {
    const read = checkReadSnapshot(snapshot, context);
    if (!read.ok) throw invalid_import(read.errors);

    warnRepairs(read.repairs, snapshot, context);
    return read.checked;
  };
}

function invalid_import(errors: readonly { readonly message: string }[]): TypeError {
  return new TypeError(
    boundedErrorText(
      `Sheetwrite: imported invalid workbook snapshot: ${errors[0]?.message ?? "unknown error"}`,
    ),
  );
}

/** The snapshot of a preflighted OOXML workbook, as assembled and not yet validated. */
async function assemble_workbook(
  data: Blob | ArrayBuffer | Uint8Array,
  context: XlsxCodecContext,
  read_options: { readonly preserveOpaqueParts?: boolean },
): Promise<WorkbookSnapshot> {
  const loaded = await loadWorkbookPackage(data, context);
  // The chart reader loads only for a package with a chart part, and starts
  // loading now so that it arrives while the sheets are read.
  const chart_reader = [...loaded.packageFile.contentTypes.values()].includes(CHART_CONTENT)
    ? import("./chart-read.js")
    : undefined;
  const { workbookRoot: workbook_root, externalLinks: external_links } = loaded;
  const {
    references,
    sourceReferences: source_references,
    sourceSheets: source_sheets,
    metadata,
  } = await readSourceSheets(loaded, context);

  const {
    sheets,
    sheetIds: sheet_ids,
    resolvedMetadata: resolved_metadata,
  } = buildWorkbookSheets(source_sheets, metadata, loaded.styles, context);
  const active_sheet = workbookActiveSheet(workbook_root, references, source_references, sheets);
  const native_named_ranges = parseNativeDefinedNames(
    workbook_root,
    sheet_ids,
    source_references,
    context,
  );
  const named_ranges = xmlChild(workbook_root, "definedNames")
    ? native_named_ranges
    : metadata?.workbook.namedRanges;
  reconcileDefinedNames(named_ranges, sheets, context);

  const calculation = workbookCalculation(workbook_root);
  const default_font = workbook_default_font(loaded.styles.defaultFont, metadata);
  const { model: data_model, tables: model_tables } = await workbook_data_model(
    loaded,
    metadata,
    sheets,
    context,
    read_options.preserveOpaqueParts !== false,
  );
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    ...(metadata?.documentId ? { documentId: metadata.documentId } : {}),
    ...(metadata?.version !== undefined ? { version: metadata.version } : {}),
    workbook: {
      activeSheet: active_sheet,
      ...(named_ranges?.length ? { namedRanges: structuredClone(named_ranges) } : {}),
      ...(calculation ? { calculation } : {}),
      ...(default_font ? { defaultFont: default_font } : {}),
      ...(loaded.styles.themeColors ? { themeColors: loaded.styles.themeColors } : {}),
      // A model with only measures is still a model.
      ...(data_model?.relationships.length || data_model?.measures?.length
        ? { dataModel: structuredClone(data_model) }
        : {}),
      ...(external_links.links.length ? { externalLinks: external_links.links } : {}),
    },
    sheets,
  };

  await import_workbook_formulas(
    snapshot,
    source_sheets.flatMap((source) => source.sharedFormulas),
    new Set(source_sheets.flatMap((source) => source.dynamicArrays)),
    {
      values: new Map(source_sheets.flatMap((source) => [...source.savedValues])),
      sharedStrings: loaded.sharedStrings,
      date1904: loaded.date1904,
    },
    context,
  );
  restoreSidecarFields(snapshot, resolved_metadata);

  await load_workbook_objects(
    loaded,
    snapshot,
    source_references,
    metadata,
    model_tables,
    chart_reader,
    context,
    read_options,
  );
  // A model with tables that queries or other sources load is kept as Excel wrote it, unless
  // model pivots need the model Sheetwrite writes. Tables only Excel's model holds keep it
  // all the same: the rows of the stored tables are read from it, and written back from it.
  if (
    model_tables?.loaded.length &&
    read_options.preserveOpaqueParts !== false &&
    (model_tables.modelOnly.length > 0 ||
      !snapshot.sheets.some((sheet) => sheet.pivots?.some((pivot) => "model" in pivot.source)))
  ) {
    const { keepExcelModel: keep_excel_model } = await import("./model/model-keep.js");
    await keep_excel_model(loaded, snapshot, model_tables, context);
  }

  return snapshot;
}
