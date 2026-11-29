/**
 * Stable discriminator for every consumer-visible Sheetwrite failure. Messages
 * are diagnostic and are not API contracts. Each `SheetwriteError` subclass
 * narrows `code` to its own codes; this union is the sum of all of them, so a
 * host can `switch (error.code)`. The union costs no bytes at run time.
 */
export type SheetwriteErrorCode =
  | "initialization-failed"
  | "initialization-required"
  | "engine-failed"
  | "datasource-request-failed"
  | "renderer-fallback"
  | "export-failed"
  | "xlsx-import-failed"
  | "optional-backend-unavailable"
  | "delimited-text-resource-limit"
  | "delimited-text-invalid-limit"
  | "xlsx-resource-limit"
  | "resource-limit"
  | "invalid-snapshot"
  | "invalid-history"
  | "invalid-scope"
  | "capacity"
  | "integrity"
  | "invalid-argument"
  | "aborted"
  | "not-found"
  | "commit-rejected"
  | "unavailable"
  | "blocked"
  | "quota"
  | "unsupported-schema"
  | "transaction"
  | "conflict"
  | "limit"
  | "invalid-limits"
  | "invalid-version"
  | "invalid-id"
  | "invalid-operations"
  | "operation-limit"
  | "payload-limit"
  | "response-id-mismatch"
  | "future-distance-limit"
  | "buffer-count-limit"
  | "buffer-operation-limit"
  | "buffer-byte-limit"
  | "pending-count-limit"
  | "pending-operation-limit"
  | "pending-byte-limit"
  | "late-echo"
  | "remote-operations-rejected"
  | "invalid-batch"
  | "batch-limit"
  | "pending-capacity"
  | "presence-failed"
  | "comment-failed"
  | "sync-failed"
  | "sync-storage-failed"
  | "incomplete-data"
  | "xlsx-invalid-options"
  | "unsafe-hyperlink"
  | "invalid-shortcut"
  | "shortcut-conflict"
  | "invalid-function";

/**
 * Every `SheetwriteErrorCode`, for hosts that list the codes at run time.
 * Sheetwrite itself does not read this array, so a bundle that does not import
 * it does not contain it.
 */
export const SHEETWRITE_ERROR_CODES = [
  "initialization-failed",
  "initialization-required",
  "engine-failed",
  "datasource-request-failed",
  "renderer-fallback",
  "export-failed",
  "xlsx-import-failed",
  "optional-backend-unavailable",
  "delimited-text-resource-limit",
  "delimited-text-invalid-limit",
  "xlsx-resource-limit",
  "resource-limit",
  "invalid-snapshot",
  "invalid-history",
  "invalid-scope",
  "capacity",
  "integrity",
  "invalid-argument",
  "aborted",
  "not-found",
  "commit-rejected",
  "unavailable",
  "blocked",
  "quota",
  "unsupported-schema",
  "transaction",
  "conflict",
  "limit",
  "invalid-limits",
  "invalid-version",
  "invalid-id",
  "invalid-operations",
  "operation-limit",
  "payload-limit",
  "response-id-mismatch",
  "future-distance-limit",
  "buffer-count-limit",
  "buffer-operation-limit",
  "buffer-byte-limit",
  "pending-count-limit",
  "pending-operation-limit",
  "pending-byte-limit",
  "late-echo",
  "remote-operations-rejected",
  "invalid-batch",
  "batch-limit",
  "pending-capacity",
  "presence-failed",
  "comment-failed",
  "sync-failed",
  "sync-storage-failed",
  "incomplete-data",
  "xlsx-invalid-options",
  "unsafe-hyperlink",
  "invalid-shortcut",
  "shortcut-conflict",
  "invalid-function",
] as const satisfies readonly SheetwriteErrorCode[];

/** Stable operation at which a consumer-visible failure can surface. */
export type SheetwriteErrorOperation =
  | "initialize"
  | "create-grid"
  | "engine"
  | "store"
  | "transaction"
  | "render"
  | "datasource-request"
  | "renderer-worker"
  | "xlsx-import"
  | "xlsx-export"
  | "delimited-parse"
  | "delimited-import"
  | "delimited-encode"
  | "delimited-export"
  | "delimited-options"
  | "snapshot-validate"
  | "snapshot-allocate"
  | "persistence"
  | "pending-storage"
  | "history"
  | "synchronize"
  | "presence"
  | "comment"
  | "query"
  | "row-bridge"
  | "resource-diagnostics"
  | "hyperlink-activate"
  | "keyboard-configure"
  | "chart-view"
  | "host-function"
  | "external-link";

/**
 * Every `SheetwriteErrorOperation`, for hosts that list the operations at run
 * time. Sheetwrite itself does not read this array.
 */
export const SHEETWRITE_ERROR_OPERATIONS = [
  "initialize",
  "create-grid",
  "engine",
  "store",
  "transaction",
  "render",
  "datasource-request",
  "renderer-worker",
  "xlsx-import",
  "xlsx-export",
  "delimited-parse",
  "delimited-import",
  "delimited-encode",
  "delimited-export",
  "delimited-options",
  "snapshot-validate",
  "snapshot-allocate",
  "persistence",
  "pending-storage",
  "history",
  "synchronize",
  "presence",
  "comment",
  "query",
  "row-bridge",
  "resource-diagnostics",
  "hyperlink-activate",
  "keyboard-configure",
  "chart-view",
  "host-function",
  "external-link",
] as const satisfies readonly SheetwriteErrorOperation[];

/** JSON-safe values accepted in a public failure context. */
export type SheetwriteErrorContextValue =
  | null
  | string
  | number
  | boolean
  | readonly SheetwriteErrorContextValue[]
  | { readonly [key: string]: SheetwriteErrorContextValue };

/** Stable, serialization-safe diagnostic context. */
export type SheetwriteErrorContext = Readonly<Record<string, SheetwriteErrorContextValue>>;

/** Structural form preserved across realms and JSON serialization. */
export interface SheetwriteErrorEnvelope {
  /** Error class name, such as `"SheetwriteError"` or `"PersistenceError"`. */
  readonly name: string;
  /** Human-readable explanation for logs; branch on `code`, not on this text. */
  readonly message: string;
  /** Stable failure category to branch on, such as `"resource-limit"`. */
  readonly code: SheetwriteErrorCode;
  /** The Sheetwrite operation that failed, such as `"xlsx-import"`. */
  readonly operation: SheetwriteErrorOperation;
  /** JSON-safe details about the failure, such as the limit that was hit. */
  readonly context?: SheetwriteErrorContext;
  /** Whether trying the same call again can succeed; absent when Sheetwrite cannot tell. */
  readonly retryable?: boolean;
}

/** Optional cause, diagnostic context, and boundary-known retryability. */
export interface SheetwriteErrorOptions extends ErrorOptions {
  /**
   * JSON-safe details to attach. A frozen copy is kept, so later changes to the
   * object do not show; an oversized one becomes `{ truncated: true }`.
   */
  context?: SheetwriteErrorContext;
  /** Present only when Sheetwrite can determine retryability from the boundary itself. */
  retryable?: boolean;
}

const MAX_ERROR_CONTEXT_DEPTH = 32;
const MAX_ERROR_CONTEXT_WIDTH = 256;
const MAX_ERROR_CONTEXT_ENTRIES = 1_024;
/**
 * UTF-8 budget for host or file text that goes into one error: the message,
 * and the sum of all strings in its context. An error stays small, whatever
 * data the failed operation held.
 */
const MAX_ERROR_TEXT_BYTES = 8 * 1024;
/** A UTF-16 code unit encodes to at most three UTF-8 bytes. */
const MAX_UTF8_BYTES_PER_UNIT = 3;
const LOW_SURROGATE_MIN = 0xdc00;
const LOW_SURROGATE_MAX = 0xdfff;
const ELLIPSIS = "…";
const ERROR_TEXT_ENCODER = new TextEncoder();
const INVALID_CONTEXT_VALUE = Symbol("invalid-context-value");
/** The context is JSON-safe but passes a depth, width or entry cap. */
const OVERSIZED_CONTEXT = Symbol("oversized-context");
/** Replaces a context that passes a cap, so the error itself can still be built. */
const TRUNCATED_CONTEXT: SheetwriteErrorContext = Object.freeze({ truncated: true });

type MutableContextContainer =
  | SheetwriteErrorContextValue[]
  | Record<string, SheetwriteErrorContextValue>;

interface ContextInspection {
  entries: number;
  /** UTF-8 bytes still free for strings; set only when a snapshot is taken. */
  textBudget?: number;
  readonly active: WeakSet<object>;
  readonly clones?: WeakMap<object, MutableContextContainer>;
  readonly snapshots?: MutableContextContainer[];
}

/**
 * Cut text to at most `max_bytes` UTF-8 bytes. The start and the end stay,
 * because a message names the failure after the data it quotes. No cut splits
 * a code point.
 */
function bounded_error_text(text: string, max_bytes: number = MAX_ERROR_TEXT_BYTES): string {
  if (text.length * MAX_UTF8_BYTES_PER_UNIT <= max_bytes) return text;

  const whole = ERROR_TEXT_ENCODER.encodeInto(text, new Uint8Array(max_bytes));
  if (whole.read === text.length) return text;

  const kept_end_bytes = Math.floor(max_bytes / 2) - ELLIPSIS.length * MAX_UTF8_BYTES_PER_UNIT;
  if (kept_end_bytes <= 0) return ELLIPSIS;
  const head = ERROR_TEXT_ENCODER.encodeInto(text, new Uint8Array(kept_end_bytes));
  // Each tail unit encodes to at most three bytes, so the tail fits in its half.
  let tail_start = text.length - Math.floor(kept_end_bytes / MAX_UTF8_BYTES_PER_UNIT);
  const first = text.charCodeAt(tail_start);
  if (first >= LOW_SURROGATE_MIN && first <= LOW_SURROGATE_MAX) tail_start += 1;
  return `${text.slice(0, head.read)}${ELLIPSIS}${text.slice(tail_start)}`;
}

function is_plain_context_object(value: object): boolean {
  if (Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  if (prototype === null) return true;
  const constructor_descriptor = Object.getOwnPropertyDescriptor(prototype, "constructor");
  return (
    Object.getPrototypeOf(prototype) === null &&
    constructor_descriptor !== undefined &&
    "value" in constructor_descriptor &&
    typeof constructor_descriptor.value === "function" &&
    constructor_descriptor.value.name === "Object"
  );
}

function has_unsafe_to_json(value: object): boolean {
  let current: object | null = value;
  while (current !== null) {
    const descriptor = Object.getOwnPropertyDescriptor(current, "toJSON");
    if (descriptor !== undefined) {
      return !("value" in descriptor) || typeof descriptor.value === "function";
    }
    current = Object.getPrototypeOf(current);
  }
  return false;
}

type ContextFailure = typeof INVALID_CONTEXT_VALUE | typeof OVERSIZED_CONTEXT;

function is_context_failure(value: unknown): value is ContextFailure {
  return value === INVALID_CONTEXT_VALUE || value === OVERSIZED_CONTEXT;
}

/** Keep a context string inside the error's remaining text budget. */
function budgeted_context_text(text: string, inspection: ContextInspection): string {
  if (inspection.textBudget === undefined) return text;

  const kept = bounded_error_text(text, inspection.textBudget);
  inspection.textBudget = Math.max(
    0,
    inspection.textBudget - ERROR_TEXT_ENCODER.encode(kept).byteLength,
  );
  return kept;
}

function inspect_context_value(
  value: unknown,
  depth: number,
  inspection: ContextInspection,
): SheetwriteErrorContextValue | ContextFailure {
  if (typeof value === "string") return budgeted_context_text(value, inspection);
  if (value === null || typeof value === "boolean") return value;
  if (typeof value === "number") {
    return Number.isFinite(value) ? value : INVALID_CONTEXT_VALUE;
  }
  if (typeof value !== "object") return INVALID_CONTEXT_VALUE;
  if (depth > MAX_ERROR_CONTEXT_DEPTH) return OVERSIZED_CONTEXT;

  const source = value;
  const is_array = Array.isArray(source);
  if ((!is_array && !is_plain_context_object(source)) || has_unsafe_to_json(source)) {
    return INVALID_CONTEXT_VALUE;
  }
  if (inspection.active.has(source)) return INVALID_CONTEXT_VALUE;

  let target = inspection.clones?.get(source);
  if (inspection.clones && inspection.snapshots && target === undefined) {
    target = is_array
      ? (Object.setPrototypeOf([], null) as SheetwriteErrorContextValue[])
      : (Object.create(null) as Record<string, SheetwriteErrorContextValue>);
    inspection.clones.set(source, target);
    inspection.snapshots.push(target);
  }

  inspection.active.add(source);
  try {
    if (is_array) {
      if (source.length > MAX_ERROR_CONTEXT_WIDTH) return OVERSIZED_CONTEXT;
      const own_keys = Reflect.ownKeys(source);
      if (own_keys.length !== source.length + 1) return INVALID_CONTEXT_VALUE;
      for (const key of own_keys) {
        if (key === "length") continue;
        if (
          typeof key !== "string" ||
          !Number.isSafeInteger(Number(key)) ||
          Number(key) < 0 ||
          Number(key) >= source.length ||
          String(Number(key)) !== key
        ) {
          return INVALID_CONTEXT_VALUE;
        }
      }
      inspection.entries += source.length;
      if (inspection.entries > MAX_ERROR_CONTEXT_ENTRIES) return OVERSIZED_CONTEXT;

      for (let index = 0; index < source.length; index += 1) {
        const descriptor = Object.getOwnPropertyDescriptor(source, String(index));
        if (descriptor === undefined || !("value" in descriptor)) return INVALID_CONTEXT_VALUE;
        const child = inspect_context_value(descriptor.value, depth + 1, inspection);
        if (is_context_failure(child)) return child;
        if (target) (target as SheetwriteErrorContextValue[])[index] = child;
      }
    } else {
      const keys = Reflect.ownKeys(source);
      if (keys.length > MAX_ERROR_CONTEXT_WIDTH) return OVERSIZED_CONTEXT;
      inspection.entries += keys.length;
      if (inspection.entries > MAX_ERROR_CONTEXT_ENTRIES) return OVERSIZED_CONTEXT;

      for (const key of keys) {
        if (typeof key !== "string") return INVALID_CONTEXT_VALUE;
        const descriptor = Object.getOwnPropertyDescriptor(source, key);
        if (descriptor === undefined || !descriptor.enumerable || !("value" in descriptor)) {
          return INVALID_CONTEXT_VALUE;
        }
        const child = inspect_context_value(descriptor.value, depth + 1, inspection);
        if (is_context_failure(child)) return child;
        if (target) {
          (target as Record<string, SheetwriteErrorContextValue>)[key] = child;
        }
      }
    }
    return target ?? (source as SheetwriteErrorContextValue);
  } finally {
    inspection.active.delete(source);
  }
}

function inspect_sheetwrite_error_context(
  context: unknown,
  snapshot: boolean,
): SheetwriteErrorContext | ContextFailure {
  if (typeof context !== "object" || context === null) return INVALID_CONTEXT_VALUE;

  const snapshots: MutableContextContainer[] | undefined = snapshot ? [] : undefined;
  const inspection: ContextInspection = {
    entries: 0,
    textBudget: snapshot ? MAX_ERROR_TEXT_BYTES : undefined,
    active: new WeakSet<object>(),
    clones: snapshot ? new WeakMap<object, MutableContextContainer>() : undefined,
    snapshots,
  };
  let inspected: SheetwriteErrorContextValue | ContextFailure;
  try {
    if (!is_plain_context_object(context)) return INVALID_CONTEXT_VALUE;
    inspected = inspect_context_value(context, 0, inspection);
  } catch {
    // A throwing getter or proxy trap makes a value unusable as context. The
    // result is a typed failure: the guard reports "not a Sheetwrite error",
    // and the constructor reports a bad context, instead of the host's error.
    return INVALID_CONTEXT_VALUE;
  }
  if (is_context_failure(inspected)) return inspected;
  if (Array.isArray(inspected)) return INVALID_CONTEXT_VALUE;

  if (snapshots) {
    for (let index = snapshots.length - 1; index >= 0; index -= 1) {
      Object.freeze(snapshots[index]);
    }
  }
  return inspected as SheetwriteErrorContext;
}

/**
 * Copy a context into frozen plain data. A context that passes a cap becomes
 * `{ truncated: true }`, so a large failure still builds its error. A context
 * that is not JSON-safe is a bug in the caller.
 */
function snapshot_sheetwrite_error_context(
  context: SheetwriteErrorContext,
): SheetwriteErrorContext {
  const snapshot = inspect_sheetwrite_error_context(context, true);
  if (snapshot === OVERSIZED_CONTEXT) return TRUNCATED_CONTEXT;
  if (snapshot === INVALID_CONTEXT_VALUE) {
    throw new TypeError("SheetwriteError context must be a record of JSON-safe values");
  }
  return snapshot;
}

function is_sheetwrite_error_context(context: unknown): context is SheetwriteErrorContext {
  return !is_context_failure(inspect_sheetwrite_error_context(context, false));
}

/**
 * The error Sheetwrite throws or passes to callbacks.
 *
 * Note: the message is cut to 8 KiB of UTF-8, and so are the context strings
 * together, because both can quote host or file data.
 */
export class SheetwriteError extends Error implements SheetwriteErrorEnvelope {
  /** Error class name; subclasses such as `PersistenceError` set their own. */
  override readonly name: string = "SheetwriteError";
  /** JSON-safe details about the failure, copied and frozen when the error is made. */
  readonly context?: SheetwriteErrorContext;
  /** Whether trying the same call again can succeed; absent when Sheetwrite cannot tell. */
  readonly retryable?: boolean;

  /** Creates an error for `operation` with the stable `code`; a message over 8 KiB of UTF-8 is shortened. */
  constructor(
    /** Stable failure category to branch on, such as `"resource-limit"`. */
    readonly code: SheetwriteErrorCode,
    /** The Sheetwrite operation that failed, such as `"xlsx-import"`. */
    readonly operation: SheetwriteErrorOperation,
    message: string,
    options: SheetwriteErrorOptions = {},
  ) {
    super(
      bounded_error_text(message),
      options.cause === undefined ? undefined : { cause: options.cause },
    );
    Object.defineProperty(this, "context", {
      value:
        options.context === undefined
          ? undefined
          : snapshot_sheetwrite_error_context(options.context),
      enumerable: true,
      writable: false,
      configurable: false,
    });
    this.retryable = options.retryable;
  }

  /** The envelope as a plain object, for `JSON.stringify` or `postMessage`; `name` is always `"SheetwriteError"`. */
  toJSON(): SheetwriteErrorEnvelope {
    return {
      name: "SheetwriteError",
      message: this.message,
      code: this.code,
      operation: this.operation,
      ...(this.context === undefined ? {} : { context: this.context }),
      ...(this.retryable === undefined ? {} : { retryable: this.retryable }),
    };
  }
}

/**
 * Check whether a value is a Sheetwrite error. It matches same-realm errors,
 * cross-realm errors, and serialized failure envelopes by shape: a string
 * `name` and `message`, a non-empty string `code` and `operation`, and a
 * JSON-safe `context` when present. The guard does not check `code` against a
 * list, so a code from a newer Sheetwrite still passes; handle unknown codes
 * in the `default` branch of a `switch`.
 *
 * @param value - Anything caught or received, such as a `catch` binding or a
 *   parsed message from a worker.
 * @returns `true` when `value` has the shape of a Sheetwrite error envelope.
 */
export function isSheetwriteError(value: unknown): value is SheetwriteErrorEnvelope {
  if (value instanceof SheetwriteError) return true;
  if (typeof value !== "object" || value === null) return false;

  const candidate = value as Partial<Record<keyof SheetwriteErrorEnvelope, unknown>>;
  try {
    return (
      typeof candidate.name === "string" &&
      typeof candidate.message === "string" &&
      typeof candidate.code === "string" &&
      candidate.code.length > 0 &&
      typeof candidate.operation === "string" &&
      candidate.operation.length > 0 &&
      (candidate.context === undefined || is_sheetwrite_error_context(candidate.context)) &&
      (candidate.retryable === undefined || typeof candidate.retryable === "boolean")
    );
  } catch {
    // A throwing getter or proxy trap means the value has no readable failure
    // shape. That is the guard's answer, not a failure of the caller.
    return false;
  }
}

/** Internal boundary helper: retain canonical failures and wrap arbitrary causes once. */
export function normalizeSheetwriteError(
  error: unknown,
  code: SheetwriteErrorCode,
  operation: SheetwriteErrorOperation,
  context?: SheetwriteErrorContext,
): SheetwriteError {
  if (isSheetwriteError(error)) {
    if (error instanceof SheetwriteError) return error;
    return new SheetwriteError(error.code, error.operation, error.message, {
      cause: error,
      context: error.context,
      retryable: error.retryable,
    });
  }
  return new SheetwriteError(
    code,
    operation,
    error instanceof Error ? error.message : `Sheetwrite ${operation} failed`,
    { cause: error, context },
  );
}

/** The one failure for a sheet ID that no sheet of the workbook has. */
export function unknownSheetError(sheet: string): SheetwriteError {
  return new SheetwriteError("not-found", "store", `Sheetwrite: unknown sheet ${sheet}`, {
    context: { sheet },
  });
}

/** A datasource page or option that breaks the datasource protocol. */
export function datasourceFailure(message: string): SheetwriteError {
  return new SheetwriteError("datasource-request-failed", "datasource-request", message);
}
