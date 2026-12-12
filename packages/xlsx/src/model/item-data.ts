/*
 * Writes `xl/model/item.data`, the Excel data model part ([MS-XLDM]), from
 * a model description: tables of typed columns, one-to-many relationships
 * and DAX measures. This module and the ones it imports load only when a
 * workbook has a data model to write.
 *
 * File and folder names follow 2.2; each object's version, which its file
 * names repeat, is the one a freshly created Excel model gives it.
 */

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
  positionToIdFile,
  relationshipIndexFile,
  rowNumberFile,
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
import * as template from "./templates.js";

/** The model types a worksheet column can have, as Excel's Power Pivot names them. */
export type ModelColumnType = "text" | "wholeNumber" | "decimalNumber" | "date" | "boolean";

/** One column of a model table. */
export interface ModelColumn {
  readonly name: string;
  /** The stable ID of its worksheet table column or calculated column, by which pivots name it. */
  readonly id?: string;
  readonly type: ModelColumnType;
  /** One value per row; a date is its serial number. */
  readonly values: readonly ModelValue[];
  /** A calculated column's DAX formula, without a leading `=`; its values are the formula's. */
  readonly expression?: string;
}

/** One table of the model, loaded from a worksheet table of the same name. */
export interface ModelTable {
  readonly name: string;
  readonly columns: readonly ModelColumn[];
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

/** The DAX function of each implicit aggregation. */
const AGGREGATION_FUNCTIONS: Readonly<Record<ModelAggregation, string>> = {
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
  dimension: 100006,
  cube: 100010,
  measureGroup: 100016,
  partition: 100021,
  mdxScript: 100060,
} as const;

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
 * The data type, null processing and source of an attribute's key. A
 * calculated column's key is its expression, as Excel writes one: of type
 * `Empty`, which the model sets when it calculates the column.
 */
function key_fields(
  column: EncodedColumn,
  null_processing: string,
): { DATA_TYPE: string; NULL_PROCESSING: string; SOURCE: string } {
  const expression = column.column.expression;
  if (expression === undefined) {
    return { DATA_TYPE: column.storage.dataType, NULL_PROCESSING: null_processing, SOURCE: "" };
  }
  return {
    DATA_TYPE: "Empty",
    NULL_PROCESSING: "Automatic",
    SOURCE: `<Source xsi:type="ddl200_200:ExpressionBinding"><Expression>${escape_xml(expression)}</Expression></Source>`,
  };
}

/** The `XMRawColumn` of a column in its table store (2.5.2.3). */
function table_column_xml(
  table: string,
  column: EncodedColumn,
  width: number,
  min: number,
): string {
  const { encoded, role } = column;
  const dictionary = dictionary_metadata(column);
  const text = column.storage.dictionary === XM_TYPE_STRING;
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
    HAS_BLANKS: String(encoded.hasBlanks),
    UNIQUE: String(role === "key" && !text),
    ROW_COUNT: encoded.rowIds.length,
    WIDTH: width,
    MIN_ID: min,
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
  return {
    files: [
      { path: `${folder}\\0.${table}.${name}.0.idf`, content: packed.file },
      {
        path: `${folder}\\0.${table}.${name}.dictionary`,
        content: dictionaryFile(column.storage.dictionary, stored_values(column)),
      },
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
    tableXml: table_column_xml(table, column, packed.width, packed.min),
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
  data_files.push({
    path: `${folder}\\0.${name}.RowNumber.0.idf`,
    content: rowNumberFile(row_count),
  });
  column_xml.push(
    fill_template(template.TABLE_ROW_NUMBER, {
      TABLE: escape_xml(name),
      ROW_COUNT: row_count,
      MAX_ID: row_count + FIRST_DATA_ID - 1,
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
    ROW_COUNT: row_count,
    COLUMNS: column_xml.join(""),
    RELATIONSHIPS: relationship_xml.join(""),
    USER_HIERARCHIES: hierarchies.tableXml,
  });
  data_files.push({ path: `${folder}\\${name}.0.tbl.xml`, content: ENCODER.encode(store) });

  // A date table is a time dimension whose date column is a date attribute
  // that names each row once.
  const date_column = table?.dateColumn;
  const attributes = columns.map((column, index) =>
    fill_template(template.DIMENSION_ATTRIBUTE, {
      COLUMN: escape_xml(column.column.name),
      SHORT_ID: short_column_id(index),
      ATTRIBUTE_TYPE: index === date_column ? "Date" : "Regular",
      ...key_fields(column, column.role === "key" ? "Error" : "Preserve"),
      NAME_NULL_PROCESSING: column.column.expression === undefined ? "ZeroOrBlank" : "Automatic",
    }),
  );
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
    }),
  );
  const estimated_size = data_files.reduce((size, file) => size + file.content.length, 0);
  const object_id = context.ids.take();
  const definition = fill_template(template.DIMENSION, {
    DATABASE_ID: model.databaseId,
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
  const attributes = (context.encoded[relationship.toTable] ?? []).map((column, column_index) => {
    const granularity = column_index === relationship.toColumn;
    return fill_template(template.GROUP_REFERENCE_ATTRIBUTE, {
      COLUMN: escape_xml(column.column.name),
      ATTRIBUTE_TYPE: granularity ? "Granularity" : "Regular",
      ...key_fields(column, granularity || column.role === "key" ? "Error" : "Preserve"),
    });
  });
  attributes.push(template.GROUP_REFERENCE_ROW_NUMBER);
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
  const name = model.tables[table_index]?.name ?? "";
  const own = (context.encoded[table_index] ?? []).map((column) =>
    fill_template(template.GROUP_OWN_ATTRIBUTE, {
      COLUMN: escape_xml(column.column.name),
      ...key_fields(column, column.role === "key" ? "Error" : "Preserve"),
    }),
  );
  own.push(fill_template(template.GROUP_OWN_ROW_NUMBER, { TABLE: escape_xml(name) }));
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
    attributes.push(template.CUBE_ROW_NUMBER_ATTRIBUTE);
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
  const name = context.model.tables[index]?.name ?? "";
  const group_folder = `${cube_folder}\\${name}.0.det`;
  const group_id = context.ids.take();
  const partition_id = context.ids.take();
  const partition = fill_template(template.PARTITION, {
    DATABASE_ID: context.model.databaseId,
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

/**
 * The file groups in Excel's order: the database, the cube, each table's
 * measure group and partition, the MDX script, then each table's dimension.
 * A group and its object's definition share one `ObjectID` (2.1.2.3.1.3.1).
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
  return groups;
}

/** The files of the part for `model`, before they are packed. */
function model_backup(model: Model): ModelBackup {
  const encoded = model.tables.map((table, table_index) =>
    table.columns.map((column, column_index) => ({
      column,
      storage: TYPE_STORAGE[column.type],
      encoded: hashEncode(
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
