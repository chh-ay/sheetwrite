// Really wanted: queries whose sources and steps are the document's own JSON.

import type {
  QueryAggregate,
  QueryColumnSpec,
  QueryJoinKind,
  QueryPredicate,
  QueryStep,
  SavedQuery,
  SavedQuerySource,
} from "@sheetwrite/core";

import { QueryError } from "./errors.js";
import type { QuerySource } from "./types.js";

type Literal = string | number | boolean | null;

type DocumentCondition =
  | { compare: { columnId: string; operator: DocumentOperator; value: Literal } }
  | { isNull: string }
  | { isTrue: string }
  | { contains: { columnId: string; text: string } }
  | { and: DocumentCondition[] }
  | { or: DocumentCondition[] }
  | { not: DocumentCondition };

type DocumentOperator =
  | "equal"
  | "notEqual"
  | "less"
  | "lessOrEqual"
  | "greater"
  | "greaterOrEqual";

type DocumentSummary =
  | { rowCount: true }
  | { valueCount: string }
  | { sum: string }
  | { average: string }
  | { min: string }
  | { max: string };

interface NamedColumn {
  id: string;
  name: string;
}

type DocumentStep =
  | { filter: DocumentCondition }
  | { select: readonly string[] }
  | { rename: { columnId: string; name: string }[] }
  | {
      changeType: {
        columnId: string;
        type: QueryColumnSpec["type"];
        turnsErrorsIntoNull?: boolean;
      };
    }
  | {
      join: {
        queryId: string;
        kind: QueryJoinKind;
        keys: { leftColumnId: string; rightColumnId: string }[];
      };
    }
  | {
      group: {
        keyColumnIds: readonly string[];
        aggregates: (NamedColumn & { summary: DocumentSummary })[];
      };
    }
  | {
      unpivot: { columnIds: readonly string[]; nameColumn: NamedColumn; valueColumn: NamedColumn };
    };

interface SavedStep {
  id: string;
  order: number;
  step: DocumentStep;
}

interface DocumentFile {
  sourceId: string;
  locator?: string;
  columns: QueryColumnSpec[];
}

type DocumentSource =
  | {
      csv: DocumentFile & {
        delimiter?: string;
        hasNoHeaderRow?: boolean;
        keepsEmptyText?: boolean;
      };
    }
  | { json: DocumentFile & { path?: string[] } }
  | { host: DocumentFile };

const OPERATORS = {
  eq: "equal",
  neq: "notEqual",
  lt: "less",
  lte: "lessOrEqual",
  gt: "greater",
  gte: "greaterOrEqual",
} as const;
const COMPARISONS = {
  equal: "eq",
  notEqual: "neq",
  less: "lt",
  lessOrEqual: "lte",
  greater: "gt",
  greaterOrEqual: "gte",
} as const;
const COMMA = ",";
const LAST_ASCII_CODE = 0x7f;

function invalid(code: string, step: number | null = null): QueryError {
  return new QueryError({ code, column: null, step, row: null });
}

function json_of(definition: object): string {
  try {
    return JSON.stringify(definition);
  } catch {
    // JSON holds no BigInt and no cycle.
    throw invalid("definition");
  }
}

function condition_of(predicate: QueryPredicate): DocumentCondition {
  switch (predicate.kind) {
    case "compare": {
      const { column, op, value } = predicate;
      // JSON would turn it into null, which compares differently.
      if (typeof value === "number" && !Number.isFinite(value)) throw invalid("definition");

      return { compare: { columnId: column, operator: OPERATORS[op], value } };
    }
    case "isNull":
      return { isNull: predicate.column };
    case "isTrue":
      return { isTrue: predicate.column };
    case "contains":
      return { contains: { columnId: predicate.column, text: predicate.text } };
    case "and":
      return { and: predicate.predicates.map(condition_of) };
    case "or":
      return { or: predicate.predicates.map(condition_of) };
    case "not":
      return { not: condition_of(predicate.predicate) };
  }
}

function predicate_of(condition: DocumentCondition): QueryPredicate {
  if ("compare" in condition) {
    const { columnId: column, operator, value } = condition.compare;
    return { kind: "compare", column, op: COMPARISONS[operator], value };
  }
  if ("isNull" in condition) return { kind: "isNull", column: condition.isNull };
  if ("isTrue" in condition) return { kind: "isTrue", column: condition.isTrue };
  if ("contains" in condition) {
    return {
      kind: "contains",
      column: condition.contains.columnId,
      text: condition.contains.text,
    };
  }
  if ("and" in condition) return { kind: "and", predicates: condition.and.map(predicate_of) };
  if ("or" in condition) return { kind: "or", predicates: condition.or.map(predicate_of) };

  return { kind: "not", predicate: predicate_of(condition.not) };
}

function summary_of({ op, column }: QueryAggregate, step: number): DocumentSummary {
  if (op === "countRows") {
    if (column !== undefined) throw invalid("aggregate", step);
    return { rowCount: true };
  }
  if (column === undefined) throw invalid("aggregate", step);

  switch (op) {
    case "count":
      return { valueCount: column };
    case "sum":
      return { sum: column };
    case "average":
      return { average: column };
    case "min":
      return { min: column };
    case "max":
      return { max: column };
  }
}

function aggregate_of(id: string, name: string, summary: DocumentSummary): QueryAggregate {
  if ("rowCount" in summary) return { id, name, op: "countRows" };
  if ("valueCount" in summary) return { id, name, op: "count", column: summary.valueCount };
  if ("sum" in summary) return { id, name, op: "sum", column: summary.sum };
  if ("average" in summary) return { id, name, op: "average", column: summary.average };
  if ("min" in summary) return { id, name, op: "min", column: summary.min };

  return { id, name, op: "max", column: summary.max };
}

function document_step(step: QueryStep, index: number): DocumentStep {
  switch (step.kind) {
    case "filter":
      return { filter: condition_of(step.predicate) };
    case "select":
      return { select: step.columns };
    case "rename":
      return { rename: step.columns.map(([columnId, name]) => ({ columnId, name })) };
    case "changeType":
      if (step.onError !== "error" && step.onError !== "null") throw invalid("definition", index);

      return {
        changeType: {
          columnId: step.column,
          type: step.type,
          turnsErrorsIntoNull: step.onError === "null",
        },
      };
    case "join":
      return {
        join: {
          queryId: step.input,
          kind: step.join,
          keys: step.keys.map(([leftColumnId, rightColumnId]) => ({ leftColumnId, rightColumnId })),
        },
      };
    case "group":
      return {
        group: {
          keyColumnIds: step.keys,
          aggregates: step.aggregates.map((aggregate) => ({
            id: aggregate.id,
            name: aggregate.name,
            summary: summary_of(aggregate, index),
          })),
        },
      };
    case "unpivot":
      return {
        unpivot: {
          columnIds: step.columns,
          nameColumn: { id: step.attribute.id, name: step.attribute.name },
          valueColumn: { id: step.value.id, name: step.value.name },
        },
      };
  }
}

function public_step(step: DocumentStep): QueryStep {
  if ("filter" in step) return { kind: "filter", predicate: predicate_of(step.filter) };
  if ("select" in step) return { kind: "select", columns: step.select };
  if ("rename" in step) {
    return {
      kind: "rename",
      columns: step.rename.map(({ columnId, name }) => [columnId, name] as const),
    };
  }
  if ("changeType" in step) {
    const { columnId: column, type, turnsErrorsIntoNull } = step.changeType;
    return { kind: "changeType", column, type, onError: turnsErrorsIntoNull ? "null" : "error" };
  }
  if ("join" in step) {
    const { queryId: input, kind: join, keys } = step.join;
    return {
      kind: "join",
      input,
      join,
      keys: keys.map(({ leftColumnId, rightColumnId }) => [leftColumnId, rightColumnId] as const),
    };
  }
  if ("group" in step) {
    return {
      kind: "group",
      keys: step.group.keyColumnIds,
      aggregates: step.group.aggregates.map(({ id, name, summary }) =>
        aggregate_of(id, name, summary),
      ),
    };
  }

  const { columnIds: columns, nameColumn: attribute, valueColumn: value } = step.unpivot;
  return { kind: "unpivot", columns, attribute, value };
}

const saved_steps = (steps: readonly QueryStep[]): SavedStep[] =>
  steps.map((step, index) => ({
    id: `${index + 1}`,
    order: index,
    step: document_step(step, index),
  }));

const document_columns = (columns: readonly QueryColumnSpec[]): QueryColumnSpec[] =>
  columns.map(({ id, name, type }) => ({ id, name, type }));

interface CsvOptions {
  readonly delimiter?: number;
  readonly headers?: boolean;
  readonly emptyIsNull?: boolean;
}

function delimiter_of(code: number): string {
  if (!Number.isInteger(code) || code < 0 || code > LAST_ASCII_CODE) throw invalid("definition");
  return String.fromCharCode(code);
}

function csv_options({ delimiter, headers, emptyIsNull }: CsvOptions) {
  return {
    ...(delimiter === undefined ? {} : { delimiter: delimiter_of(delimiter) }),
    hasNoHeaderRow: headers === false,
    keepsEmptyText: emptyIsNull === false,
  };
}

function document_source(source: SavedQuerySource): DocumentSource {
  const columns = document_columns(source.columns);
  const { sourceId } = source;
  if (source.kind === "host") return { host: { sourceId, columns } };

  const file = {
    sourceId,
    ...(source.locator === undefined ? {} : { locator: source.locator }),
    columns,
  };
  if (source.kind === "csv") return { csv: { ...file, ...csv_options(source) } };
  if (source.kind === "json") return { json: { ...file, path: [...(source.path ?? [])] } };
  throw invalid("definition");
}

function public_source(source: DocumentSource): SavedQuerySource {
  if ("host" in source) return { kind: "host", ...source.host };
  if ("json" in source) return { kind: "json", ...source.json };

  const { delimiter = COMMA, hasNoHeaderRow, keepsEmptyText, ...file } = source.csv;
  return {
    kind: "csv",
    ...file,
    delimiter: delimiter.charCodeAt(0),
    headers: hasNoHeaderRow !== true,
    emptyIsNull: keepsEmptyText !== true,
  };
}

/** The document's JSON of a source. A source outside a workbook has no name, so it gets one. */
export function sourceJson(source: QuerySource): string {
  const file = { sourceId: "source", columns: document_columns(source.columns) };
  if (source.format === "csv") return json_of({ csv: { ...file, ...csv_options(source) } });
  if (source.format === "json")
    return json_of({ json: { ...file, path: [...(source.path ?? [])] } });
  throw invalid("definition");
}

export function stepsJson(steps: readonly QueryStep[]): string {
  return json_of(saved_steps(steps));
}

/** Without the output table, which Power Query's language has no place for. */
export function savedQueryJson(query: SavedQuery): string {
  return json_of({
    id: query.id,
    name: query.name,
    source: document_source(query.source),
    steps: saved_steps(query.steps),
  });
}

export function savedQueryOf(json: string): SavedQuery {
  const query: { id: string; name: string; source: DocumentSource; steps: SavedStep[] } =
    JSON.parse(json);

  return {
    id: query.id,
    name: query.name,
    source: public_source(query.source),
    steps: query.steps.map(({ step }) => public_step(step)),
  };
}
