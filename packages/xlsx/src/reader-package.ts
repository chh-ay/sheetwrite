import type { WorkbookSnapshot } from "@sheetwrite/core";
import { DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS, validateSheetName } from "@sheetwrite/core/codec";

import { hasExcelDataModel } from "./data-model.js";
import { dynamicArrayCellMetadata } from "./dynamic-array.js";
import { readExternalLinks, type ImportedExternalLinks } from "./external-links.js";
import { MAIN_NAMESPACES, META_STEM } from "./format.js";
import { OpcPackage, type OpcRelationship, relationshipTypeMatches } from "./opc.js";
import { isRetainedRelationship } from "./preservation.js";
import { readModuleSharedStrings } from "./reader-module.js";
import { parseSheet } from "./reader-sheet.js";
import { metadataFromSheet } from "./reader-sidecar.js";
import type { ParsedSheet, WorkbookSheetReference, ReaderResourceUsage } from "./reader-types.js";
import { readerFailure, parseSharedStrings } from "./reader-values.js";
import { assertResource, checkAbort, emitWarning, type XlsxCodecContext } from "./resources.js";
import {
  RICH_DATA_RELATIONSHIPS,
  RICH_VALUE_REL,
  RICH_VALUE_STRUCTURE_REL,
  type RichErrorCode,
  richErrorCodes,
  richValueMetadata,
} from "./rich-errors.js";
import { ParsedStyles } from "./styles.js";
import {
  assertXmlRoot,
  decodeXstring,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
} from "./xml.js";

/** Package-level data needed while worksheet parts are streamed. */
export interface LoadedWorkbookPackage {
  readonly packageFile: OpcPackage;
  readonly workbookPart: string;
  readonly workbookRoot: XmlElement;
  readonly date1904: boolean;
  readonly workbookRelationships: readonly OpcRelationship[];
  readonly externalLinks: ImportedExternalLinks;
  readonly styles: ParsedStyles;
  readonly sharedStrings: readonly string[];
}

export async function loadWorkbookPackage(
  data: Blob | ArrayBuffer | Uint8Array,
  context: XlsxCodecContext,
): Promise<LoadedWorkbookPackage> {
  const package_file = await OpcPackage.open(data, context);
  const workbook_part = package_file.officeDocumentPart();
  await package_file.load([workbook_part]);
  const workbook_root = package_file.readXml(workbook_part);
  package_file.release([workbook_part]);
  assertXmlRoot(workbook_root, "workbook", MAIN_NAMESPACES, workbook_part);
  const date1904 = xmlBoolean(
    xmlAttribute(xmlChild(workbook_root, "workbookPr") ?? workbook_root, "date1904"),
  );
  const workbook_relationships = package_file.relationships(workbook_part);

  const styles_part = workbook_relationships.find(
    (relationship) =>
      relationshipTypeMatches(relationship.type, "styles") && !relationship.external,
  )?.target;
  const shared_strings_part = workbook_relationships.find(
    (relationship) =>
      relationshipTypeMatches(relationship.type, "sharedStrings") && !relationship.external,
  )?.target;
  const theme_part = workbook_relationships.find(
    (relationship) => relationshipTypeMatches(relationship.type, "theme") && !relationship.external,
  )?.target;
  const metadata_part = workbook_relationships.find(
    (relationship) =>
      relationshipTypeMatches(relationship.type, "sheetMetadata") && !relationship.external,
  )?.target;
  const rich_errors = await read_rich_errors(package_file, workbook_relationships);
  // Rich values that are all errors Sheetwrite reads leave nothing behind.
  const rich_errors_read = rich_errors.length > 0 && !rich_errors.includes(undefined);

  // Before the sheets, whose formulas name the links by index.
  const external_links = await readExternalLinks(
    package_file,
    workbook_root,
    workbook_relationships,
    context,
  );
  context.externalBooks = external_links.books;
  const read_link_parts = new Set(external_links.parts.values());
  for (const relationship of workbook_relationships) {
    const external_link = relationshipTypeMatches(relationship.type, "externalLink");
    if (
      relationship.external ||
      ["worksheet", "styles", "sharedStrings", "theme", "sheetMetadata"].some((kind) =>
        relationshipTypeMatches(relationship.type, kind),
      ) ||
      (rich_errors_read && RICH_DATA_RELATIONSHIPS.includes(relationship.type)) ||
      // The data model reader reads the model's relationships and reports what it cannot use;
      // export writes the model part again from them.
      (relationshipTypeMatches(relationship.type, "powerPivotData") &&
        hasExcelDataModel(workbook_root)) ||
      (isRetainedRelationship("workbook", relationship.type) &&
        (!external_link || read_link_parts.has(relationship.target)))
    ) {
      continue;
    }
    emitWarning(context, {
      code: external_link ? "external-relationship" : "unsupported-feature",
      message: external_link
        ? "External-link workbook graph was dropped"
        : `Unsupported workbook relationship ${relationship.type.slice(relationship.type.lastIndexOf("/") + 1)} was dropped`,
      part: relationship.target,
    });
  }

  const style_parts = [styles_part, theme_part].filter(
    (part): part is string => part !== undefined,
  );
  await package_file.load(style_parts);
  const styles = new ParsedStyles(
    styles_part ? package_file.readXml(styles_part) : undefined,
    context,
    theme_part ? package_file.readXml(theme_part) : undefined,
    styles_part ?? "xl/styles.xml",
    theme_part ?? "xl/theme/theme1.xml",
  );
  package_file.release(style_parts);

  let shared_strings: string[];
  if (context.moduleReader) {
    shared_strings = await readModuleSharedStrings(package_file, shared_strings_part, context);
  } else {
    if (shared_strings_part) await package_file.load([shared_strings_part]);
    shared_strings = parseSharedStrings(package_file, shared_strings_part, context);
    if (shared_strings_part) package_file.release([shared_strings_part]);
  }

  // Excel's dynamic arrays are formula cells whose `cm` names this part's metadata.
  if (metadata_part) {
    await package_file.load([metadata_part]);
    const metadata_root = package_file.readXml(metadata_part);
    package_file.release([metadata_part]);
    assertXmlRoot(metadata_root, "metadata", MAIN_NAMESPACES, metadata_part);
    context.dynamicArrayMetadata = dynamicArrayCellMetadata(metadata_root);
    // Excel's newer errors are error cells whose `vm` names this part's value metadata.
    context.richErrorCodes = richValueMetadata(metadata_root).map((index) =>
      index === undefined ? undefined : rich_errors[index],
    );
  }
  return {
    packageFile: package_file,
    workbookPart: workbook_part,
    workbookRoot: workbook_root,
    date1904,
    workbookRelationships: workbook_relationships,
    externalLinks: external_links,
    styles,
    sharedStrings: shared_strings,
  };
}

/**
 * The error each rich value of the workbook holds, by index, from the rich
 * data parts its relationships name; empty without rich values.
 */
async function read_rich_errors(
  package_file: OpcPackage,
  relationships: readonly OpcRelationship[],
): Promise<readonly (RichErrorCode | undefined)[]> {
  const part = (type: string) =>
    relationships.find((relationship) => relationship.type === type && !relationship.external)
      ?.target;
  const values_part = part(RICH_VALUE_REL);
  if (values_part === undefined) return [];
  const structures_part = part(RICH_VALUE_STRUCTURE_REL);
  const parts = structures_part === undefined ? [values_part] : [values_part, structures_part];
  await package_file.load(parts);
  const errors = richErrorCodes(
    package_file.readXml(values_part),
    structures_part === undefined ? undefined : package_file.readXml(structures_part),
  );
  package_file.release(parts);
  return errors;
}

function discover_worksheets(
  package_file: OpcPackage,
  workbook_part: string,
  workbook_root: XmlElement,
  context: XlsxCodecContext,
) {
  const sheet_collection = xmlChild(workbook_root, "sheets");
  if (!sheet_collection) return readerFailure("workbook has no sheet collection");
  const references: WorkbookSheetReference[] = [];
  const sheet_names: string[] = [];
  for (const element of xmlChildren(sheet_collection, "sheet")) {
    const raw_name = xmlAttribute(element, "name");
    const relationship_id = xmlAttribute(element, "id");
    if (raw_name === undefined || !relationship_id) {
      return readerFailure("worksheet declaration is incomplete");
    }
    const validated_name = validateSheetName(decodeXstring(raw_name), sheet_names);
    // Excel refuses to rename a sheet to History, but a file from another
    // program can hold one, and it opens.
    if (!validated_name.ok && validated_name.code !== "reserved") {
      return readerFailure(
        `worksheet name ${JSON.stringify(validated_name.name)} is unsafe or duplicated (${validated_name.code})`,
      );
    }
    const name = validated_name.name;
    sheet_names.push(name);
    const relationship = package_file.relationship(workbook_part, relationship_id);
    if (!relationshipTypeMatches(relationship.type, "worksheet")) {
      return readerFailure(`relationship ${relationship_id} is not a worksheet`);
    }
    const state = xmlAttribute(element, "state");
    if (
      state !== undefined &&
      state !== "visible" &&
      state !== "hidden" &&
      state !== "veryHidden"
    ) {
      return readerFailure(`worksheet ${name} has invalid visibility state ${state}`);
    }
    references.push({ name, state, relationship });
  }

  const metadata_candidates = references.filter((reference) =>
    reference.name.startsWith(META_STEM),
  ).length;
  assertResource(context, "maxSheets", references.length - Math.min(1, metadata_candidates));
  return references;
}

export async function readSourceSheets(loaded: LoadedWorkbookPackage, context: XlsxCodecContext) {
  const {
    packageFile: package_file,
    workbookPart: workbook_part,
    workbookRoot: workbook_root,
    styles,
    sharedStrings: shared_strings,
    date1904,
  } = loaded;
  const references = discover_worksheets(package_file, workbook_part, workbook_root, context);

  const usage: ReaderResourceUsage = { cells: 0, merges: 0 };
  const parsed_sheets: ParsedSheet[] = [];
  for (const reference of references) {
    checkAbort(context);
    const worksheet_part = reference.relationship.target;
    // The worksheet itself is streamed by parseSheet; only its small parts are
    // loaded. A sheet with notes also needs its VML drawings, which say which
    // notes are shown.
    const relationships = package_file
      .relationships(worksheet_part)
      .filter((relationship) => !relationship.external);
    const kinds = relationships.some((relationship) =>
      relationshipTypeMatches(relationship.type, "comments"),
    )
      ? ["comments", "table", "vmlDrawing"]
      : ["table"];
    const parts = relationships
      .filter((relationship) =>
        kinds.some((kind) => relationshipTypeMatches(relationship.type, kind)),
      )
      .map((relationship) => relationship.target);
    await package_file.load(parts);
    try {
      parsed_sheets.push(
        await parseSheet(package_file, reference, styles, shared_strings, context, usage, date1904),
      );
    } finally {
      package_file.release(parts);
    }
  }

  let metadata: WorkbookSnapshot | null = null;
  let metadata_index = -1;
  for (const [index, sheet] of parsed_sheets.entries()) {
    const parsed = metadataFromSheet(sheet, context);
    if (parsed) {
      metadata = parsed;
      metadata_index = index;
      break;
    }
  }

  const source_sheets = parsed_sheets.filter((_sheet, index) => index !== metadata_index);
  const source_references = references.filter((_sheet, index) => index !== metadata_index);
  assertResource(context, "maxSheets", source_sheets.length);
  if (source_sheets.length === 0)
    throw new RangeError("Sheetwrite: XLSX workbook has no worksheets");
  if (
    source_references.every(
      (reference) => reference.state === "hidden" || reference.state === "veryHidden",
    )
  ) {
    return readerFailure("workbook requires at least one visible worksheet");
  }

  let source_cell_count = 0;
  let source_table_count = 0;
  for (const source of source_sheets) {
    source_cell_count += source.cells.length;
    source_table_count += source.tables.length;
    assertResource(context, "maxCells", source_cell_count);
    if (source_table_count > DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS.maxTables) {
      return readerFailure(
        `workbook exceeds the table limit ${DEFAULT_WORKBOOK_TABLE_RESOURCE_LIMITS.maxTables}`,
      );
    }
  }
  warn_query_tables(source_sheets, context);
  return { references, sourceReferences: source_references, sourceSheets: source_sheets, metadata };
}

/**
 * One warning for all the tables an Excel query fills: their data is read and
 * their queryTable parts are kept for export, but nothing refreshes them here.
 */
function warn_query_tables(sheets: readonly ParsedSheet[], context: XlsxCodecContext): void {
  const filled = sheets.flatMap((sheet) =>
    sheet.tables
      .filter((table) => table.unsupportedFeatures?.includes("query-table"))
      .map((table) => ({ sheet: sheet.name, table: table.name })),
  );
  const [first] = filled;
  if (!first) return;
  const names = filled.map((entry) => entry.table);
  const message =
    names.length === 1
      ? `Table ${first.table} gets its data from an Excel query: its data was imported and the query link is kept for Excel, but Sheetwrite does not refresh it`
      : `Tables ${names.slice(0, -1).join(", ")} and ${names.at(-1)} get their data from Excel queries: their data was imported and the query links are kept for Excel, but Sheetwrite does not refresh them`;
  emitWarning(context, {
    code: "unsupported-feature",
    message,
    ...(filled.every((entry) => entry.sheet === first.sheet) ? { sheet: first.sheet } : {}),
  });
}
