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

/** Field rules in the order they are checked; `fieldRules` builds them once. */
export type FieldRules = readonly (readonly [key: string, rule: FieldRule])[];

export function fieldRules(fields: Readonly<Record<string, FieldRule>>): FieldRules {
  return Object.entries(fields);
}

/** Whether `value` follows `rule`. */
function follows(value: unknown, rule: FieldRule): boolean {
  switch (rule) {
    case "id":
      return typeof value === "string" && value.length > 0;
    case "string":
      return typeof value === "string";
    case "string?":
      return value === undefined || typeof value === "string";
    case "boolean":
      return typeof value === "boolean";
    case "boolean?":
      return value === undefined || typeof value === "boolean";
    case "count":
      return nonNegativeInteger(value) && value > 0;
    case "index?":
      return value === undefined || nonNegativeInteger(value);
    default:
      return nonNegativeInteger(value);
  }
}

/** What a value that breaks `rule` should have been, as an issue message says it. */
const EXPECTED: Readonly<Record<FieldRule, string>> = {
  id: "a non-empty string",
  string: "a string",
  "string?": "a string",
  boolean: "a boolean",
  "boolean?": "a boolean",
  index: "a non-negative integer",
  "index?": "a non-negative integer",
  count: "a positive integer",
  coordinate: "a non-negative integer",
};

/**
 * Report `value`, the field `key` of the record at `path`, unless it follows
 * `rule`. For a field the caller reads itself, to use its value too.
 */
export function checkValue(
  value: unknown,
  path: string,
  issues: ValidationIssueSink,
  key: string,
  rule: FieldRule,
): void {
  if (follows(value, rule)) return;

  const out_of_bounds =
    rule === "coordinate" && typeof value === "number" && Number.isInteger(value) && value < 0;
  invalid(
    issues,
    `${path}.${key}`,
    `${key} must be ${EXPECTED[rule]}`,
    out_of_bounds ? "out-of-bounds" : "invalid-value",
  );
}

/** Check `record[key]` against `rule`. */
export function checkField(
  record: PlainRecord,
  path: string,
  issues: ValidationIssueSink,
  key: string,
  rule: FieldRule,
): void {
  checkValue(ownValue(record, key), path, issues, key, rule);
}

/**
 * Check each field of `record` against its rule, in the order `fields` lists
 * them. `read`, when given, reads the fields instead of `ownValue`.
 */
export function checkFields(
  record: PlainRecord,
  path: string,
  issues: ValidationIssueSink,
  fields: FieldRules,
  read?: FieldReader,
): void {
  for (const [key, rule] of fields) {
    checkValue(
      read === undefined ? ownValue(record, key) : read(record, key),
      path,
      issues,
      key,
      rule,
    );
  }
}

/** The engine compares names as they are, so `é` must have one spelling. */
export function checkName(
  record: PlainRecord,
  key: string,
  max: number,
  path: string,
  issues: ValidationIssueSink,
): void {
  checkLength(record, key, max, path, issues);
  const text = ownValue(record, key);
  if (typeof text === "string" && text !== text.normalize("NFC")) {
    invalid(issues, `${path}.${key}`, `${key} must be in NFC form`);
  }
}

export function checkLength(
  record: PlainRecord,
  key: string,
  max: number,
  path: string,
  issues: ValidationIssueSink,
): void {
  const text = ownValue(record, key);
  if (typeof text === "string" && text.length > max) {
    invalid(issues, `${path}.${key}`, `${key} is longer than ${max} characters`);
  }
}

/** A check of a record whose fields all follow `fields`. */
export function recordCheck(
  fields: Readonly<Record<string, FieldRule>>,
): (value: unknown, path: string, issues: ValidationIssueSink) => void {
  const rules = fieldRules(fields);
  return (value, path, issues) => {
    const record = recordAt(value, path, issues);
    if (record) checkFields(record, path, issues, rules);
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
