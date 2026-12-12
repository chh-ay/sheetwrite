// Pure data-model rules shared by the protocol, the store and the history:
// shape checks, structural checks and copies of table relationships. Nothing
// here reads cells; the engine checks key values.

import { isPlainRecord, ownValue } from "./plain-data.js";
import type {
  CalculatedColumn,
  DataModel,
  Measure,
  ModelHierarchy,
  StoredColumnType,
  StoredTable,
  TableColumnRef,
  TableRelationship,
} from "./types/data-model.js";
import type { Sheet } from "./types/document.js";
import {
  boundedText,
  type DocumentValidationError,
  invalid,
  recordAt,
  type ValidationIssueSink,
} from "./validation-schema.js";

/** Most relationships one workbook may hold. */
const MAX_RELATIONSHIPS = 1_024;
/** Longest relationship ID; matches the table ID bound. */
const MAX_RELATIONSHIP_ID_LENGTH = 255;
/** Longest table or column ID in a reference. */
const MAX_REFERENCE_ID_LENGTH = 255;
/** Most measures one workbook may hold; matches the engine bound. */
const MAX_MEASURES = 1_024;
/** Longest measure formula; matches the cell formula bound. */
const MAX_MEASURE_FORMULA_LENGTH = 8_192;
/** Most date tables one workbook may mark; matches the relationship bound. */
const MAX_DATE_TABLES = 1_024;
/** Most hierarchies one workbook may hold; matches the measure bound. */
const MAX_HIERARCHIES = 1_024;
/** Most levels in a hierarchy; a model pivot's cells read at most 64 levels. */
const MAX_HIERARCHY_LEVELS = 64;
/** Most stored tables one workbook may hold; matches the engine bound. */
const MAX_STORED_TABLES = 1_024;
/** Most columns of one stored table; matches the engine bound. */
const MAX_STORED_COLUMNS = 16_384;
/** Most rows of one stored table: Excel's data model counts rows in 32 bits. */
const MAX_STORED_ROWS = 2 ** 31 - 1;
/** The start of every stored table's ID, which keeps it apart from workbook table IDs. */
export const STORED_TABLE_ID_PREFIX = "excel-model:";
const STORED_COLUMN_TYPES: Readonly<Record<StoredColumnType, true>> = {
  text: true,
  whole: true,
  decimal: true,
  currency: true,
  date: true,
  boolean: true,
};

/** What a model rule reads of a table: a workbook table, or a stored table. */
export interface ModelTableColumns {
  readonly id: string;
  readonly name: string;
  readonly columns: readonly { readonly id: string; readonly name: string }[];
}

/** Shape checks for one untrusted table column reference, such as a date table mark. */
export function validateColumnRefShape(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): void {
  const ref = recordAt(value, path, issues);
  if (!ref) return;
  for (const key of ["table", "column"]) {
    if (!boundedText(ownValue(ref, key), MAX_REFERENCE_ID_LENGTH)) {
      invalid(
        issues,
        `${path}.${key}`,
        `${key} must be a non-empty string of at most ${MAX_REFERENCE_ID_LENGTH}`,
      );
    }
  }
}

/** Shape checks for one untrusted relationship. */
export function validateRelationshipShape(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): void {
  if (!isPlainRecord(value)) {
    invalid(issues, path, "Relationship must be an object");
    return;
  }

  if (!boundedText(ownValue(value, "id"), MAX_RELATIONSHIP_ID_LENGTH)) {
    invalid(
      issues,
      `${path}.id`,
      `id must be a non-empty string of at most ${MAX_RELATIONSHIP_ID_LENGTH}`,
    );
  }

  validateColumnRefShape(ownValue(value, "from"), `${path}.from`, issues);
  validateColumnRefShape(ownValue(value, "to"), `${path}.to`, issues);
  const active = ownValue(value, "active");
  if (active !== undefined && typeof active !== "boolean") {
    invalid(issues, `${path}.active`, "active must be a boolean");
  }
}

/** Key of the unordered pair of tables that a relationship joins. */
function table_pair_key(relationship: TableRelationship): string {
  const { from, to } = relationship;
  return from.table < to.table
    ? JSON.stringify([from.table, to.table])
    : JSON.stringify([to.table, from.table]);
}

/** The root of `table` in a union-find forest, with path halving. */
function find_root(parents: Map<string, string>, table: string): string {
  let current = table;
  let parent = parents.get(current) ?? current;
  while (parent !== current) {
    const grandparent = parents.get(parent) ?? parent;
    parents.set(current, grandparent);
    current = grandparent;
    parent = parents.get(current) ?? current;
  }
  return current;
}

/** Key of the columns a relationship joins, many side first. */
function column_pair_key(relationship: TableRelationship): string {
  const { from, to } = relationship;
  return JSON.stringify([from.table, from.column, to.table, to.column]);
}

/**
 * Structural checks for shape-valid relationships: unique IDs, two different
 * tables, no two relationships between the same columns, and, among the
 * active ones, at most one per pair of tables and no cycle when direction is
 * ignored. The last rule is Excel's: one active path between two related
 * tables, so a pivot never chooses between paths. An inactive relationship
 * takes part only through `USERELATIONSHIP`.
 */
function validate_relationship_structure(
  relationships: readonly TableRelationship[],
  path: string,
  issues: ValidationIssueSink,
): void {
  if (relationships.length > MAX_RELATIONSHIPS) {
    invalid(
      issues,
      path,
      `Workbook relationship limit ${MAX_RELATIONSHIPS} exceeded`,
      "resource-limit",
    );
    return;
  }

  const ids = new Set<string>();
  const columns = new Set<string>();
  const pairs = new Set<string>();
  const parents = new Map<string, string>();
  relationships.forEach((relationship, index) => {
    const item_path = `${path}[${index}]`;
    if (ids.has(relationship.id)) {
      invalid(
        issues,
        `${item_path}.id`,
        "Relationship IDs must be unique in the workbook",
        "duplicate-id",
      );
    }
    ids.add(relationship.id);

    if (relationship.from.table === relationship.to.table) {
      invalid(issues, item_path, "A relationship must join two different tables");
      return;
    }
    const joined = column_pair_key(relationship);
    if (columns.has(joined)) {
      invalid(issues, item_path, "Two relationships must not join the same columns");
      return;
    }
    columns.add(joined);
    if (relationship.active === false) return;

    const pair = table_pair_key(relationship);
    if (pairs.has(pair)) {
      invalid(issues, item_path, "At most one active relationship may join two tables");
      return;
    }
    pairs.add(pair);

    const from_root = find_root(parents, relationship.from.table);
    const to_root = find_root(parents, relationship.to.table);
    if (from_root === to_root) {
      invalid(issues, item_path, "Active relationships must not form a cycle between tables");
      return;
    }
    parents.set(from_root, to_root);
  });
}

/** Shape and structural checks for an untrusted saved data model. */
export function validateDataModelShape(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): void {
  if (!isPlainRecord(value)) {
    invalid(issues, path, `${path} must be an object`);
    return;
  }

  const measures = ownValue(value, "measures");
  if (measures !== undefined) {
    validate_measures(measures, `${path}.measures`, issues);
  }

  const calculated_columns = ownValue(value, "calculatedColumns");
  if (calculated_columns !== undefined) {
    validate_calculated_columns(calculated_columns, `${path}.calculatedColumns`, issues);
  }

  const date_tables = ownValue(value, "dateTables");
  if (date_tables !== undefined) {
    validate_date_tables(date_tables, `${path}.dateTables`, issues);
  }

  const hierarchies = ownValue(value, "hierarchies");
  if (hierarchies !== undefined) {
    validate_hierarchies(hierarchies, `${path}.hierarchies`, issues);
  }

  const stored_tables = ownValue(value, "storedTables");
  if (stored_tables !== undefined) {
    validate_stored_tables(stored_tables, `${path}.storedTables`, issues);
  }

  const relationships_path = `${path}.relationships`;
  const relationships = ownValue(value, "relationships");
  if (!Array.isArray(relationships)) {
    invalid(issues, relationships_path, "relationships must be an array");
    return;
  }

  if (relationships.length > MAX_RELATIONSHIPS) {
    invalid(
      issues,
      relationships_path,
      `Workbook relationship limit ${MAX_RELATIONSHIPS} exceeded`,
      "resource-limit",
    );
    return;
  }

  const shape_issues: DocumentValidationError[] = [];
  relationships.forEach((entry, index) => {
    validateRelationshipShape(entry, `${relationships_path}[${index}]`, shape_issues);
  });
  if (shape_issues.length > 0) {
    issues.push(...shape_issues);
    return;
  }

  // The shape checks above prove every entry is a relationship.
  validate_relationship_structure(relationships as TableRelationship[], relationships_path, issues);
}

/** Shape checks for one saved stored table: identity, name, rows and typed columns. */
function validate_stored_table(value: unknown, path: string, issues: ValidationIssueSink): void {
  const columns = isPlainRecord(value) ? ownValue(value, "columns") : undefined;
  const source = isPlainRecord(value) ? ownValue(value, "source") : undefined;
  const rows = isPlainRecord(value) ? ownValue(value, "rows") : undefined;
  const id = isPlainRecord(value) ? ownValue(value, "id") : undefined;
  const valid =
    boundedText(id, MAX_REFERENCE_ID_LENGTH) &&
    id.startsWith(STORED_TABLE_ID_PREFIX) &&
    isPlainRecord(value) &&
    boundedText(ownValue(value, "name"), MAX_REFERENCE_ID_LENGTH) &&
    Number.isSafeInteger(rows) &&
    typeof rows === "number" &&
    rows >= 0 &&
    rows <= MAX_STORED_ROWS &&
    isPlainRecord(source) &&
    boundedText(ownValue(source, "table"), MAX_REFERENCE_ID_LENGTH) &&
    Array.isArray(columns) &&
    columns.length <= MAX_STORED_COLUMNS &&
    columns.every((column) => {
      if (!isPlainRecord(column)) return false;
      const type = ownValue(column, "type");
      const format = ownValue(column, "numberFormat");
      return (
        boundedText(ownValue(column, "id"), MAX_REFERENCE_ID_LENGTH) &&
        boundedText(ownValue(column, "name"), MAX_REFERENCE_ID_LENGTH) &&
        typeof type === "string" &&
        Object.hasOwn(STORED_COLUMN_TYPES, type) &&
        (format === undefined || boundedText(format, MAX_MEASURE_FORMULA_LENGTH))
      );
    }) &&
    new Set(columns.map((column) => String(ownValue(column, "id")))).size === columns.length;
  if (!valid) invalid(issues, path, "Invalid stored table");
}

function validate_stored_tables(value: unknown, path: string, issues: ValidationIssueSink): void {
  if (!Array.isArray(value) || value.length > MAX_STORED_TABLES) {
    invalid(issues, path, "Invalid stored table list", "resource-limit");
    return;
  }
  const keys = new Set<string>();
  value.forEach((table, index) => {
    const item_path = `${path}[${index}]`;
    const before = keys.size;
    validate_stored_table(table, item_path, issues);
    if (!isPlainRecord(table)) return;
    // IDs and case-folded names share one set; the prefixes keep them apart.
    keys.add(`id:${String(ownValue(table, "id"))}`);
    keys.add(`name:${String(ownValue(table, "name")).toLowerCase()}`);
    if (keys.size !== before + 2)
      invalid(issues, item_path, "Duplicate stored table", "duplicate-id");
  });
}

/** The workbook table or stored table with `id`, for the rules that read its columns. */
export function findModelTable(
  sheets: readonly Sheet[],
  model: DataModel | undefined,
  id: string,
): ModelTableColumns | undefined {
  return findTable(sheets, id) ?? model?.storedTables?.find((table) => table.id === id);
}

/** The stored table with `id`, if the model has one. */
export function findStoredTable(model: DataModel | undefined, id: string): StoredTable | undefined {
  return model?.storedTables?.find((table) => table.id === id);
}

/** Whether `ref` names an existing table, workbook or stored, and one of its columns. */
function column_exists(
  sheets: readonly Sheet[],
  model: DataModel | undefined,
  ref: TableColumnRef,
): boolean {
  return (
    findModelTable(sheets, model, ref.table)?.columns.some((column) => column.id === ref.column) ??
    false
  );
}

/**
 * Admission checks for a shape-valid `relationship` that replaces the one
 * with its ID: both columns exist now, and the whole model stays
 * structurally valid. A saved relationship may refer to a removed table or
 * column; a new one may not.
 */
export function validateRelationshipAdmission(
  relationship: TableRelationship,
  model: DataModel | undefined,
  sheets: readonly Sheet[],
  issues: ValidationIssueSink,
): void {
  for (const side of ["from", "to"] as const) {
    if (!column_exists(sheets, model, relationship[side])) {
      invalid(
        issues,
        `relationship.${side}`,
        `relationship.${side} must name an existing table column`,
        "missing-reference",
      );
    }
  }

  validate_relationship_structure(
    withRelationship(model, relationship).relationships,
    "dataModel.relationships",
    issues,
  );
}

/** Deep copy of one relationship holding only its defined fields. */
export function cloneRelationship(relationship: TableRelationship): TableRelationship {
  return {
    id: relationship.id,
    from: { table: relationship.from.table, column: relationship.from.column },
    to: { table: relationship.to.table, column: relationship.to.column },
    ...(relationship.active === false ? { active: false } : {}),
  };
}

/** Deep copies of the relationships of `model`, or none. */
export function cloneRelationships(model: DataModel | undefined): TableRelationship[] {
  return (model?.relationships ?? []).map(cloneRelationship);
}

/** A copy of `model` with `relationship` inserted, or replacing the one with its ID. */
export function withRelationship(
  model: DataModel | undefined,
  relationship: TableRelationship,
): DataModel {
  const relationships = cloneRelationships(model);
  const index = relationships.findIndex((candidate) => candidate.id === relationship.id);
  if (index < 0) relationships.push(cloneRelationship(relationship));
  else relationships[index] = cloneRelationship(relationship);
  return { ...model, relationships };
}

/**
 * A copy of `model` without the relationship with `id`. An empty model is
 * `undefined`, the canonical form of "no relationships".
 */
export function withoutRelationship(
  model: DataModel | undefined,
  id: string,
): DataModel | undefined {
  const relationships = cloneRelationships(model).filter((candidate) => candidate.id !== id);
  return model_of({ ...model, relationships });
}

/**
 * Whether `model` has a relationship, a measure, a calculated column, a
 * date table or a hierarchy; an empty model and no model are the same
 * document.
 */
export function dataModelHasMembers(model: DataModel | undefined): boolean {
  return (
    (model?.relationships.length ?? 0) > 0 ||
    (model?.measures?.length ?? 0) > 0 ||
    (model?.calculatedColumns?.length ?? 0) > 0 ||
    (model?.dateTables?.length ?? 0) > 0 ||
    (model?.hierarchies?.length ?? 0) > 0 ||
    (model?.storedTables?.length ?? 0) > 0
  );
}

/**
 * A copy of `parts` with no empty optional list; `undefined`, the canonical
 * form of an empty model, when every part is empty.
 */
function model_of(parts: DataModel): DataModel | undefined {
  const model: DataModel = {
    relationships: parts.relationships.map(cloneRelationship),
    ...(parts.measures?.length ? { measures: parts.measures.map(cloneMeasure) } : {}),
    ...(parts.calculatedColumns?.length
      ? { calculatedColumns: parts.calculatedColumns.map(cloneMeasure) }
      : {}),
    ...(parts.dateTables?.length ? { dateTables: parts.dateTables.map(cloneColumnRef) } : {}),
    ...(parts.hierarchies?.length ? { hierarchies: parts.hierarchies.map(cloneHierarchy) } : {}),
    ...(parts.storedTables?.length ? { storedTables: parts.storedTables } : {}),
  };
  return dataModelHasMembers(model) ? model : undefined;
}

/** The relationship with `id`, if the model has one. */
export function findRelationship(
  model: DataModel | undefined,
  id: string,
): TableRelationship | undefined {
  return model?.relationships.find((candidate) => candidate.id === id);
}

/** Whether `name` can name a measure: not blank, and no `[` or `]`. */
function is_measure_name(name: unknown): name is string {
  return boundedText(name, MAX_REFERENCE_ID_LENGTH) && name.trim() !== "" && !/[[\]]/u.test(name);
}

/** Shape checks for a saved measure; formula parsing belongs to Rust. */
export function validateMeasureShape(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): void {
  const formula = isPlainRecord(value) ? ownValue(value, "formula") : undefined;
  const valid =
    isPlainRecord(value) &&
    boundedText(ownValue(value, "id"), MAX_REFERENCE_ID_LENGTH) &&
    boundedText(ownValue(value, "table"), MAX_REFERENCE_ID_LENGTH) &&
    is_measure_name(ownValue(value, "name")) &&
    typeof formula === "string" &&
    formula.startsWith("=") &&
    formula.length <= MAX_MEASURE_FORMULA_LENGTH;
  if (!valid) {
    invalid(issues, path, "Invalid measure");
  }
}

function validate_measures(value: unknown, path: string, issues: ValidationIssueSink): void {
  if (!Array.isArray(value) || value.length > MAX_MEASURES) {
    invalid(issues, path, "Invalid measure list", "resource-limit");
    return;
  }

  const keys = new Set<string>();
  value.forEach((measure, index) => {
    const item_path = `${path}[${index}]`;
    const before = keys.size;
    validateMeasureShape(measure, item_path, issues);
    if (!isPlainRecord(measure)) return;

    // IDs and case-folded names share one set; the prefixes keep them apart.
    keys.add(`id:${String(ownValue(measure, "id"))}`);
    keys.add(`name:${String(ownValue(measure, "name")).toLowerCase()}`);
    if (keys.size !== before + 2) {
      invalid(issues, item_path, "Duplicate measure", "duplicate-id");
    }
  });
}

/** The measure with `id`, if the model has one. */
export function findMeasure(model: DataModel | undefined, id: string): Measure | undefined {
  return model?.measures?.find((measure) => measure.id === id);
}

export function findTable(sheets: readonly Sheet[], id: string) {
  for (const sheet of sheets) {
    const table = sheet.tables?.find((candidate) => candidate.id === id);
    if (table) return table;
  }
  return undefined;
}

/**
 * A detached copy containing only the measure's defined properties; a
 * calculated column has the same ones.
 */
export function cloneMeasure(measure: Measure): Measure {
  return { id: measure.id, name: measure.name, table: measure.table, formula: measure.formula };
}

/** Insert a measure, or replace the one with its ID in place. */
export function withMeasure(model: DataModel | undefined, measure: Measure): DataModel {
  const measures = (model?.measures ?? []).map((candidate) =>
    cloneMeasure(candidate.id === measure.id ? measure : candidate),
  );
  if (!findMeasure(model, measure.id)) measures.push(cloneMeasure(measure));
  return { ...model, relationships: cloneRelationships(model), measures };
}

/** Remove a measure, omitting the model only when it has no members. */
export function withoutMeasure(model: DataModel | undefined, id: string): DataModel | undefined {
  const measures = (model?.measures ?? []).filter((measure) => measure.id !== id);
  return model_of({ ...model, relationships: cloneRelationships(model), measures });
}

/** Check identities and the home table when inserting or replacing a measure. */
export function validateMeasureAdmission(
  measure: Measure,
  model: DataModel | undefined,
  sheets: readonly Sheet[],
  issues: ValidationIssueSink,
): void {
  validate_measures(withMeasure(model, measure).measures, "dataModel.measures", issues);
  const name = measure.name.toLowerCase();
  const table = findModelTable(sheets, model, measure.table);
  if (
    !table ||
    table.columns.some((column) => column.name.toLowerCase() === name) ||
    (model?.calculatedColumns ?? []).some((column) => column.name.toLowerCase() === name)
  ) {
    invalid(issues, "measure.table", "Invalid measure table", "missing-reference");
  }
}

/** A detached copy of a column reference. */
export function cloneColumnRef(ref: TableColumnRef): TableColumnRef {
  return { table: ref.table, column: ref.column };
}

function validate_calculated_columns(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): void {
  if (!Array.isArray(value) || value.length > MAX_MEASURES) {
    invalid(issues, path, "Invalid calculated column list", "resource-limit");
    return;
  }

  const keys = new Set<string>();
  value.forEach((column, index) => {
    const item_path = `${path}[${index}]`;
    const before = keys.size;
    validateMeasureShape(column, item_path, issues);
    if (!isPlainRecord(column)) return;

    // IDs, and names within a table without case, share one set; the prefixes keep them apart.
    keys.add(`id:${String(ownValue(column, "id"))}`);
    keys.add(
      `name:${String(ownValue(column, "table"))}:${String(ownValue(column, "name")).toLowerCase()}`,
    );
    if (keys.size !== before + 2) {
      invalid(issues, item_path, "Duplicate calculated column", "duplicate-id");
    }
  });
}

/** The calculated column with `id`, if the model has one. */
export function findCalculatedColumn(
  model: DataModel | undefined,
  id: string,
): CalculatedColumn | undefined {
  return model?.calculatedColumns?.find((column) => column.id === id);
}

/** Insert a calculated column, or replace the one with its ID in place. */
export function withCalculatedColumn(
  model: DataModel | undefined,
  column: CalculatedColumn,
): DataModel {
  const columns = (model?.calculatedColumns ?? []).map((candidate) =>
    cloneMeasure(candidate.id === column.id ? column : candidate),
  );
  if (!findCalculatedColumn(model, column.id)) columns.push(cloneMeasure(column));
  return { ...model, relationships: cloneRelationships(model), calculatedColumns: columns };
}

/** Remove a calculated column, omitting the model only when it has no members. */
export function withoutCalculatedColumn(
  model: DataModel | undefined,
  id: string,
): DataModel | undefined {
  const calculated_columns = (model?.calculatedColumns ?? []).filter((column) => column.id !== id);
  return model_of({
    ...model,
    relationships: cloneRelationships(model),
    calculatedColumns: calculated_columns,
  });
}

/**
 * Check identities and the home table when inserting or replacing a
 * calculated column: its name is unique among its table's columns, worksheet
 * and calculated, and the model's measures, ignoring case.
 */
export function validateCalculatedColumnAdmission(
  column: CalculatedColumn,
  model: DataModel | undefined,
  sheets: readonly Sheet[],
  issues: ValidationIssueSink,
): void {
  validate_calculated_columns(
    withCalculatedColumn(model, column).calculatedColumns,
    "dataModel.calculatedColumns",
    issues,
  );
  const name = column.name.toLowerCase();
  const table = findModelTable(sheets, model, column.table);
  if (
    !table ||
    table.columns.some((candidate) => candidate.name.toLowerCase() === name) ||
    (model?.measures ?? []).some((measure) => measure.name.toLowerCase() === name)
  ) {
    invalid(issues, "calculatedColumn.table", "Invalid calculated column", "missing-reference");
  }
}

function validate_date_tables(value: unknown, path: string, issues: ValidationIssueSink): void {
  if (!Array.isArray(value) || value.length > MAX_DATE_TABLES) {
    invalid(issues, path, "Invalid date table list", "resource-limit");
    return;
  }

  const tables = new Set<string>();
  value.forEach((entry, index) => {
    const item_path = `${path}[${index}]`;
    validateColumnRefShape(entry, item_path, issues);
    if (!isPlainRecord(entry)) return;
    const table = String(ownValue(entry, "table"));
    if (tables.has(table)) invalid(issues, item_path, "Duplicate date table", "duplicate-id");
    tables.add(table);
  });
}

/** The date table mark of `table`, if the model has one. */
export function findDateTable(
  model: DataModel | undefined,
  table: string,
): TableColumnRef | undefined {
  return model?.dateTables?.find((candidate) => candidate.table === table);
}

/** A copy of `model` with `dateTable` marked, replacing its table's mark. */
export function withDateTable(model: DataModel | undefined, dateTable: TableColumnRef): DataModel {
  const date_tables = (model?.dateTables ?? []).map((candidate) =>
    cloneColumnRef(candidate.table === dateTable.table ? dateTable : candidate),
  );
  if (!findDateTable(model, dateTable.table)) date_tables.push(cloneColumnRef(dateTable));
  return { ...model, relationships: cloneRelationships(model), dateTables: date_tables };
}

/** A copy of `model` without the date table mark of `table`. */
export function withoutDateTable(
  model: DataModel | undefined,
  table: string,
): DataModel | undefined {
  const date_tables = (model?.dateTables ?? []).filter((candidate) => candidate.table !== table);
  return model_of({ ...model, relationships: cloneRelationships(model), dateTables: date_tables });
}

/** A new mark names an existing table, workbook or stored, and one of its columns. */
export function validateDateTableAdmission(
  dateTable: TableColumnRef,
  model: DataModel | undefined,
  sheets: readonly Sheet[],
  issues: ValidationIssueSink,
): void {
  if (!column_exists(sheets, model, dateTable)) {
    invalid(
      issues,
      "dateTable",
      "dateTable must name an existing table column",
      "missing-reference",
    );
  }
}

/** Shape checks for a saved hierarchy: identities, a name, and 1 to 64 distinct levels. */
export function validateHierarchyShape(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): void {
  const levels = isPlainRecord(value) ? ownValue(value, "levels") : undefined;
  const valid =
    isPlainRecord(value) &&
    boundedText(ownValue(value, "id"), MAX_REFERENCE_ID_LENGTH) &&
    boundedText(ownValue(value, "table"), MAX_REFERENCE_ID_LENGTH) &&
    is_measure_name(ownValue(value, "name")) &&
    Array.isArray(levels) &&
    levels.length > 0 &&
    levels.length <= MAX_HIERARCHY_LEVELS &&
    levels.every((level) => boundedText(level, MAX_REFERENCE_ID_LENGTH)) &&
    new Set(levels).size === levels.length;
  if (!valid) {
    invalid(issues, path, "Invalid hierarchy");
  }
}

function validate_hierarchies(value: unknown, path: string, issues: ValidationIssueSink): void {
  if (!Array.isArray(value) || value.length > MAX_HIERARCHIES) {
    invalid(issues, path, "Invalid hierarchy list", "resource-limit");
    return;
  }

  const keys = new Set<string>();
  value.forEach((hierarchy, index) => {
    const item_path = `${path}[${index}]`;
    const before = keys.size;
    validateHierarchyShape(hierarchy, item_path, issues);
    if (!isPlainRecord(hierarchy)) return;

    // IDs, and names within a table without case, share one set; the prefixes keep them apart.
    keys.add(`id:${String(ownValue(hierarchy, "id"))}`);
    keys.add(
      `name:${String(ownValue(hierarchy, "table"))}:${String(ownValue(hierarchy, "name")).toLowerCase()}`,
    );
    if (keys.size !== before + 2) {
      invalid(issues, item_path, "Duplicate hierarchy", "duplicate-id");
    }
  });
}

/** A detached copy of a hierarchy. */
export function cloneHierarchy(hierarchy: ModelHierarchy): ModelHierarchy {
  return {
    id: hierarchy.id,
    name: hierarchy.name,
    table: hierarchy.table,
    levels: [...hierarchy.levels],
  };
}

/** The hierarchy with `id`, if the model has one. */
export function findHierarchy(
  model: DataModel | undefined,
  id: string,
): ModelHierarchy | undefined {
  return model?.hierarchies?.find((hierarchy) => hierarchy.id === id);
}

/** Insert a hierarchy, or replace the one with its ID in place. */
export function withHierarchy(model: DataModel | undefined, hierarchy: ModelHierarchy): DataModel {
  const hierarchies = (model?.hierarchies ?? []).map((candidate) =>
    cloneHierarchy(candidate.id === hierarchy.id ? hierarchy : candidate),
  );
  if (!findHierarchy(model, hierarchy.id)) hierarchies.push(cloneHierarchy(hierarchy));
  return { ...model, relationships: cloneRelationships(model), hierarchies };
}

/** Remove a hierarchy, omitting the model only when it has no members. */
export function withoutHierarchy(model: DataModel | undefined, id: string): DataModel | undefined {
  const hierarchies = (model?.hierarchies ?? []).filter((hierarchy) => hierarchy.id !== id);
  return model_of({ ...model, relationships: cloneRelationships(model), hierarchies });
}

/**
 * The column IDs of `table` a hierarchy level can name: its worksheet
 * columns, then its calculated columns.
 */
export function hierarchyColumns(
  model: DataModel | undefined,
  sheets: readonly Sheet[],
  table: string,
): string[] {
  return [
    ...(findModelTable(sheets, model, table)?.columns.map((column) => column.id) ?? []),
    ...(model?.calculatedColumns ?? [])
      .filter((column) => column.table === table)
      .map((column) => column.id),
  ];
}

/**
 * Check identities, the table and the levels when inserting or replacing a
 * hierarchy: every level is a column of its table now, and its name is
 * unique among the table's hierarchies and columns, ignoring case.
 */
export function validateHierarchyAdmission(
  hierarchy: ModelHierarchy,
  model: DataModel | undefined,
  sheets: readonly Sheet[],
  issues: ValidationIssueSink,
): void {
  validate_hierarchies(
    withHierarchy(model, hierarchy).hierarchies,
    "dataModel.hierarchies",
    issues,
  );
  const name = hierarchy.name.toLowerCase();
  const table = findModelTable(sheets, model, hierarchy.table);
  const columns = new Set(hierarchyColumns(model, sheets, hierarchy.table));
  const column_names = [
    ...(table?.columns.map((column) => column.name) ?? []),
    ...(model?.calculatedColumns ?? [])
      .filter((column) => column.table === hierarchy.table)
      .map((column) => column.name),
  ];
  if (
    !table ||
    !hierarchy.levels.every((level) => columns.has(level)) ||
    column_names.some((column) => column.toLowerCase() === name)
  ) {
    invalid(issues, "hierarchy.table", "Invalid hierarchy", "missing-reference");
  }
}
