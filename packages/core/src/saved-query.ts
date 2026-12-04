// Pure saved-query rules shared by the protocol, the store and the history:
// shape checks, structural checks and copies. Step semantics (column
// references, types, predicate trees) are checked by the Rust query engine
// when `@sheetwrite/queries` defines or refreshes a query.

import { errorMessage, issueMessage, type SheetwriteErrorMessage } from "./error-text.js";
import { isPlainRecord, ownValue, type PlainRecord } from "./plain-data.js";
import type { SavedQuery, SavedQuerySource } from "./types/query.js";

/** Most saved queries one workbook may hold. */
const MAX_QUERIES = 1_024;
/** Longest query, source, table or column identity. */
const MAX_ID_LENGTH = 255;
/** Longest public locator, such as an `https` URL. */
const MAX_LOCATOR_LENGTH = 8_192;
/** Matches the query engine's step bound. */
const MAX_STEPS = 256;
/** Widest declared source schema. */
const MAX_SOURCE_COLUMNS = 16_384;
/** Deepest JSON record path. */
const MAX_PATH_LENGTH = 64;
/** Delimiters are single ASCII bytes other than NUL. */
const MAX_ASCII = 0x7f;

const SOURCE_KINDS: Readonly<Record<string, true>> = { csv: true, json: true, host: true };
const COLUMN_TYPES: Readonly<Record<string, true>> = {
  number: true,
  logical: true,
  text: true,
  date: true,
  dateTime: true,
  mixed: true,
};
const STEP_KINDS: Readonly<Record<string, true>> = {
  filter: true,
  select: true,
  rename: true,
  changeType: true,
  join: true,
  group: true,
  unpivot: true,
};

/** Path-qualified saved-query problem; structurally a `DocumentValidationError`. */
export interface SavedQueryIssue {
  path: string;
  code: "invalid-value" | "duplicate-id" | "missing-reference" | "resource-limit";
  message: string;
  messageId?: string;
}

/** Where checks append issues; a `DocumentValidationError[]` qualifies. */
export interface SavedQueryIssueSink {
  push(...issues: SavedQueryIssue[]): number;
}

function is_bounded_string(value: unknown, max: number): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= max;
}

function is_index(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function invalid(issues: SavedQueryIssueSink, path: string, message: SheetwriteErrorMessage): void {
  issues.push({ path, code: "invalid-value", ...issueMessage(message) });
}

function require_id(
  record: PlainRecord,
  key: string,
  path: string,
  issues: SavedQueryIssueSink,
): void {
  if (!is_bounded_string(ownValue(record, key), MAX_ID_LENGTH)) {
    invalid(
      issues,
      `${path}.${key}`,
      errorMessage(
        "saved-query-id-invalid",
        `${key} must be a non-empty string of at most ${MAX_ID_LENGTH}`,
      ),
    );
  }
}

function optional_boolean(
  record: PlainRecord,
  key: string,
  path: string,
  issues: SavedQueryIssueSink,
): void {
  const value = ownValue(record, key);
  if (value !== undefined && typeof value !== "boolean") {
    invalid(
      issues,
      `${path}.${key}`,
      errorMessage("saved-query-flag-not-boolean", `${key} must be a boolean`),
    );
  }
}

/**
 * A locator is public: a URL with a user name or password is rejected, so a
 * credential cannot be saved by mistake in the workbook.
 */
function validate_locator(value: unknown, path: string, issues: SavedQueryIssueSink): void {
  if (value === undefined) return;

  if (!is_bounded_string(value, MAX_LOCATOR_LENGTH)) {
    invalid(
      issues,
      path,
      errorMessage(
        "saved-query-locator-invalid",
        `locator must be a non-empty string of at most ${MAX_LOCATOR_LENGTH}`,
      ),
    );
    return;
  }

  if (URL.canParse(value)) {
    const url = new URL(value);
    if (url.username !== "" || url.password !== "") {
      invalid(
        issues,
        path,
        errorMessage(
          "saved-query-locator-has-credentials",
          "locator must not contain a user name or password",
        ),
      );
    }
  }
}

function validate_columns(value: unknown, path: string, issues: SavedQueryIssueSink): void {
  if (!Array.isArray(value) || value.length === 0) {
    invalid(
      issues,
      path,
      errorMessage("saved-query-columns-not-array", "columns must be a non-empty array"),
    );
    return;
  }

  if (value.length > MAX_SOURCE_COLUMNS) {
    issues.push({
      path,
      code: "resource-limit",
      ...issueMessage(
        errorMessage(
          "saved-query-too-many-columns",
          `Source column limit ${MAX_SOURCE_COLUMNS} exceeded`,
        ),
      ),
    });
    return;
  }

  value.forEach((column: unknown, index) => {
    const column_path = `${path}[${index}]`;
    if (!isPlainRecord(column)) {
      invalid(
        issues,
        column_path,
        errorMessage("saved-query-column-not-object", "column must be an object"),
      );
      return;
    }

    require_id(column, "id", column_path, issues);
    require_id(column, "name", column_path, issues);

    const type = ownValue(column, "type");
    if (typeof type !== "string" || COLUMN_TYPES[type] !== true) {
      invalid(
        issues,
        `${column_path}.type`,
        errorMessage("saved-query-column-type-invalid", "type must be a query column type"),
      );
    }
  });
}

function validate_source_shape(value: unknown, path: string, issues: SavedQueryIssueSink): void {
  if (!isPlainRecord(value)) {
    invalid(
      issues,
      path,
      errorMessage("saved-query-source-not-object", "source must be an object"),
    );
    return;
  }

  const kind = ownValue(value, "kind");
  if (typeof kind !== "string" || SOURCE_KINDS[kind] !== true) {
    invalid(
      issues,
      `${path}.kind`,
      errorMessage("saved-query-source-kind-invalid", "kind must be csv, json or host"),
    );
    return;
  }

  require_id(value, "sourceId", path, issues);
  validate_columns(ownValue(value, "columns"), `${path}.columns`, issues);

  if (kind === "host") return;

  validate_locator(ownValue(value, "locator"), `${path}.locator`, issues);

  if (kind === "csv") {
    const delimiter = ownValue(value, "delimiter");
    if (
      delimiter !== undefined &&
      (!is_index(delimiter) || delimiter === 0 || delimiter > MAX_ASCII)
    ) {
      invalid(
        issues,
        `${path}.delimiter`,
        errorMessage(
          "saved-query-delimiter-invalid",
          "delimiter must be an ASCII byte other than NUL",
        ),
      );
    }

    optional_boolean(value, "headers", path, issues);
    optional_boolean(value, "emptyIsNull", path, issues);
    return;
  }

  const record_path = ownValue(value, "path");
  if (
    record_path !== undefined &&
    (!Array.isArray(record_path) ||
      record_path.length > MAX_PATH_LENGTH ||
      !record_path.every((field: unknown) => typeof field === "string"))
  ) {
    invalid(
      issues,
      `${path}.path`,
      errorMessage(
        "saved-query-record-path-invalid",
        `path must be at most ${MAX_PATH_LENGTH} member names`,
      ),
    );
  }
}

function validate_steps_shape(value: unknown, path: string, issues: SavedQueryIssueSink): void {
  if (!Array.isArray(value)) {
    invalid(issues, path, errorMessage("saved-query-steps-not-array", "steps must be an array"));
    return;
  }

  if (value.length > MAX_STEPS) {
    issues.push({
      path,
      code: "resource-limit",
      ...issueMessage(
        errorMessage("saved-query-too-many-steps", `Query step limit ${MAX_STEPS} exceeded`),
      ),
    });
    return;
  }

  value.forEach((step: unknown, index) => {
    const step_path = `${path}[${index}]`;
    if (!isPlainRecord(step)) {
      invalid(
        issues,
        step_path,
        errorMessage("saved-query-step-not-object", "step must be an object"),
      );
      return;
    }

    const kind = ownValue(step, "kind");
    if (typeof kind !== "string" || STEP_KINDS[kind] !== true) {
      invalid(
        issues,
        `${step_path}.kind`,
        errorMessage("saved-query-step-kind-invalid", "kind must be a query step kind"),
      );
      return;
    }

    // Dependencies are checked here; the rest of each step is checked by the engine.
    if (kind === "join") require_id(step, "input", step_path, issues);
  });
}

function validate_output_shape(value: unknown, path: string, issues: SavedQueryIssueSink): void {
  if (value === undefined) return;

  if (!isPlainRecord(value)) {
    invalid(
      issues,
      path,
      errorMessage("saved-query-output-not-object", "output must be an object"),
    );
    return;
  }

  require_id(value, "table", path, issues);
  require_id(value, "tableName", path, issues);

  const anchor = ownValue(value, "anchor");
  if (
    !isPlainRecord(anchor) ||
    !is_bounded_string(ownValue(anchor, "sheet"), MAX_ID_LENGTH) ||
    !is_index(ownValue(anchor, "row")) ||
    !is_index(ownValue(anchor, "col"))
  ) {
    invalid(
      issues,
      `${path}.anchor`,
      errorMessage("saved-query-anchor-invalid", "anchor must be a cell address"),
    );
  }
}

/** Shape checks for one untrusted saved query. */
export function validateSavedQueryShape(
  value: unknown,
  path: string,
  issues: SavedQueryIssueSink,
): void {
  if (!isPlainRecord(value)) {
    invalid(issues, path, errorMessage("saved-query-not-object", "Query must be an object"));
    return;
  }

  require_id(value, "id", path, issues);
  require_id(value, "name", path, issues);
  validate_source_shape(ownValue(value, "source"), `${path}.source`, issues);
  validate_steps_shape(ownValue(value, "steps"), `${path}.steps`, issues);
  validate_output_shape(ownValue(value, "output"), `${path}.output`, issues);
}

/** IDs of the saved queries that `query` joins, in step order. */
function query_dependencies(query: SavedQuery): string[] {
  const inputs: string[] = [];
  for (const step of query.steps) {
    if (step.kind === "join") inputs.push(step.input);
  }

  return inputs;
}

/**
 * Structural checks for shape-valid queries: unique IDs, unique names when
 * letter case is ignored, joins that name another existing query, no join
 * cycle, and at most one query per output table.
 */
function validate_query_structure(
  queries: readonly SavedQuery[],
  path: string,
  issues: SavedQueryIssueSink,
): void {
  if (queries.length > MAX_QUERIES) {
    issues.push({
      path,
      code: "resource-limit",
      ...issueMessage(
        errorMessage("too-many-saved-queries", `Workbook query limit ${MAX_QUERIES} exceeded`),
      ),
    });
    return;
  }

  const indexes = new Map<string, number>();
  const names = new Set<string>();
  const tables = new Set<string>();

  queries.forEach((query, index) => {
    const item_path = `${path}[${index}]`;
    if (indexes.has(query.id)) {
      issues.push({
        path: `${item_path}.id`,
        code: "duplicate-id",
        ...issueMessage(
          errorMessage("saved-query-id-duplicate", "Query IDs must be unique in the workbook"),
        ),
      });
    }
    indexes.set(query.id, index);

    const name = query.name.normalize("NFC").toLowerCase();
    if (names.has(name)) {
      issues.push({
        path: `${item_path}.name`,
        code: "duplicate-id",
        ...issueMessage(
          errorMessage(
            "saved-query-name-duplicate",
            "Query names must be unique when letter case and Unicode form are ignored",
          ),
        ),
      });
    }
    names.add(name);

    if (query.output) {
      if (tables.has(query.output.table)) {
        issues.push({
          path: `${item_path}.output.table`,
          code: "duplicate-id",
          ...issueMessage(
            errorMessage(
              "saved-query-output-table-shared",
              "At most one query may own an output table",
            ),
          ),
        });
      }
      tables.add(query.output.table);
    }
  });

  queries.forEach((query, index) => {
    for (const input of query_dependencies(query)) {
      if (!indexes.has(input)) {
        issues.push({
          path: `${path}[${index}].steps`,
          code: "missing-reference",
          ...issueMessage(
            errorMessage("saved-query-join-input-missing", "A join must name another saved query"),
          ),
        });
      }
    }
  });

  if (has_dependency_cycle(queries, indexes)) {
    issues.push({
      path,
      code: "invalid-value",
      ...issueMessage(errorMessage("saved-query-join-cycle", "Query joins must not form a cycle")),
    });
  }
}

/** Iterative three-colour depth-first search, so a long chain cannot overflow the stack. */
function has_dependency_cycle(
  queries: readonly SavedQuery[],
  indexes: ReadonlyMap<string, number>,
): boolean {
  const VISITING = 1;
  const DONE = 2;
  const states = new Uint8Array(queries.length);
  const dependencies = queries.map((query) =>
    query_dependencies(query).flatMap((input) => {
      const index = indexes.get(input);
      return index === undefined ? [] : [index];
    }),
  );

  for (let root = 0; root < queries.length; root += 1) {
    if (states[root] !== 0) continue;

    const stack: Array<[node: number, next: number]> = [[root, 0]];
    states[root] = VISITING;

    while (stack.length > 0) {
      const frame = stack[stack.length - 1];
      if (frame === undefined) break;

      const [node, next] = frame;
      const child = dependencies[node]?.[next];
      if (child === undefined) {
        states[node] = DONE;
        stack.pop();
        continue;
      }

      frame[1] = next + 1;
      if (states[child] === VISITING) return true;
      if (states[child] === 0) {
        states[child] = VISITING;
        stack.push([child, 0]);
      }
    }
  }

  return false;
}

/** Shape and structural checks for an untrusted saved query list. */
export function validateSavedQueriesShape(
  value: unknown,
  path: string,
  issues: SavedQueryIssueSink,
): void {
  if (!Array.isArray(value)) {
    invalid(issues, path, errorMessage("saved-queries-not-array", "queries must be an array"));
    return;
  }

  if (value.length > MAX_QUERIES) {
    issues.push({
      path,
      code: "resource-limit",
      ...issueMessage(
        errorMessage("too-many-saved-queries", `Workbook query limit ${MAX_QUERIES} exceeded`),
      ),
    });
    return;
  }

  const shape_issues: SavedQueryIssue[] = [];
  value.forEach((entry, index) => {
    validateSavedQueryShape(entry, `${path}[${index}]`, shape_issues);
  });
  if (shape_issues.length > 0) {
    issues.push(...shape_issues);
    return;
  }

  // The shape checks above prove every entry is a saved query.
  validate_query_structure(value as SavedQuery[], path, issues);
}

/** Admission checks for a shape-valid query that replaces the one with its ID. */
export function validateQueryAdmission(
  query: SavedQuery,
  queries: readonly SavedQuery[] | undefined,
  issues: SavedQueryIssueSink,
): void {
  validate_query_structure(withQuery(queries, query) ?? [], "queries", issues);
}

/**
 * Admission checks for removing `id`: no remaining query may join it, so a
 * saved definition never names a missing input.
 */
export function validateQueryRemoval(
  id: string,
  queries: readonly SavedQuery[] | undefined,
  issues: SavedQueryIssueSink,
): void {
  if (!findQuery(queries, id)) {
    issues.push({
      path: "id",
      code: "missing-reference",
      ...issueMessage(errorMessage("saved-query-not-found", "No saved query has this ID")),
    });
    return;
  }

  validate_query_structure(withoutQuery(queries, id) ?? [], "queries", issues);
}

function clone_source(source: SavedQuerySource): SavedQuerySource {
  // Sources are plain JSON data, so a structured clone keeps every defined field.
  return structuredClone(source);
}

/** Deep copy of one saved query. */
export function cloneQuery(query: SavedQuery): SavedQuery {
  return {
    id: query.id,
    name: query.name,
    source: clone_source(query.source),
    steps: structuredClone(query.steps),
    ...(query.output
      ? {
          output: {
            table: query.output.table,
            tableName: query.output.tableName,
            anchor: { ...query.output.anchor },
          },
        }
      : {}),
  };
}

/** Deep copies of `queries`, or none. */
function clone_queries(queries: readonly SavedQuery[] | undefined): SavedQuery[] {
  return (queries ?? []).map(cloneQuery);
}

/**
 * A copy of `queries` with `query` inserted, or replacing the one with its
 * ID. Order is insertion order, so a replaced query keeps its position.
 */
export function withQuery(
  queries: readonly SavedQuery[] | undefined,
  query: SavedQuery,
): SavedQuery[] {
  const next = clone_queries(queries);
  const index = next.findIndex((candidate) => candidate.id === query.id);
  if (index < 0) next.push(cloneQuery(query));
  else next[index] = cloneQuery(query);
  return next;
}

/** A copy of `queries` without `id`; an empty list is `undefined`, meaning no queries. */
export function withoutQuery(
  queries: readonly SavedQuery[] | undefined,
  id: string,
): SavedQuery[] | undefined {
  const next = clone_queries(queries).filter((candidate) => candidate.id !== id);
  return next.length > 0 ? next : undefined;
}

/**
 * `queries` with each query after the queries it joins, and otherwise in
 * their order: an order in which `setQuery` can add them one at a time. A
 * valid list has no join cycle; queries of one would stay last, in order.
 */
export function queriesInJoinOrder(queries: readonly SavedQuery[]): SavedQuery[] {
  const ordered: SavedQuery[] = [];
  const placed = new Set<string>();
  let pending: readonly SavedQuery[] = queries;
  while (pending.length > 0) {
    const waiting: SavedQuery[] = [];
    for (const query of pending) {
      if (query_dependencies(query).every((input) => placed.has(input))) {
        ordered.push(query);
        placed.add(query.id);
      } else {
        waiting.push(query);
      }
    }

    if (waiting.length === pending.length) {
      ordered.push(...waiting);
      break;
    }
    pending = waiting;
  }

  return ordered;
}

export function findQuery(
  queries: readonly SavedQuery[] | undefined,
  id: string,
): SavedQuery | undefined {
  return queries?.find((candidate) => candidate.id === id);
}
