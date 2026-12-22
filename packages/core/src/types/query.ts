// Saved query contracts: the source, ordered steps and output table of one
// workbook query. No runtime values live here; `@sheetwrite/queries` runs them.

import type { CellAddress } from "./coordinates.js";
import type { WorkbookTableId } from "./table.js";

/** Physical column types; mixed columns use compact typed payload lanes. */
export type QueryColumnType = "number" | "logical" | "text" | "date" | "dateTime" | "mixed";

/** Stable identity is separate from the field name used by source records. */
export interface QueryColumnSpec {
  /** Stable ID that query steps use to refer to the column. */
  readonly id: string;
  /** Field name in the source records, such as a CSV header or a JSON member name. */
  readonly name: string;
  /** Type the column's values are read as. */
  readonly type: QueryColumnType;
}

/** Data-only predicate trees use M null logic; only logical true selects a row. */
export type QueryPredicate =
  | {
      readonly kind: "compare";
      readonly column: string;
      readonly op: "eq" | "neq" | "lt" | "lte" | "gt" | "gte";
      readonly value: string | number | boolean | null;
    }
  | { readonly kind: "isNull"; readonly column: string }
  | { readonly kind: "isTrue"; readonly column: string }
  | { readonly kind: "contains"; readonly column: string; readonly text: string }
  | { readonly kind: "and" | "or"; readonly predicates: readonly QueryPredicate[] }
  | { readonly kind: "not"; readonly predicate: QueryPredicate };

/** Join kinds retain duplicate matches and match null keys to null keys. */
export type QueryJoinKind =
  | "inner"
  | "left"
  | "right"
  | "full"
  | "leftSemi"
  | "rightSemi"
  | "leftAnti"
  | "rightAnti";

/** Column is required except for countRows; numeric aggregates ignore nulls. */
export interface QueryAggregate {
  /** Stable ID of the output column the aggregate makes. */
  readonly id: string;
  /** Header text of that output column. */
  readonly name: string;
  /** `countRows` counts rows; `count` counts non-null values; the others work on numbers. */
  readonly op: "countRows" | "count" | "sum" | "average" | "min" | "max";
  /** ID of the column the aggregate reads. */
  readonly column?: string;
}

/**
 * Saved step order is execution order; each column reference is a stable identity.
 * In a saved query, a join `input` is the ID of another saved query.
 */
export type QueryStep =
  | { readonly kind: "filter"; readonly predicate: QueryPredicate }
  | { readonly kind: "select"; readonly columns: readonly string[] }
  | { readonly kind: "rename"; readonly columns: readonly (readonly [id: string, name: string])[] }
  | {
      readonly kind: "changeType";
      readonly column: string;
      readonly type: QueryColumnType;
      /** `null` turns failed conversions and errors the column already had into null. */
      readonly onError: "error" | "null";
    }
  | {
      readonly kind: "join";
      readonly input: string;
      readonly keys: readonly (readonly [left: string, right: string])[];
      readonly join: QueryJoinKind;
    }
  | {
      readonly kind: "group";
      readonly keys: readonly string[];
      readonly aggregates: readonly QueryAggregate[];
    }
  | {
      readonly kind: "unpivot";
      readonly columns: readonly string[];
      readonly attribute: { readonly id: string; readonly name: string };
      readonly value: { readonly id: string; readonly name: string };
    };

/**
 * Where a saved query reads its data. Your fetch callback resolves
 * `sourceId` to bytes or batches and applies any credentials itself. A
 * `locator` is a public, credential-free address such as an `https` URL;
 * it never holds tokens, signed parameters or passwords.
 */
export type SavedQuerySource =
  | {
      readonly kind: "csv";
      readonly sourceId: string;
      readonly locator?: string;
      readonly columns: readonly QueryColumnSpec[];
      /** ASCII delimiter byte; default comma. */
      readonly delimiter?: number;
      /** Whether the first record names the columns; default true. */
      readonly headers?: boolean;
      /** Whether an empty field is null rather than empty text; default true. */
      readonly emptyIsNull?: boolean;
    }
  | {
      readonly kind: "json";
      readonly sourceId: string;
      readonly locator?: string;
      readonly columns: readonly QueryColumnSpec[];
      /** Member names from the root to the record array; default the root. */
      readonly path?: readonly string[];
    }
  | {
      /** Typed column batches that your app supplies directly. */
      readonly kind: "host";
      readonly sourceId: string;
      readonly columns: readonly QueryColumnSpec[];
    };

/**
 * The workbook table that holds a query's last refreshed values. Its top-left
 * cell is `anchor`; the first row is the header row. The table cells are the
 * saved result, so a workbook without the query engine still reads them.
 */
export interface SavedQueryOutput {
  /** Stable `WorkbookTable.id`; refresh creates the table if it is absent. */
  readonly table: WorkbookTableId;
  /** Structured-reference name used when refresh creates the table. */
  readonly tableName: string;
  /** Top-left cell of the output table, where its header row starts. */
  readonly anchor: CellAddress;
}

/** One saved, refreshable query. Definitions never contain your credentials. */
export interface SavedQuery {
  /** Stable identity, unique in the workbook. */
  readonly id: string;
  /** Display name, unique in the workbook when letter case is ignored. */
  readonly name: string;
  /** Where the query reads its rows, and their columns. */
  readonly source: SavedQuerySource;
  /** Transformations applied to the source rows, in order. */
  readonly steps: readonly QueryStep[];
  /** Absent for a query that only feeds other queries. */
  readonly output?: SavedQueryOutput;
}

/** One place where Excel runs a query differently from the Sheetwrite engine. */
export interface PowerQueryLoss {
  /** `SavedQuery.id` of the query the loss is in. */
  readonly query: string;
  /** Zero-based step, or null for the source or the query as a whole. */
  readonly step: number | null;
  /** Stable code, such as `host-source` on export or `number-type` on import. */
  readonly code: string;
}

/** A `Section1.m` document and the member name each query was written under. */
export interface PowerQueryExport {
  /** The full M text of the `section Section1;` document. */
  readonly section: string;
  /** Section member name for each query, in the order the queries were given. */
  readonly members: readonly string[];
  /** Places where Excel will run the written M differently from Sheetwrite. */
  readonly losses: readonly PowerQueryLoss[];
}

/** An imported section member outside the supported subset, kept as text. */
export interface PowerQueryUnsupported {
  /** Name of the section member that could not be read as a query. */
  readonly member: string;
  /** Stable code, such as `syntax`, `source`, `step`, `argument` or `dependency`. */
  readonly reason: string;
  /** The M function or form involved, if known. */
  readonly detail: string;
  /** The member's original text. */
  readonly text: string;
}

/** Queries read from M, without outputs; the XLSX reader binds them to tables. */
export interface PowerQueryImport {
  /** Queries read from the members the codec supports. */
  readonly queries: readonly SavedQuery[];
  /**
   * Places where the Sheetwrite engine runs an imported query differently from Excel. A codec
   * that does not look for them leaves the list out.
   */
  readonly losses?: readonly PowerQueryLoss[];
  /** Members the codec could not read, kept with their original text. */
  readonly unsupported: readonly PowerQueryUnsupported[];
}

/**
 * Translates saved queries to and from Power Query M. Import reads text only:
 * it never evaluates M or fetches a source. `@sheetwrite/queries` provides one.
 */
export interface PowerQueryCodec {
  /** Writes the queries as one `section Section1;` M document. */
  encode(queries: readonly SavedQuery[]): PowerQueryExport;
  /** Throws when the text is not a `section Section1;` document. */
  decode(section: string): PowerQueryImport;
}

/** What the Data commands need from a grid's queries. Messages are for the user. */
export interface QueryCommands {
  /** Checks the plan in the engine, then saves it; returns why it was not saved, or null. */
  define(query: SavedQuery): string | null;
  /**
   * Refreshes the given queries, or every query with an output table when
   * `ids` is null. Resolves to why nothing was written, or null when it was.
   */
  refresh(ids: readonly string[] | null, signal: AbortSignal): Promise<string | null>;
}
