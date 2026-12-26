/*
 * Writes `xl/model/item.data`, the Excel data model part ([MS-XLDM]), from
 * a model description: tables of typed columns, one-to-many relationships
 * and DAX measures. A table is loaded from a worksheet table, or by a Power
 * Query query through a data source that names the query's connection. This
 * module and the ones it imports load only when a workbook has a data model
 * to write.
 *
 * File and folder names follow 2.2; each object's version, which its file
 * names repeat, is the one a freshly created Excel model gives it.
 */

import { MASHUP_PROVIDER } from "../query-connection.js";
import {
  columnDataFile,
  dictionaryFile,
  type DictionaryType,
  FIRST_DATA_ID,
  fitsInt32,
  hashEncode,
  type HashEncodedColumn,
  hierarchyLayout,
  idToPositionFile,
  maxDataId,
  type ModelValue,
  type PackedSegment,
  positionToIdFile,
  relationshipIndexFile,
  rowNumberFile,
  SEGMENT_ROWS,
  segmentRows,
  userHierarchyColumnFile,
  userHierarchyStore,
  XM_TYPE_LONG,
  XM_TYPE_REAL,
  XM_TYPE_STRING,
} from "./column-store.js";
import {
  type ModelBackup,
  type ModelBackupFile,
  type ModelBackupGroup,
  writeModelBackup,
} from "./container.js";
import { cryptKeyBytes, encryptDataSourceText } from "./data-source-cipher.js";
import * as template from "./templates.js";

/** The model types a worksheet column can have, as Excel's Power Pivot names them. */
export type ModelColumnType = "text" | "wholeNumber" | "decimalNumber" | "date" | "boolean";

/**
 * One column of a model table: its `values`, or the data identifiers and
 * dictionary of a column Excel's model stored (`encoded`), which are written
 * as they are, without a value per row.
 */
export type ModelColumn = {
  readonly name: string;
  /** The stable ID of its table column or calculated column, by which pivots name it. */
  readonly id?: string;
  readonly type: ModelColumnType;
  /** A calculated column's DAX formula, without a leading `=`; its values are the formula's. */
  readonly expression?: string;
} & (
  | {
      /** One value per row; a date is its serial number, a true/false value a boolean. */
      readonly values: readonly ModelValue[];
      readonly encoded?: undefined;
    }
  | { readonly encoded: HashEncodedColumn; readonly values?: undefined }
);

/** Every value a column holds, each at least once, a blank as `null`. */
export function heldValues(column: ModelColumn): readonly ModelValue[] {
  if (column.encoded === undefined) return column.values;
  return column.encoded.hasBlanks ? [...column.encoded.values, null] : column.encoded.values;
}

/** The Power Query query that loads a model table, and the connection that names it. */
interface ModelQuery {
  /** The query's name in the workbook's mashup, which the connection string's `Location=` names. */
  readonly name: string;
  /** The workbook connection of the query, `Query - <name>`, which the data source is named after. */
  readonly connection: string;
  /** A lower-case GUID: the data source's ID, which the connection's `x15:connection id` repeats. */
  readonly dataSourceId: string;
}

/**
 * One table of the model, loaded from a worksheet table of the same name, or
 * by `query`. Its values are what the table holds, so the model shows them
 * before a refresh.
 */
export interface ModelTable {
  readonly name: string;
  readonly columns: readonly ModelColumn[];
  readonly query?: ModelQuery;
  /**
   * The position of the date column when the table is marked as a date
   * table; its values are unique dates.
   */
  readonly dateColumn?: number;
}

/** A one-to-many relationship, by table and column positions. */
export interface ModelRelationship {
  /** A lower-case GUID, unique in the model. */
  readonly id: string;
  /** Many side. */
  readonly fromTable: number;
  readonly fromColumn: number;
  /** One side: its key column has no blanks and no repeated values. */
  readonly toTable: number;
  readonly toColumn: number;
  /**
   * Whether filters follow it. Excel keeps an inactive relationship in its
   * tables' definitions and leaves it out of the measure groups, so a
   * measure reaches it only through `USERELATIONSHIP`.
   */
  readonly active: boolean;
}

/** A DAX measure. */
export interface ModelMeasure {
  readonly name: string;
  /** The home table's position. */
  readonly table: number;
  /** The DAX expression, without a leading `=`. */
  readonly expression: string;
}

/** A hierarchy of a model table, as Power Pivot's: some of its columns in order. */
export interface ModelHierarchy {
  readonly name: string;
  /** Its table's position. */
  readonly table: number;
  /** Its levels' column positions in that table, outermost first. */
  readonly levels: readonly number[];
}

/** How an implicit measure aggregates its column, as Excel's annotation names it. */
export type ModelAggregation = "Sum" | "Count" | "Average" | "Min" | "Max";

/**
 * A measure Excel creates when a pivot over the model summarizes a column,
 * such as Sum of Amount: hidden from the field list, marked implicit.
 */
export interface ModelImplicitMeasure {
  readonly name: string;
  readonly table: number;
  readonly column: number;
  readonly aggregation: ModelAggregation;
}

/** Everything the part holds. */
export interface Model {
  /** A lower-case GUID that names the model's database. */
  readonly databaseId: string;
  readonly tables: readonly ModelTable[];
  readonly relationships: readonly ModelRelationship[];
  readonly measures: readonly ModelMeasure[];
  readonly implicitMeasures?: readonly ModelImplicitMeasure[];
  readonly hierarchies?: readonly ModelHierarchy[];
}

/** What a pivot over the model names: also Excel's own model, of which only the names are known. */
export interface ModelNames {
  readonly tables: readonly Pick<ModelTable, "name" | "columns">[];
  readonly relationships: readonly Pick<ModelRelationship, "fromTable" | "toTable" | "active">[];
  readonly measures: readonly Pick<ModelMeasure, "name" | "table">[];
  /** In Excel's own model, all it has: a pivot can name no other. */
  readonly implicitMeasures?: readonly ModelImplicitMeasure[];
}

/** The DAX function of each implicit aggregation. */
export const AGGREGATION_FUNCTIONS: Readonly<Record<ModelAggregation, string>> = {
  Sum: "SUM",
  Count: "COUNTA",
  Average: "AVERAGE",
  Min: "MIN",
  Max: "MAX",
};

/** How each model type is stored ([MS-XLDM] 2.5.2.8.1 DBType and XMType; the DDL data type). */
interface TypeStorage {
  /** OLE DB type: DBTYPE_WSTR 130, DBTYPE_I8 20, DBTYPE_R8 5, DBTYPE_DATE 7, DBTYPE_BOOL 11. */
  readonly dbType: number;
  readonly dictionary: DictionaryType;
  /** [MS-SSAS] DDL `DataType` of the column's key. */
  readonly dataType: string;
}

const TYPE_STORAGE: Readonly<Record<ModelColumnType, TypeStorage>> = {
  text: { dbType: 130, dictionary: XM_TYPE_STRING, dataType: "WChar" },
  wholeNumber: { dbType: 20, dictionary: XM_TYPE_LONG, dataType: "BigInt" },
  decimalNumber: { dbType: 5, dictionary: XM_TYPE_REAL, dataType: "Double" },
  date: { dbType: 7, dictionary: XM_TYPE_REAL, dataType: "Date" },
  boolean: { dbType: 11, dictionary: XM_TYPE_LONG, dataType: "Boolean" },
};

/**
 * Column names, without case, that Analysis Services reserves for member
 * properties. Excel 16.0.20625 names the attribute relationship of such a
 * column with a trailing `_`; under the bare name, refreshing the model fails
 * with "'ID' is one of the reserved words".
 */
const RESERVED_PROPERTY_NAMES: Readonly<Record<string, true>> = {
  id: true,
  key: true,
  name: true,
  unique_name: true,
  member_caption: true,
  member_name: true,
  member_unique_name: true,
  member_value: true,
};

/** `OriginalMinSegmentDataID` of a column's statistics: the blank's identifier. */
const BLANK_SEGMENT_DATA_ID = 2;
/** `OriginalMinSegmentDataID` of a column of blanks only, which has no value (Excel's INT_MIN). */
const NO_SEGMENT_DATA_ID = -2147483648;
/** Creation and processing time written into every object: fixed, so an export is reproducible. */
const MODEL_TIME = "2026-01-01T00:00:00";
/**
 * The key that encrypts the database's data source password ([MS-XLDM]
 * 2.1.2.4), and that password, from the same Excel-made model: the pair has
 * to match, and neither depends on the model's contents.
 */
const CRYPT_KEY_HEX =
  "98bc215d2d8de64ea8e5d038aac94441040000003000000050000000100000000100000007000000ffffffff00000000010200000366000000a400008975b90e08ae3ea24cc75d3431027fec79bfd92008ea70850004b6c04b4f15f148054f0ae46dff619cad6fe73cd84d545221ec387e0dc854fd2e53962c1d02000000000098bc215d2d8de64ea8e5d038aac94441";
/** SdfFileGroupClassEnum (2.1.2.3.1.3.1.1). */
const GROUP_CLASS = {
  database: 100002,
  dataSource: 100003,
  dimension: 100006,
  cube: 100010,
  measureGroup: 100016,
  partition: 100021,
  dataSourceView: 100053,
  mdxScript: 100060,
} as const;
/** The initialization vector of each encrypted text, in bytes. */
const IV_BYTES = 8;
/** How each type's values are formatted in a query table's dimension: its format annotation and format string. */
const QUERY_FORMATS: Readonly<Record<ModelColumnType, { format: string; formatString?: string }>> =
  {
    text: { format: "Text" },
    wholeNumber: { format: "General" },
    decimalNumber: { format: "General" },
    date: { format: "DateTimeGeneral", formatString: "General Date" },
    boolean: { format: "Boolean", formatString: '"TRUE";"TRUE";"FALSE"' },
  };
/** The XML Schema type of each type's column in the data source view; text has its own element. */
const VIEW_TYPES: Readonly<Record<ModelColumnType, string>> = {
  text: "",
  wholeNumber: "xs:long",
  decimalNumber: "xs:double",
  date: "xs:dateTime",
  boolean: "xs:boolean",
};

const ENCODER = new TextEncoder();

function escape_xml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/** A template with each `{{TOKEN}}` replaced by its field; every token must have one. */
function fill_template(text: string, fields: Readonly<Record<string, string | number>>): string {
  return text.replace(/\{\{([A-Z_]+)\}\}/g, (_token, name: string) => {
    const value = fields[name];
    if (value === undefined) throw new Error(`model template field ${name} is missing`);
    return String(value);
  });
}

/**
 * Whether a character may start an XML name, or continue one: letters and
 * `_`, then digits, marks, `.`, `-` and the middle dot too (XML 1.0, 4th
 * edition, which .NET follows).
 */
const XML_NAME_START = /[\p{L}_]/u;
const XML_NAME_PART = /[\p{N}\p{M}.\-\u00B7]/u;
/** An escape `_xHHHH_` that an underscore would start, which the encoding escapes itself. */
const XML_NAME_ESCAPE = /^_x[0-9A-Fa-f]{4}_/u;

/**
 * `name` as an XML name, as .NET's `XmlConvert.EncodeLocalName` writes it and
 * Excel's data source view names its tables and columns: each character a
 * name cannot hold, and an underscore that starts an escape, becomes
 * `_xHHHH_` (`Unit Price` becomes `Unit_x0020_Price`).
 */
function xml_name(name: string): string {
  let encoded = "";
  for (let index = 0; index < name.length; index += 1) {
    const character = name.charAt(index);
    const allowed = XML_NAME_START.test(character) || (index > 0 && XML_NAME_PART.test(character));
    if (allowed && !(character === "_" && XML_NAME_ESCAPE.test(name.slice(index)))) {
      encoded += character;
    } else {
      encoded += `_x${character.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0")}_`;
    }
  }
  return encoded;
}

/** The row number column of a table: Excel names it `__XL_RowNumber` in a table a query loads. */
function row_number_name(table: ModelTable | undefined): string {
  return table?.query ? "__XL_RowNumber" : "RowNumber";
}

/** Deterministic upper-case GUIDs for `ObjectID`s: unique within the part. */
class ObjectIds {
  private next = 1;

  take(): string {
    const serial = (this.next++).toString(16).toUpperCase().padStart(12, "0");
    return `5E3E0000-0000-4000-8000-${serial}`;
  }
}

/** `A`, `B`, … `Z`, `AA`: Excel's short column identifiers, by position. */
function short_column_id(index: number): string {
  let id = "";
  for (let rest = index + 1; rest > 0; rest = Math.floor((rest - 1) / 26)) {
    id = String.fromCharCode(65 + ((rest - 1) % 26)) + id;
  }
  return id;
}

/** How a column takes part in relationships, which sets several of its statistics. */
type ColumnRole = "key" | "foreignKey" | "plain";

/** One column's encoding and its role. */
interface EncodedColumn {
  readonly column: ModelColumn;
  readonly storage: TypeStorage;
  readonly encoded: HashEncodedColumn;
  readonly role: ColumnRole;
}

/** The DAX table reference `'Name'` ([MS-DAX] quoting doubles an apostrophe). */
function dax_table(name: string): string {
  return `'${name.replaceAll("'", "''")}'`;
}

/** Dictionary values as the dictionary stores them: dates as serials, booleans as 0 and 1. */
function stored_values(column: EncodedColumn): readonly (string | number | boolean)[] {
  if (column.column.type === "boolean")
    return column.encoded.values.map((value) => (value ? 1 : 0));
  return column.encoded.values;
}

function dictionary_metadata(column: EncodedColumn): { className: string; flags: string } {
  const { dictionary } = column.storage;
  if (dictionary === XM_TYPE_STRING) {
    return {
      className: "XMHashDataDictionary&lt;XM_String>",
      flags: '<DictionaryFlags xsi:type="xsd:long">3</DictionaryFlags>',
    };
  }
  if (dictionary === XM_TYPE_REAL)
    return { className: "XMHashDataDictionary&lt;XM_Real>", flags: "" };
  const narrow = fitsInt32(stored_values(column));
  return {
    className: "XMHashDataDictionary&lt;XM_Long>",
    flags: `<OperatingOn32 xsi:type="xsd:boolean">${narrow}</OperatingOn32>`,
  };
}

/**
 * The data type, size, null processing and source of the key of a column of
 * `table`. A calculated column's key is its expression, as Excel writes one:
 * of type `Empty`, which the model sets when it calculates the column. In a
 * table a query loads, a column's key binds to its column in the data source
 * view, with Excel's size: 32,766 characters for text, none (-1) otherwise.
 */
function key_fields(
  table: ModelTable | undefined,
  column: EncodedColumn,
  null_processing: string,
): Record<"DATA_SIZE" | "DATA_TYPE" | "NULL_PROCESSING" | "SOURCE" | "XML_CHARACTERS", string> {
  const expression = column.column.expression;
  if (expression !== undefined) {
    return {
      DATA_TYPE: "Empty",
      DATA_SIZE: "0",
      NULL_PROCESSING: "Automatic",
      XML_CHARACTERS: "",
      SOURCE: `<Source xsi:type="ddl200_200:ExpressionBinding"><Expression>${escape_xml(expression)}</Expression></Source>`,
    };
  }
  const fields = {
    DATA_TYPE: column.storage.dataType,
    NULL_PROCESSING: null_processing,
  };
  if (!table?.query) return { ...fields, DATA_SIZE: "0", XML_CHARACTERS: "", SOURCE: "" };
  return {
    ...fields,
    DATA_SIZE: column.column.type === "text" ? "32766" : "-1",
    XML_CHARACTERS: template.QUERY_XML_CHARACTERS,
    SOURCE: fill_template(template.COLUMN_BINDING, {
      TABLE: escape_xml(xml_name(table.name)),
      COLUMN: escape_xml(xml_name(column.column.name)),
    }),
  };
}

/**
 * The `XMRawColumn` of a column in its table store (2.5.2.3), with the
 * segments of its data file. A column of blanks only has no dictionary file,
 * and Excel marks its statistics as having no value.
 */
function table_column_xml(
  table: string,
  column: EncodedColumn,
  segments: readonly PackedSegment[],
): string {
  const { encoded, role } = column;
  const dictionary = dictionary_metadata(column);
  const text = column.storage.dictionary === XM_TYPE_STRING;
  const blank_only = encoded.values.length === 0;
  const original_min_id = blank_only ? NO_SEGMENT_DATA_ID : BLANK_SEGMENT_DATA_ID;
  return fill_template(template.TABLE_COLUMN, {
    TABLE: escape_xml(table),
    COLUMN: escape_xml(column.column.name),
    // Excel's settings: 3073 for a calculated column, 1025 for another.
    SETTINGS: column.column.expression === undefined ? 1025 : 3073,
    // Excel's flags: 8 for a column, 11 for a relationship's key column.
    COLUMN_FLAGS: role === "key" ? 11 : 8,
    POSITIONS: encoded.sortedIds.length,
    USAGE: role === "key" ? 0 : role === "foreignKey" ? 1 : 3,
    DB_TYPE: column.storage.dbType,
    XM_TYPE: column.storage.dictionary,
    // Excel marks a non-text key column hash-encoded and unique; a text key is hash-encoded anyway.
    ENCODING_HINT: role === "key" && !text ? 1 : 0,
    MAX_ID: maxDataId(encoded),
    MIN_ID: blank_only ? BLANK_SEGMENT_DATA_ID : FIRST_DATA_ID,
    ORIGINAL_MIN_ID: original_min_id,
    HAS_BLANKS: String(encoded.hasBlanks),
    UNIQUE: String(role === "key" && !text),
    ROW_COUNT: encoded.rowIds.length,
    SEGMENT_COUNT: segments.length,
    SEGMENTS: segments
      .map((segment) =>
        fill_template(template.COLUMN_SEGMENT, {
          ROW_COUNT: segment.rows,
          MASK: blank_only ? 1 : 0,
          WIDTH: segment.width,
          MIN: segment.min,
          MIN_ID: blank_only ? BLANK_SEGMENT_DATA_ID : segment.minId,
          MAX_ID: segment.maxId,
          ORIGINAL_MIN_ID: original_min_id,
          HAS_BLANKS: String(segment.hasBlanks),
        }),
      )
      .join(""),
    DICTIONARY_NAME: blank_only
      ? ""
      : ` name="0.${escape_xml(table)}.${escape_xml(column.column.name)}.dictionary"`,
    DICTIONARY_CLASS: dictionary.className,
    DICTIONARY_FLAGS: dictionary.flags,
  });
}

/** The files of one column: data, dictionary, and its hierarchy table store. */
function column_files(
  folder: string,
  table: string,
  column: EncodedColumn,
): {
  files: ModelBackupFile[];
  tableXml: string;
} {
  const name = column.column.name;
  const packed = columnDataFile(column.encoded.rowIds);
  const layout = hierarchyLayout(column.encoded);
  const segment = (records: number) =>
    fill_template(template.HIERARCHY_SEGMENT, { RECORDS: records });
  const segments: string[] = [];
  for (let index = 0; index < layout.segments; index += 1) {
    const start = index * layout.recordsPerSegment;
    segments.push(segment(Math.min(layout.recordsPerSegment, layout.records - start)));
  }
  const hierarchy = fill_template(template.HIERARCHY_TABLE, {
    TABLE: escape_xml(table),
    COLUMN: escape_xml(name),
    SEGMENT_COUNT: layout.segments,
    RECORDS: layout.records,
    RECORDS_PER_SEGMENT: layout.recordsPerSegment,
    SEGMENTS: segments.join(""),
  });
  const store = `H$${table}$${name}`;
  // A column of blanks only has no dictionary file, as Excel writes one.
  const dictionary =
    column.encoded.values.length === 0
      ? []
      : [
          {
            path: `${folder}\\0.${table}.${name}.dictionary`,
            content: dictionaryFile(column.storage.dictionary, stored_values(column)),
          },
        ];
  return {
    files: [
      { path: `${folder}\\0.${table}.${name}.0.idf`, content: packed.file },
      ...dictionary,
      { path: `${folder}\\${store}.0.tbl.xml`, content: ENCODER.encode(hierarchy) },
      {
        path: `${folder}\\0.${store}.POS_TO_ID.0.idf`,
        content: positionToIdFile(column.encoded, layout),
      },
      {
        path: `${folder}\\0.${store}.ID_TO_POS.0.idf`,
        content: idToPositionFile(column.encoded, layout),
      },
    ],
    tableXml: table_column_xml(table, column, packed.segments),
  };
}

/** Everything the per-table files share. */
interface ModelContext {
  readonly model: Model;
  readonly databaseFolder: string;
  readonly ids: ObjectIds;
  readonly encoded: readonly (readonly EncodedColumn[])[];
}

/**
 * A column's role: the one-side key of a relationship, or a date table's
 * date column, is a key, unique and without blanks; a many-side key is a
 * foreign key.
 */
function column_roles(model: Model, table: number, column: number): ColumnRole {
  if (model.tables[table]?.dateColumn === column) return "key";
  for (const relationship of model.relationships) {
    if (relationship.toTable === table && relationship.toColumn === column) return "key";
  }
  for (const relationship of model.relationships) {
    if (relationship.fromTable === table && relationship.fromColumn === column) return "foreignKey";
  }
  return "plain";
}

/** For each data identifier of the many-side column, the one-side row with that key, or -1. */
function relationship_rows(context: ModelContext, relationship: ModelRelationship): Int32Array {
  const from = context.encoded[relationship.fromTable]?.[relationship.fromColumn];
  const to = context.encoded[relationship.toTable]?.[relationship.toColumn];
  const rows = new Int32Array(from === undefined ? 0 : maxDataId(from.encoded) + 1).fill(-1);
  if (from === undefined || to === undefined) return rows;
  const key_rows = new Map<string, number>();
  for (const [row, id] of to.encoded.rowIds.entries()) {
    const value = to.encoded.values[id - FIRST_DATA_ID];
    if (value !== undefined && !key_rows.has(key_text(value))) key_rows.set(key_text(value), row);
  }
  for (const [index, value] of from.encoded.values.entries()) {
    rows[FIRST_DATA_ID + index] = key_rows.get(key_text(value)) ?? -1;
  }
  return rows;
}

/** Keys match as the model compares them: text without case. */
function key_text(value: string | number | boolean): string {
  return typeof value === "string" ? `s${value.toLowerCase()}` : `${typeof value}${String(value)}`;
}

/** The columns of a user hierarchy's table store: name, settings and Min, as Excel writes them. */
const USER_HIERARCHY_COLUMNS = [
  { column: "MULTI_LEVEL_ID", settings: 16, min: 0 },
  { column: "PARENT_POS", settings: 8, min: -1 },
  { column: "FIRST_CHILD_POS", settings: 9, min: -1 },
  { column: "CHILD_COUNT", settings: 17, min: -1 },
] as const;

/** `<Hierarchies/>`, or `elements` in `<Hierarchies>`. */
function hierarchies_xml(elements: readonly string[]): string {
  return elements.length === 0
    ? "<Hierarchies/>"
    : `<Hierarchies>${elements.join("")}</Hierarchies>`;
}

/**
 * The files and metadata of the hierarchies of table `table_index`: each
 * one's table store (`U$<table>$<hierarchy>`) and its four columns, its
 * entry in the table's store, and its definition in the dimension.
 */
function hierarchy_parts(
  folder: string,
  table: string,
  columns: readonly EncodedColumn[],
  hierarchies: readonly ModelHierarchy[] | undefined,
  table_index: number,
): { files: ModelBackupFile[]; tableXml: string; dimensionXml: string } {
  const files: ModelBackupFile[] = [];
  const table_xml: string[] = [];
  const dimension_xml: string[] = [];
  for (const hierarchy of hierarchies ?? []) {
    if (hierarchy.table !== table_index) continue;
    const levels = hierarchy.levels.flatMap((position) => {
      const column = columns[position];
      return column === undefined ? [] : [column];
    });
    const store = userHierarchyStore(levels.map((level) => level.encoded));
    const values = [
      store.multiLevelIds,
      store.parentPositions,
      store.firstChildPositions,
      store.childCounts,
    ];
    const name = `U$${table}$${hierarchy.name}`;
    const fields = { TABLE: escape_xml(table), HIERARCHY: escape_xml(hierarchy.name) };
    const column_xml = USER_HIERARCHY_COLUMNS.map(({ column, settings, min }, index) => {
      files.push({
        path: `${folder}\\0.${name}.${column}.0.idf`,
        content: userHierarchyColumnFile(values[index] ?? new Int32Array(), min),
      });
      return fill_template(template.USER_HIERARCHY_COLUMN, {
        ...fields,
        COLUMN: column,
        SETTINGS: settings,
        MIN: min,
        RECORDS: store.multiLevelIds.length,
      });
    });
    files.push({
      path: `${folder}\\${name}.0.tbl.xml`,
      content: ENCODER.encode(
        fill_template(template.USER_HIERARCHY_TABLE, {
          ...fields,
          RECORDS: store.multiLevelIds.length,
          COLUMNS: column_xml.join(""),
        }),
      ),
    });
    const table_store = levels
      .map((level, index) => `$${level.column.name}$${store.levelStarts[index] ?? 0}`)
      .join("");
    table_xml.push(
      fill_template(template.TABLE_USER_HIERARCHY, {
        ...fields,
        TABLE_STORE: escape_xml(`${table_store}$`),
      }),
    );
    dimension_xml.push(
      fill_template(template.DIMENSION_HIERARCHY, {
        HIERARCHY: escape_xml(hierarchy.name),
        LEVELS: levels
          .map((level) =>
            fill_template(template.DIMENSION_LEVEL, { COLUMN: escape_xml(level.column.name) }),
          )
          .join(""),
      }),
    );
  }
  return {
    files,
    tableXml: table_xml.join(""),
    dimensionXml: hierarchies_xml(dimension_xml),
  };
}

function dimension_group(context: ModelContext, table_index: number): ModelBackupGroup {
  const { model, databaseFolder: database_folder } = context;
  const table = model.tables[table_index];
  const columns = context.encoded[table_index] ?? [];
  const name = table?.name ?? "";
  const folder = `${database_folder}\\${name}.0.dim`;
  const data_files: ModelBackupFile[] = [];
  const column_xml: string[] = [];
  for (const column of columns) {
    const files = column_files(folder, name, column);
    data_files.push(...files.files);
    column_xml.push(files.tableXml);
  }
  const row_count = columns[0]?.encoded.rowIds.length ?? 0;
  const row_number = row_number_name(table);
  data_files.push({
    path: `${folder}\\0.${name}.${row_number}.0.idf`,
    content: rowNumberFile(row_count),
  });
  const segment_rows = segmentRows(row_count);
  let first_row = 0;
  const row_number_segments = segment_rows.map((rows) => {
    const min_id = first_row + FIRST_DATA_ID;
    first_row += rows;
    return fill_template(template.ROW_NUMBER_SEGMENT, {
      ROW_COUNT: rows,
      MIN_ID: min_id,
      MAX_ID: min_id + rows - 1,
    });
  });
  column_xml.push(
    fill_template(template.TABLE_ROW_NUMBER, {
      TABLE: escape_xml(name),
      ROW_COUNT: row_count,
      ROW_NUMBER: row_number,
      MAX_ID: row_count + FIRST_DATA_ID - 1,
      SEGMENT_COUNT: segment_rows.length,
      SEGMENTS: row_number_segments.join(""),
    }),
  );

  const outgoing = model.relationships.filter(
    (relationship) => relationship.fromTable === table_index,
  );
  const relationship_xml: string[] = [];
  const dimension_relationships: string[] = [];
  for (const relationship of outgoing) {
    const index = relationshipIndexFile(relationship_rows(context, relationship));
    const fields = relationship_fields(model, relationship);
    const store = `R$${name}$${relationship.id}`;
    data_files.push(
      { path: `${folder}\\0.${store}.INDEX.0.idf`, content: index.file },
      {
        path: `${folder}\\${store}.0.tbl.xml`,
        content: ENCODER.encode(
          fill_template(template.RELATIONSHIP_TABLE, {
            ...fields,
            INDEX_RECORDS: index.records,
            WIDTH: index.width,
          }),
        ),
      },
    );
    relationship_xml.push(
      fill_template(template.TABLE_RELATIONSHIP, { ...fields, INDEX_RECORDS: index.records }),
    );
    dimension_relationships.push(fill_template(template.DIMENSION_RELATIONSHIP, fields));
  }

  const hierarchies = hierarchy_parts(folder, name, columns, model.hierarchies, table_index);
  data_files.push(...hierarchies.files);
  const store = fill_template(template.TABLE_STORE, {
    TABLE: escape_xml(name),
    SEGMENT_MAP:
      segment_rows.length === 1
        ? fill_template(template.SEGMENT_MAP_ONE, { ROW_COUNT: row_count })
        : fill_template(template.SEGMENT_MAP_EQUAL, {
            ROW_COUNT: row_count,
            SEGMENT_COUNT: segment_rows.length,
            SEGMENT_ROWS: SEGMENT_ROWS,
          }),
    COLUMNS: column_xml.join(""),
    RELATIONSHIPS: relationship_xml.join(""),
    USER_HIERARCHIES: hierarchies.tableXml,
  });
  data_files.push({ path: `${folder}\\${name}.0.tbl.xml`, content: ENCODER.encode(store) });

  // A date table is a time dimension whose date column is a date attribute
  // that names each row once.
  const date_column = table?.dateColumn;
  // A query table's attribute carries its type's format, where a worksheet
  // table's carries its short column ID.
  const attributes = columns.map((column, index) => {
    const query_format = table?.query ? QUERY_FORMATS[column.column.type] : undefined;
    return fill_template(template.DIMENSION_ATTRIBUTE, {
      COLUMN: escape_xml(column.column.name),
      ANNOTATION: query_format
        ? fill_template(template.FORMAT_ANNOTATION, { FORMAT: query_format.format })
        : fill_template(template.SHORT_COLUMN_ID_ANNOTATION, { SHORT_ID: short_column_id(index) }),
      FORMAT_STRING:
        query_format?.formatString === undefined
          ? ""
          : `<ddl300_300:FormatString>${escape_xml(query_format.formatString)}</ddl300_300:FormatString>`,
      ATTRIBUTE_TYPE: index === date_column ? "Date" : "Regular",
      ...key_fields(table, column, column.role === "key" ? "Error" : "Preserve"),
      NAME_NULL_PROCESSING: column.column.expression === undefined ? "ZeroOrBlank" : "Automatic",
      INFERRED_TYPE:
        column.column.expression === undefined
          ? ""
          : `<ddl200:InferredDatatype>${column.storage.dataType}</ddl200:InferredDatatype>`,
    });
  });
  const attribute_relationships = columns.map((column) =>
    fill_template(template.DIMENSION_ATTRIBUTE_RELATIONSHIP, {
      COLUMN: escape_xml(column.column.name),
      // Excel adds `_` to the name of a relationship to a column whose name is
      // a reserved member property, such as `ID_`.
      RELATIONSHIP_NAME: escape_xml(
        RESERVED_PROPERTY_NAMES[column.column.name.toLowerCase()] === true
          ? `${column.column.name}_`
          : column.column.name,
      ),
      CARDINALITY: column.role === "key" ? "One" : "Many",
    }),
  );
  attributes.push(
    fill_template(template.DIMENSION_ROW_NUMBER, {
      ATTRIBUTE_RELATIONSHIPS: attribute_relationships.join(""),
      ROW_NUMBER: row_number,
    }),
  );
  const estimated_size = data_files.reduce((size, file) => size + file.content.length, 0);
  const object_id = context.ids.take();
  const definition = fill_template(template.DIMENSION, {
    DATABASE_ID: model.databaseId,
    ANNOTATIONS: table?.query ? template.QUERY_ANNOTATIONS : "",
    SOURCE: table?.query ? template.DATA_SOURCE_VIEW_BINDING : "",
    TABLE: escape_xml(name),
    DIMENSION_TYPE: date_column === undefined ? "Regular" : "Time",
    TIME: MODEL_TIME,
    OBJECT_ID: object_id,
    ORDINAL: table_index,
    DATA_FILES: escape_xml(data_files.map((file) => file.path.slice(folder.length + 1)).join(";")),
    ESTIMATED_SIZE: estimated_size,
    ATTRIBUTES: attributes.join(""),
    HIERARCHIES: hierarchies.dimensionXml,
    RELATIONSHIPS:
      dimension_relationships.length > 0
        ? `<ddl300_300:Relationships>${dimension_relationships.join("")}</ddl300_300:Relationships>`
        : "",
  });
  const info = fill_template(template.DIMENSION_INFO, {
    PROPERTIES: template.DIMENSION_INFO_PROPERTY.repeat(columns.length + 1),
  });
  return {
    objectClass: GROUP_CLASS.dimension,
    id: name,
    name,
    objectVersion: 1,
    folder,
    objectId: object_id,
    files: [
      { path: `${database_folder}\\${name}.1.dim.xml`, content: ENCODER.encode(definition) },
      { path: `${folder}\\info.1.xml`, content: ENCODER.encode(info) },
      ...data_files,
    ],
  };
}

function relationship_fields(
  model: Model,
  relationship: ModelRelationship,
): Record<string, string> {
  const from = model.tables[relationship.fromTable];
  const to = model.tables[relationship.toTable];
  return {
    RELATIONSHIP_ID: relationship.id,
    FROM_TABLE: escape_xml(from?.name ?? ""),
    FROM_COLUMN: escape_xml(from?.columns[relationship.fromColumn]?.name ?? ""),
    TO_TABLE: escape_xml(to?.name ?? ""),
    TO_COLUMN: escape_xml(to?.columns[relationship.toColumn]?.name ?? ""),
  };
}

/**
 * The active relationships a table's rows reach, many side to one side, in
 * the order a breadth-first walk meets them: its own, then those of the
 * tables they reach. Each related table is reached once.
 */
function reachable_relationships(model: Model, table_index: number): ModelRelationship[] {
  const reached: ModelRelationship[] = [];
  const seen = new Set([table_index]);
  for (let queue = [table_index]; queue.length > 0;) {
    const next: number[] = [];
    for (const table of queue) {
      for (const relationship of model.relationships) {
        if (!relationship.active || relationship.fromTable !== table) continue;
        if (seen.has(relationship.toTable)) continue;
        seen.add(relationship.toTable);
        reached.push(relationship);
        next.push(relationship.toTable);
      }
    }
    queue = next;
  }
  return reached;
}

/**
 * A reference dimension of a measure group: a related table, joined through
 * the table on the relationship's many side. A table related through
 * another one is an indirect reference, which Excel writes without the
 * relationship's ID.
 */
function reference_dimension_xml(
  context: ModelContext,
  relationship: ModelRelationship,
  direct: boolean,
): string {
  const { model } = context;
  const table = model.tables[relationship.toTable];
  const attributes = (context.encoded[relationship.toTable] ?? []).map((column, column_index) => {
    const granularity = column_index === relationship.toColumn;
    return fill_template(template.GROUP_REFERENCE_ATTRIBUTE, {
      COLUMN: escape_xml(column.column.name),
      ATTRIBUTE_TYPE: granularity ? "Granularity" : "Regular",
      ...key_fields(table, column, granularity || column.role === "key" ? "Error" : "Preserve"),
    });
  });
  attributes.push(
    fill_template(template.GROUP_REFERENCE_ROW_NUMBER, { ROW_NUMBER: row_number_name(table) }),
  );
  const intermediate = model.tables[relationship.fromTable];
  return fill_template(template.GROUP_REFERENCE_DIMENSION, {
    TABLE: escape_xml(model.tables[relationship.toTable]?.name ?? ""),
    ATTRIBUTES: attributes.join(""),
    INTERMEDIATE_TABLE: escape_xml(intermediate?.name ?? ""),
    INTERMEDIATE_COLUMN: escape_xml(intermediate?.columns[relationship.fromColumn]?.name ?? ""),
    MATERIALIZATION: direct ? "Regular" : "Indirect",
    RELATIONSHIP_REFERENCE: direct
      ? `<ddl300:RelationshipID>${relationship.id}</ddl300:RelationshipID>`
      : "",
  });
}

/** The measure group of a table: its own dimension and one reference dimension per table its rows reach. */
function measure_group_xml(context: ModelContext, table_index: number, object_id: string): string {
  const { model } = context;
  const table = model.tables[table_index];
  const name = table?.name ?? "";
  const own = (context.encoded[table_index] ?? []).map((column) =>
    fill_template(template.GROUP_OWN_ATTRIBUTE, {
      COLUMN: escape_xml(column.column.name),
      ...key_fields(table, column, column.role === "key" ? "Error" : "Preserve"),
    }),
  );
  // A query table's row number and row count bind to its table in the data source view.
  const view_table = escape_xml(xml_name(name));
  own.push(
    fill_template(template.GROUP_OWN_ROW_NUMBER, {
      TABLE: table?.query ? view_table : escape_xml(name),
      ROW_NUMBER: row_number_name(table),
    }),
  );
  const dimensions = [
    fill_template(template.GROUP_OWN_DIMENSION, {
      TABLE: escape_xml(name),
      ATTRIBUTES: own.join(""),
    }),
  ];
  for (const relationship of reachable_relationships(model, table_index)) {
    dimensions.push(
      reference_dimension_xml(context, relationship, relationship.fromTable === table_index),
    );
  }
  return fill_template(template.MEASURE_GROUP, {
    DATABASE_ID: model.databaseId,
    ROW_TABLE: table?.query ? view_table : "TableID",
    TABLE: escape_xml(name),
    TIME: MODEL_TIME,
    OBJECT_ID: object_id,
    ORDINAL: table_index,
    DIMENSIONS: dimensions.join(""),
  });
}

function mdx_script_xml(context: ModelContext, object_id: string): string {
  const { model } = context;
  const commands = model.measures.map((measure) => {
    const table = model.tables[measure.table]?.name ?? "";
    return fill_template(template.MEASURE_COMMAND, {
      TABLE_REFERENCE: escape_xml(dax_table(table)),
      MEASURE_REFERENCE: escape_xml(measure.name.replaceAll("]", "]]")),
      DAX: escape_xml(measure.expression),
      MEASURE: escape_xml(measure.name),
      TABLE: escape_xml(table),
    });
  });
  const properties = model.measures.map((measure) =>
    fill_template(template.MEASURE_PROPERTY, {
      MEASURE_REFERENCE: escape_xml(measure.name.replaceAll("]", "]]")),
      FORMAT_STRING: "''",
      FORMAT: '<Format Format="General" xmlns=""/>',
    }),
  );
  if (properties.length > 0 || (model.implicitMeasures?.length ?? 0) > 0) {
    properties.push(template.NO_MEASURES_PROPERTY);
  }
  // Excel writes implicit measures after the user's, each with its own command.
  for (const measure of model.implicitMeasures ?? []) {
    const table = model.tables[measure.table];
    const column = table?.columns[measure.column]?.name ?? "";
    const table_reference = dax_table(table?.name ?? "");
    commands.push(
      fill_template(template.IMPLICIT_MEASURE_COMMAND, {
        TABLE_REFERENCE: escape_xml(table_reference),
        MEASURE_REFERENCE: escape_xml(measure.name.replaceAll("]", "]]")),
        DAX: escape_xml(
          `${AGGREGATION_FUNCTIONS[measure.aggregation]}(${table_reference}[${column.replaceAll("]", "]]")}])`,
        ),
        COLUMN: escape_xml(column),
        AGGREGATION: measure.aggregation,
        MEASURE: escape_xml(measure.name),
        TABLE: escape_xml(table?.name ?? ""),
      }),
    );
    properties.push(
      fill_template(template.IMPLICIT_MEASURE_PROPERTY, {
        MEASURE_REFERENCE: escape_xml(measure.name.replaceAll("]", "]]")),
      }),
    );
  }
  return fill_template(template.MDX_SCRIPT, {
    DATABASE_ID: model.databaseId,
    TIME: MODEL_TIME,
    OBJECT_ID: object_id,
    MEASURE_COMMANDS: commands.join(""),
    CALCULATION_PROPERTIES:
      properties.length > 0
        ? `<CalculationProperties>${properties.join("")}</CalculationProperties>`
        : "<CalculationProperties/>",
  });
}

function hex_bytes(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

/** The database group: its definition and the key that encrypts its password. */
function database_group(context: ModelContext): ModelBackupGroup {
  const { model, databaseFolder: database_folder } = context;
  const object_id = context.ids.take();
  const definition = fill_template(template.DATABASE, {
    DATABASE_ID: model.databaseId,
    TIME: MODEL_TIME,
    OBJECT_ID: object_id,
  });
  return {
    objectClass: GROUP_CLASS.database,
    id: model.databaseId,
    name: "Microsoft_SQLServer_AnalysisServices",
    objectVersion: 0,
    folder: database_folder,
    objectId: object_id,
    files: [
      { path: `${database_folder}.xml`, content: ENCODER.encode(definition) },
      { path: `${database_folder}\\0.CryptKey.bin`, content: hex_bytes(CRYPT_KEY_HEX) },
    ],
  };
}

/** The cube group: one cube dimension per table, every column an attribute. */
function cube_group(context: ModelContext, cube_folder: string): ModelBackupGroup {
  const { model } = context;
  const object_id = context.ids.take();
  const dimensions = model.tables.map((table, index) => {
    const attributes = table.columns.map((column) =>
      fill_template(template.CUBE_ATTRIBUTE, { COLUMN: escape_xml(column.name) }),
    );
    attributes.push(
      fill_template(template.CUBE_ROW_NUMBER_ATTRIBUTE, { ROW_NUMBER: row_number_name(table) }),
    );
    const hierarchies = (model.hierarchies ?? [])
      .filter((hierarchy) => hierarchy.table === index)
      .map((hierarchy) =>
        fill_template(template.CUBE_HIERARCHY, { HIERARCHY: escape_xml(hierarchy.name) }),
      );
    return fill_template(template.CUBE_DIMENSION, {
      TABLE: escape_xml(table.name),
      ATTRIBUTES: attributes.join(""),
      HIERARCHIES: hierarchies_xml(hierarchies),
    });
  });
  const cube = fill_template(template.CUBE, {
    DATABASE_ID: model.databaseId,
    SOURCE: model.tables.some((table) => table.query) ? template.DATA_SOURCE_VIEW_BINDING : "",
    TIME: MODEL_TIME,
    OBJECT_ID: object_id,
    DIMENSIONS: dimensions.join(""),
    MEASURE_GROUP_FILES: escape_xml(
      model.tables.map((table) => `${table.name}.0.det.xml`).join(";"),
    ),
  });
  return {
    objectClass: GROUP_CLASS.cube,
    id: "Model",
    name: "Model",
    objectVersion: 0,
    folder: cube_folder,
    objectId: object_id,
    files: [{ path: `${cube_folder}.xml`, content: ENCODER.encode(cube) }],
  };
}

/** The measure group of a table and its one partition. */
function table_groups(
  context: ModelContext,
  cube_folder: string,
  index: number,
): ModelBackupGroup[] {
  const table = context.model.tables[index];
  const name = table?.name ?? "";
  const group_folder = `${cube_folder}\\${name}.0.det`;
  const group_id = context.ids.take();
  const partition_id = context.ids.take();
  const query = table?.query;
  const partition = fill_template(template.PARTITION, {
    DATABASE_ID: context.model.databaseId,
    ANNOTATIONS: query ? template.QUERY_ANNOTATIONS : "",
    ERROR_CONFIGURATION: query ? template.QUERY_ERROR_CONFIGURATION : "",
    SOURCE: query
      ? fill_template(template.QUERY_BINDING, {
          DATA_SOURCE_ID: query.dataSourceId,
          QUERY: escape_xml(query_definition(query)),
        })
      : "",
    TABLE: escape_xml(name),
    TIME: MODEL_TIME,
    OBJECT_ID: partition_id,
  });
  return [
    {
      objectClass: GROUP_CLASS.measureGroup,
      id: name,
      name,
      objectVersion: 0,
      folder: group_folder,
      objectId: group_id,
      files: [
        {
          path: `${group_folder}.xml`,
          content: ENCODER.encode(measure_group_xml(context, index, group_id)),
        },
      ],
    },
    {
      objectClass: GROUP_CLASS.partition,
      id: name,
      name,
      objectVersion: 1,
      folder: `${group_folder}\\${name}.0.prt`,
      objectId: partition_id,
      files: [
        { path: `${group_folder}\\${name}.1.prt.xml`, content: ENCODER.encode(partition) },
        {
          path: `${group_folder}\\${name}.0.prt\\info.1.xml`,
          content: ENCODER.encode(template.PARTITION_INFO),
        },
      ],
    },
  ];
}

/** The query a query table's partition and view table run: `SELECT * FROM [<query>]`. */
function query_definition(query: ModelQuery): string {
  return `SELECT * FROM [${query.name.replaceAll("]", "]]")}]`;
}

/** A new initialization vector for an encrypted text. */
function random_iv(): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(IV_BYTES));
}

/**
 * The data source of each query that loads a table: its connection string
 * names the query (`Location=<query>`), and it and the impersonation
 * password are encrypted with the model's key, as Excel writes them.
 */
function data_source_groups(context: ModelContext, key: Uint8Array): ModelBackupGroup[] {
  const { model, databaseFolder: database_folder } = context;
  return model.tables.flatMap(({ query }) => {
    if (!query) return [];
    const folder = `${database_folder}\\${query.dataSourceId}.0.ds`;
    const object_id = context.ids.take();
    const definition = fill_template(template.DATA_SOURCE, {
      DATABASE_ID: model.databaseId,
      DATA_SOURCE_ID: query.dataSourceId,
      NAME: escape_xml(query.connection),
      TIME: MODEL_TIME,
      OBJECT_ID: object_id,
      CONNECTION_STRING: encryptDataSourceText(
        `${MASHUP_PROVIDER}${query.name};Extended Properties=`,
        "connectionString",
        key,
        random_iv(),
      ),
      PASSWORD: encryptDataSourceText("", "password", key, random_iv()),
    });
    return [
      {
        objectClass: GROUP_CLASS.dataSource,
        id: query.dataSourceId,
        name: query.connection,
        objectVersion: 0,
        folder,
        objectId: object_id,
        files: [{ path: `${folder}.xml`, content: ENCODER.encode(definition) }],
      },
    ];
  });
}

/**
 * The data source view of the tables queries load: one table per query, its
 * columns typed as the model types them. Calculated columns are the model's
 * own, so the view does not list them. The view names the first table's
 * data source; each other table names its own.
 */
function data_source_view_group(context: ModelContext): ModelBackupGroup | undefined {
  const { model, databaseFolder: database_folder } = context;
  const tables = model.tables.filter((table) => table.query);
  const first = tables[0]?.query;
  if (first === undefined) return undefined;
  const elements = tables.map((table) => {
    const query = table.query;
    const columns = table.columns
      .filter((column) => column.expression === undefined)
      .map((column) => {
        const fields = {
          ELEMENT: escape_xml(xml_name(column.name)),
          NAME: escape_xml(column.name),
        };
        return column.type === "text"
          ? fill_template(template.DSV_TEXT_COLUMN, fields)
          : fill_template(template.DSV_COLUMN, { ...fields, TYPE: VIEW_TYPES[column.type] });
      });
    return fill_template(template.DSV_TABLE, {
      ELEMENT: escape_xml(xml_name(table.name)),
      NAME: escape_xml(table.name),
      QUERY: query ? escape_xml(query_definition(query)) : "",
      DATA_SOURCE:
        query === undefined || query === first
          ? ""
          : ` msprop:DataSourceID="${query.dataSourceId}"`,
      COLUMNS: columns.join(""),
    });
  });
  const object_id = context.ids.take();
  const definition = fill_template(template.DATA_SOURCE_VIEW, {
    DATABASE_ID: model.databaseId,
    DATA_SOURCE_ID: first.dataSourceId,
    TIME: MODEL_TIME,
    OBJECT_ID: object_id,
    TABLES: elements.join(""),
  });
  return {
    objectClass: GROUP_CLASS.dataSourceView,
    id: "Sandbox",
    name: "Sandbox",
    objectVersion: 0,
    folder: database_folder,
    objectId: object_id,
    files: [{ path: `${database_folder}\\Sandbox.0.dsv.xml`, content: ENCODER.encode(definition) }],
  };
}

/**
 * The file groups in Excel's order: the database, the cube, each table's
 * measure group and partition, the MDX script, each table's dimension, then
 * the data sources and the data source view of the tables queries load. A
 * group and its object's definition share one `ObjectID` (2.1.2.3.1.3.1).
 */
function model_groups(context: ModelContext): ModelBackupGroup[] {
  const cube_folder = `${context.databaseFolder}\\Model.0.cub`;
  const groups = [database_group(context), cube_group(context, cube_folder)];
  for (const index of context.model.tables.keys())
    groups.push(...table_groups(context, cube_folder, index));
  const script_id = context.ids.take();
  groups.push({
    objectClass: GROUP_CLASS.mdxScript,
    id: "MdxScript",
    name: "MdxScript",
    objectVersion: 0,
    folder: cube_folder,
    objectId: script_id,
    files: [
      {
        path: `${cube_folder}\\MdxScript.0.scr.xml`,
        content: ENCODER.encode(mdx_script_xml(context, script_id)),
      },
    ],
  });
  for (const index of context.model.tables.keys()) groups.push(dimension_group(context, index));
  if (context.model.tables.some((table) => table.query)) {
    const key = cryptKeyBytes(hex_bytes(CRYPT_KEY_HEX));
    if (key === undefined) throw new Error("the model's CryptKey.bin holds no Triple DES key");
    groups.push(...data_source_groups(context, key));
    const view = data_source_view_group(context);
    if (view) groups.push(view);
  }
  return groups;
}

/** The files of the part for `model`, before they are packed. */
function model_backup(model: Model): ModelBackup {
  const encoded = model.tables.map((table, table_index) =>
    table.columns.map((column, column_index) => ({
      column,
      storage: TYPE_STORAGE[column.type],
      encoded:
        column.encoded ??
        hashEncode(
          column.type === "boolean"
            ? column.values.map((value) => (value === null ? null : Boolean(value)))
            : column.values,
        ),
      role: column_roles(model, table_index, column_index),
    })),
  );
  const database_folder = `${model.databaseId}.0.db`;
  const context: ModelContext = {
    model,
    databaseFolder: database_folder,
    ids: new ObjectIds(),
    encoded,
  };
  return {
    databaseId: model.databaseId,
    partitions: model.tables.map((table) => ({
      objectPath: `LocalCube.${model.databaseId}.Model.${table.name}.${table.name}`,
      name: table.name,
    })),
    groups: model_groups(context),
  };
}

/** The bytes of `xl/model/item.data` for `model`. */
export function writeItemData(model: Model): Uint8Array {
  return writeModelBackup(model_backup(model));
}
