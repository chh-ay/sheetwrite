import type {
  DataModel,
  SheetSnapshot,
  SnapshotCell,
  WorkbookFont,
  WorkbookSnapshot,
  XlsxFormulaEngine,
} from "@sheetwrite/core";
import { cellA1, mapPredicateFormulas, withXlsxFormulaEngine } from "@sheetwrite/core/codec";

import { readCharts } from "./chart-read.js";
import {
  type ExcelModelPart,
  type ExcelModelTables,
  hasExcelDataModel,
  keptExcelModel,
  readExcelDataModel,
  readExcelModelTables,
} from "./data-model.js";
import { FALLBACK_DEFAULT_FONT } from "./format.js";
import { convertFormulaSources, ruleFormulaSpelling, workbookFormulaSources } from "./formula.js";
import { OpcPackage, relationshipTypeMatches } from "./opc.js";
import { readPivotSlicers } from "./pivot-slicers.js";
import { readPivots } from "./pivot.js";
import { capturePreserved, keepExcelModel } from "./preservation.js";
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
  emitWarning,
  validateReadSnapshot,
  type XlsxCodecContext,
} from "./resources.js";
import { expandSharedFormulas, type SharedFormulaGroup } from "./shared-formula.js";
import {
  decodeXstring,
  parseXml,
  type XmlElement,
  xmlAttribute,
  xmlChild,
  xmlChildren,
  xmlDescendants,
} from "./xml.js";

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
  const plain_sources = new Set<string>();
  const legacy_sources = new Set<string>();
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        if (cell.value.kind !== "formula") continue;
        (dynamic_arrays.has(cell) ? plain_sources : legacy_sources).add(cell.value.src);
      }
    }
    for (const rule of sheet.conditionalFormats ?? []) {
      mapPredicateFormulas(rule.when, (formula) => {
        plain_sources.add(formula);
        return formula;
      });
    }
  }
  for (const named of named_ranges) {
    if (named.formula !== undefined) plain_sources.add(named.formula);
  }

  const plain = convertFormulaSources(engine, [...plain_sources], "import");
  const legacy = convertFormulaSources(engine, [...legacy_sources], "import-legacy");
  for (const sheet of snapshot.sheets) {
    for (const block of sheet.cells) {
      for (const cell of block.cells) {
        if (cell.value.kind !== "formula") continue;
        const source = (dynamic_arrays.has(cell) ? plain : legacy).get(cell.value.src);
        if (source === undefined) throw new Error("Missing imported cell formula");
        cell.value.src = source;
      }
    }
    for (const rule of sheet.conditionalFormats ?? []) {
      rule.when = mapPredicateFormulas(rule.when, (formula) => ruleFormulaSpelling(plain, formula));
    }
  }
  for (const named of named_ranges) {
    if (named.formula === undefined) continue;
    const source = plain.get(named.formula);
    if (source === undefined) throw new Error("Missing imported defined-name formula");
    named.formula = source;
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
    workbookFormulaSources(snapshot).length === 0
  ) {
    return;
  }

  const refused = await withXlsxFormulaEngine((engine) => {
    expandSharedFormulas(engine, shared_formulas, context);
    import_formula_sources(engine, snapshot, dynamic_arrays);
    drop_refused_formulas(engine, snapshot, saved, context);
    return engine.refusedNames(snapshot);
  });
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
  const filled = connections ? await model_filled_tables(loaded, connections, context) : undefined;
  const tables = readExcelModelTables(workbook_root, connections, sheets, filled);
  const model = readExcelDataModel(workbook_root, tables, saved, context, excel_part);
  return tables ? { model, tables } : { model };
}

/**
 * The worksheet table each model table fills, by model table name, as Excel
 * writes a query loaded to a table and to the data model: a connection to the
 * model table (`model="1"`, command type 3, the command its name) is the
 * connection of the worksheet table's queryTable part.
 */
async function model_filled_tables(
  loaded: LoadedWorkbookPackage,
  connections: XmlElement,
  context: XlsxCodecContext,
): Promise<Map<string, string> | undefined> {
  const model_tables = new Map<string, string>();
  for (const connection of xmlChildren(connections, "connection")) {
    const database = xmlChild(connection, "dbPr");
    const id = xmlAttribute(connection, "id");
    const command = database && xmlAttribute(database, "command");
    const fills_table =
      database !== undefined &&
      xmlAttribute(database, "commandType") === "3" &&
      [...xmlDescendants(connection, "connection")].some(
        (extension) => xmlAttribute(extension, "model") === "1",
      );
    if (fills_table && id !== undefined && command !== undefined) {
      model_tables.set(id, decodeXstring(command));
    }
  }
  if (model_tables.size === 0) return undefined;
  const { packageFile: package_file, workbookRelationships: workbook_relationships } = loaded;
  const filled = new Map<string, string>();
  for (const sheet of workbook_relationships) {
    if (sheet.external || !relationshipTypeMatches(sheet.type, "worksheet")) continue;
    for (const table of package_file.relationships(sheet.target)) {
      if (table.external || !relationshipTypeMatches(table.type, "table")) continue;
      for (const query of package_file.relationships(table.target)) {
        if (query.external || !relationshipTypeMatches(query.type, "queryTable")) continue;
        if (package_file.contentType(query.target) === undefined) continue;
        const query_root = parseXml(
          await package_file.readBytes(query.target),
          query.target,
          context,
        );
        const model_table = model_tables.get(xmlAttribute(query_root, "connectionId") ?? "");
        if (model_table === undefined) continue;
        const table_root = parseXml(
          await package_file.readBytes(table.target),
          table.target,
          context,
        );
        const name = xmlAttribute(table_root, "displayName") ?? xmlAttribute(table_root, "name");
        if (name !== undefined) filled.set(model_table, decodeXstring(name));
      }
    }
  }
  return filled;
}

/**
 * The measures, inactive relationships, date tables and calculated columns of the workbook's
 * `item.data`, read by modules loaded only when the file has one;
 * undefined, and reported, when its measures cannot be read.
 */
async function model_part(
  loaded: LoadedWorkbookPackage,
  context: XlsxCodecContext,
): Promise<ExcelModelPart | undefined> {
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
    measures,
    formula: measure_formula,
    inactiveRelationships: definitions?.inactiveRelationships ?? [],
    dateTables: definitions?.dateTables ?? [],
    calculatedColumns: definitions?.calculatedColumns ?? [],
    hierarchies: definitions?.hierarchies ?? [],
  };
}

async function load_workbook_objects(
  loaded: LoadedWorkbookPackage,
  snapshot: WorkbookSnapshot,
  source_references: readonly WorkbookSheetReference[],
  metadata: WorkbookSnapshot | null,
  context: XlsxCodecContext,
  read_options: { readonly preserveOpaqueParts?: boolean },
): Promise<void> {
  const { packageFile: package_file, styles, externalLinks: external_links } = loaded;
  const sheet_parts = source_references.map((reference) => reference.relationship.target);
  const read_pivots = await readPivots(
    package_file,
    {
      snapshot,
      sheetParts: sheet_parts,
      metadata,
      extendSheet,
      numberFormat: (num_fmt_id) => styles.numberFormat(num_fmt_id),
    },
    context,
  );
  // Caches name a sheet by the `sheetId` of its workbook `<sheet>`, matched by relationship.
  const sheet_ids = new Map(
    [...xmlDescendants(loaded.workbookRoot, "sheet")].map((sheet) => [
      xmlAttribute(sheet, "id"),
      xmlAttribute(sheet, "sheetId") ?? "",
    ]),
  );
  await readPivotSlicers(
    package_file,
    {
      snapshot,
      sheetParts: sheet_parts,
      sheetIds: source_references.map(
        (reference) => sheet_ids.get(reference.relationship.id) ?? "",
      ),
      workbookPart: package_file.officeDocumentPart(),
      tables: read_pivots.tables,
      metadata,
      extendSheet,
    },
    context,
  );
  const chart_parts = await readCharts(
    package_file,
    { snapshot, sheetParts: sheet_parts, metadata: metadata ?? undefined, extendSheet },
    context,
  );
  if (read_options.preserveOpaqueParts !== false)
    await capturePreserved(
      package_file,
      snapshot,
      context,
      new Set([...read_pivots.modelled, ...chart_parts.modelled]),
      chart_parts.replacements,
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
  const loaded = await loadWorkbookPackage(data, context);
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

  await load_workbook_objects(loaded, snapshot, source_references, metadata, context, readOptions);
  // A model with tables that queries or other sources load is kept as Excel wrote it, unless
  // Sheetwrite's model pivots need the model Sheetwrite writes.
  if (
    model_tables?.loaded.length &&
    readOptions.preserveOpaqueParts !== false &&
    !snapshot.sheets.some((sheet) => sheet.pivots?.some((pivot) => "model" in pivot.source))
  ) {
    await keepExcelModel(
      loaded.packageFile,
      snapshot,
      keptExcelModel(workbook_root, model_tables),
      model_tables.worksheet.values(),
      context,
    );
  }

  const checked = validateReadSnapshot(snapshot, context);
  if (!checked.ok) {
    throw new TypeError(
      boundedErrorText(
        `Sheetwrite: imported invalid workbook snapshot: ${checked.errors[0]?.message ?? "unknown error"}`,
      ),
    );
  }
  return checked.value;
}
