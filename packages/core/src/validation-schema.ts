// The shared vocabulary of every untrusted-shape check: the document
// protocol's, and the feature validators' (pivots, the data model, saved
// queries, dashboards, external links). Each reports path-qualified issues
// into one sink, with the same field rules and the same messages.

import { isPlainRecord, ownValue, type PlainRecord } from "./plain-data.js";

/** Path-qualified validation failure for a document operation. */
export interface DocumentValidationError {
  /** JSON path of the bad value, such as `$.sheets[0].name`. */
  path: string;
  /** What kind of problem it is. */
  code:
    | "unsupported-schema"
    | "invalid-value"
    | "duplicate-id"
    | "missing-reference"
    | "out-of-bounds"
    | "overlapping-merge"
    | "non-serializable"
    | "resource-limit";
  /** A readable explanation of the problem. */
  message: string;
}

/** Where checks append issues; a `DocumentValidationError[]` qualifies. */
export interface ValidationIssueSink {
  push(...issues: DocumentValidationError[]): number;
}

/**
 * Reads one field of a record under validation: `ownValue`, or a direct read
 * for a record the JSON-safety walk already accepted.
 */
export type FieldReader = (record: PlainRecord, key: string) => unknown;

export function nonNegativeInteger(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

export function finiteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

/** Whether `value` is a non-empty string of at most `max` characters. */
export function boundedText(value: unknown, max: number): value is string {
  return typeof value === "string" && value.length > 0 && value.length <= max;
}

export function invalid(
  issues: ValidationIssueSink,
  path: string,
  message: string,
  code: DocumentValidationError["code"] = "invalid-value",
): void {
  issues.push({ path, code, message });
}

export function recordAt(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): PlainRecord | undefined {
  if (isPlainRecord(value)) return value;
  invalid(issues, path, `${path} must be an object`);
  return undefined;
}

export function arrayAt(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
): unknown[] | undefined {
  if (Array.isArray(value)) return value;
  invalid(issues, path, `${path} must be an array`);
  return undefined;
}

/** `record[key]` as an array, or undefined when absent; anything else is reported. */
export function optionalArray(
  record: PlainRecord,
  key: string,
  path: string,
  issues: ValidationIssueSink,
): unknown[] | undefined {
  const value = ownValue(record, key);
  return value === undefined ? undefined : arrayAt(value, `${path}.${key}`, issues);
}

/**
 * The rule a field of a record follows. A `?` suffix makes it optional.
 * `id` is a non-empty string, `index` a non-negative integer, `count` a
 * positive one, and `coordinate` an index whose negative value is reported
 * as out of bounds rather than as invalid.
 */
export type FieldRule =
  | "id"
  | "string"
  | "string?"
  | "boolean"
  | "boolean?"
  | "index"
  | "index?"
  | "count"
  | "coordinate";

/** Check each field of `record` against its rule, in the order `fields` lists them. */
export function checkFields(
  record: PlainRecord,
  path: string,
  issues: ValidationIssueSink,
  fields: Readonly<Record<string, FieldRule>>,
  read: FieldReader = ownValue,
): void {
  for (const key in fields) {
    const rule = fields[key];
    const value = read(record, key);
    if (value === undefined && rule !== undefined && rule.endsWith("?")) continue;

    let expected: string | undefined;
    switch (rule) {
      case "id":
        if (typeof value !== "string" || value.length === 0) expected = "a non-empty string";
        break;
      case "string":
      case "string?":
        if (typeof value !== "string") expected = "a string";
        break;
      case "boolean":
      case "boolean?":
        if (typeof value !== "boolean") expected = "a boolean";
        break;
      case "count":
        if (!nonNegativeInteger(value) || value === 0) expected = "a positive integer";
        break;
      default:
        if (!nonNegativeInteger(value)) expected = "a non-negative integer";
    }
    if (expected === undefined) continue;

    const out_of_bounds =
      rule === "coordinate" && typeof value === "number" && Number.isInteger(value) && value < 0;
    invalid(
      issues,
      `${path}.${key}`,
      `${key} must be ${expected}`,
      out_of_bounds ? "out-of-bounds" : "invalid-value",
    );
  }
}

/** A check of a record whose fields all follow `fields`. */
export function recordCheck(
  fields: Readonly<Record<string, FieldRule>>,
): (value: unknown, path: string, issues: ValidationIssueSink) => void {
  return (value, path, issues) => {
    const record = recordAt(value, path, issues);
    if (record) checkFields(record, path, issues, fields);
  };
}

/**
 * Check each entry of `record[key]`, an optional array, at its own path. Past
 * `max` entries, `label`'s limit is reported first.
 */
export function checkEntries<Sink extends ValidationIssueSink>(
  record: PlainRecord,
  key: string,
  path: string,
  issues: Sink,
  check: (entry: unknown, path: string, issues: Sink) => void,
  max = Number.POSITIVE_INFINITY,
  label = "",
): void {
  const entries = optionalArray(record, key, path, issues);
  if (!entries) return;
  if (entries.length > max) {
    invalid(issues, `${path}.${key}`, `${label} limit ${max} exceeded`, "resource-limit");
  }
  entries.forEach((entry, index) => check(entry, `${path}.${key}[${index}]`, issues));
}
