/**
 * Declarative shapes for benchmark and size evidence files. A shape states what each field must
 * be; `checkEvidence` walks a value against it and throws at the first field that differs, naming
 * the file and the field. Rules that relate several fields stay with the protocol that owns them
 * and throw `evidenceError`, so every rejection names its file and field the same way.
 */

/** Checks `value`, found at `field` (empty for the file itself), and throws a `ShapeError`. */
export type Shape = (value: unknown, field: string) => void;

interface OptionalField {
  readonly optional: Shape;
}

class ShapeError extends Error {
  constructor(
    readonly field: string,
    readonly problem: string,
  ) {
    super(problem);
  }
}

function located(file: string, field: string, problem: string): string {
  return field === "" ? `${file} ${problem}` : `${file}: ${field} ${problem}`;
}

/** An error for a rule a shape cannot state, worded like a shape's own rejection. */
export function evidenceError(file: string, field: string, problem: string): Error {
  return new Error(located(file, field, problem));
}

/**
 * Throws unless `value` has `shape`; the message names `file` and the first field that differs.
 * `field` places a value read from inside a file.
 */
export function checkEvidence<T>(
  shape: Shape,
  value: unknown,
  file: string,
  field = "",
): asserts value is T {
  try {
    shape(value, field);
  } catch (error) {
    if (error instanceof ShapeError) throw evidenceError(file, error.field, error.problem);
    throw error;
  }
}

function child(field: string, key: string | number): string {
  if (typeof key === "number") return `${field}[${key}]`;
  return field === "" ? key : `${field}.${key}`;
}

export function text(
  options: { readonly empty?: boolean; readonly pattern?: RegExp; readonly means?: string } = {},
): Shape {
  const wanted = options.means ?? (options.empty === true ? "a string" : "a non-empty string");
  return (value, field) => {
    if (
      typeof value !== "string" ||
      (options.empty !== true && value.length === 0) ||
      (options.pattern !== undefined && !options.pattern.test(value))
    ) {
      throw new ShapeError(field, `must be ${wanted}`);
    }
  };
}

export const SHA256 = text({ pattern: /^[0-9a-f]{64}$/u, means: "a SHA-256 digest" });
export const GIT_SHA = text({
  pattern: /^[0-9a-f]{40}$/u,
  means: "a 40-character lowercase Git SHA",
});
/** A timestamp exactly as `Date.prototype.toISOString` writes it. */
export const ISO_TIMESTAMP = refine(
  text(),
  (value) => {
    const time = Date.parse(value as string);
    return Number.isFinite(time) && new Date(time).toISOString() === value;
  },
  "must be a canonical ISO timestamp",
);

/** A finite number of at least `min`; `integer` also requires a safe integer. */
export function number(options: { readonly min?: number; readonly integer?: boolean } = {}): Shape {
  const min = options.min ?? Number.NEGATIVE_INFINITY;
  const wanted = `${options.integer === true ? "an integer" : "a finite number"} >= ${min}`;
  return (value, field) => {
    if (
      typeof value !== "number" ||
      !Number.isFinite(value) ||
      value < min ||
      (options.integer === true && !Number.isSafeInteger(value))
    ) {
      throw new ShapeError(field, `must be ${wanted}`);
    }
  };
}

export const COUNT = number({ min: 0, integer: true });
export const NON_NEGATIVE = number({ min: 0 });

export function boolean(): Shape {
  return (value, field) => {
    if (typeof value !== "boolean") throw new ShapeError(field, "must be a boolean");
  };
}

/** Exactly `expected`, compared as JSON so arrays and objects work too. */
export function literal(expected: unknown): Shape {
  const json = JSON.stringify(expected);
  return (value, field) => {
    if (JSON.stringify(value) !== json) throw new ShapeError(field, `must be ${json}`);
  };
}

export function oneOf(values: readonly (string | number)[]): Shape {
  return (value, field) => {
    if (!values.includes(value as string | number)) {
      throw new ShapeError(field, `must be one of: ${values.join(", ")}`);
    }
  };
}

export function nullable(shape: Shape): Shape {
  return (value, field) => {
    if (value !== null) shape(value, field);
  };
}

/** A value with either shape; `means` names both in the rejection. */
export function either(first: Shape, second: Shape, means: string): Shape {
  return (value, field) => {
    try {
      first(value, field);
    } catch (error) {
      if (!(error instanceof ShapeError)) throw error;
      try {
        second(value, field);
      } catch (second_error) {
        if (!(second_error instanceof ShapeError)) throw second_error;
        throw new ShapeError(field, `must be ${means}`);
      }
    }
  };
}

/** An object field that may be absent; when present it has `shape`. */
export function optional(shape: Shape): OptionalField {
  return { optional: shape };
}

/** A shape plus a rule on the value, checked once the shape holds. */
export function refine(shape: Shape, holds: (value: unknown) => boolean, problem: string): Shape {
  return (value, field) => {
    shape(value, field);
    if (!holds(value)) throw new ShapeError(field, problem);
  };
}

function record_of(value: unknown, field: string): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new ShapeError(field, "must be an object");
  }
  return value as Record<string, unknown>;
}

/** An object with exactly these fields: a missing or an unknown field is a rejection. */
export function object(fields: Readonly<Record<string, Shape | OptionalField>>): Shape {
  const entries = Object.entries(fields);
  return (value, field) => {
    const input = record_of(value, field);
    const unknown = Object.keys(input).find((key) => !Object.hasOwn(fields, key));
    if (unknown !== undefined) throw new ShapeError(child(field, unknown), "is not a known field");
    for (const [key, rule] of entries) {
      const nested = input[key];
      if (typeof rule === "function") {
        if (nested === undefined) throw new ShapeError(child(field, key), "is required");
        rule(nested, child(field, key));
      } else if (nested !== undefined) {
        rule.optional(nested, child(field, key));
      }
    }
  };
}

/** An object used as a map: every key passes `key`, every value passes `entry`. */
export function dict(entry: Shape, key: Shape = text()): Shape {
  return (value, field) => {
    for (const [name, nested] of Object.entries(record_of(value, field))) {
      key(name, child(field, name));
      entry(nested, child(field, name));
    }
  };
}

export interface ListOptions {
  /** The exact number of entries. */
  readonly length?: number;
  readonly nonEmpty?: boolean;
  /** Entries whose key repeats are a rejection; the message names the key. */
  readonly uniqueBy?: (entry: never) => string | number;
}

export function list(entry: Shape, options: ListOptions = {}): Shape {
  return (value, field) => {
    if (!Array.isArray(value)) throw new ShapeError(field, "must be an array");
    if (options.length !== undefined && value.length !== options.length) {
      throw new ShapeError(field, `must contain ${options.length} entries`);
    }
    if (options.nonEmpty === true && value.length === 0) {
      throw new ShapeError(field, "must not be empty");
    }
    for (const [index, nested] of value.entries()) entry(nested, child(field, index));
    if (options.uniqueBy !== undefined) {
      const seen = new Set<string | number>();
      for (const nested of value as never[]) {
        const unique_key = options.uniqueBy(nested);
        if (seen.has(unique_key)) {
          throw new ShapeError(field, `has a duplicate entry: ${unique_key}`);
        }
        seen.add(unique_key);
      }
    }
  };
}

/** A value the caller rebuilds from other evidence and compares whole. */
export const UNCHECKED: Shape = () => undefined;

/** A value an existing assertion owns, such as a public type's guard; its message names the field. */
export function asserted(assert: (value: unknown) => void): Shape {
  return (value, field) => {
    try {
      assert(value);
    } catch (error) {
      if (!(error instanceof Error)) throw error;
      throw new ShapeError(field, error.message);
    }
  };
}

/** An object whose `tag` field picks the shape of the rest. */
export function variant(tag: string, shapes: Readonly<Record<string, Shape>>): Shape {
  const tags = Object.keys(shapes);
  return (value, field) => {
    const input = record_of(value, field);
    const shape = typeof input[tag] === "string" ? shapes[input[tag]] : undefined;
    if (shape === undefined) {
      throw new ShapeError(child(field, tag), `must be one of: ${tags.join(", ")}`);
    }
    shape(value, field);
  };
}
