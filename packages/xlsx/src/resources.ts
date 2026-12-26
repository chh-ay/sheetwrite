import type {
  SnapshotValidationOptions,
  WorkbookSnapshot,
  XlsxResourceLimits,
  XlsxWorkbookOptions,
  XlsxWorkbookWarning,
} from "@sheetwrite/core";
import {
  type BuiltSnapshotCheck,
  checkBuiltWorkbookSnapshot,
  claimStoreBuiltSnapshot,
  DEFAULT_XLSX_RESOURCE_LIMITS,
  errorMessage,
  isSheetwriteError,
  SheetwriteError,
  validatePlainWorkbookSnapshot,
  validateWorkbookSnapshot,
  XlsxResourceError,
  type SnapshotCells,
} from "@sheetwrite/core/codec";

import type { FormulaSpellings } from "./formula.js";

export interface XlsxCodecContext {
  readonly operation: "import" | "export";
  readonly limits: Readonly<XlsxResourceLimits>;
  readonly options: XlsxWorkbookOptions | undefined;
  /** Warnings given to `onWarning` so far; see `MAX_WARNINGS`. */
  warningCount: number;
  /** On export, `ExportFormulas.formulas`. */
  formulas?: FormulaSpellings;
  /** On export, `ExportFormulas.arrayFormulas`. */
  arrayFormulas?: ReadonlySet<string>;
  /** On export, `ExportFormulas.refusedFormulas`. */
  refusedFormulas?: ReadonlyMap<string, string>;
  /** On import, the book name of each `[n]` link index of file formulas. */
  externalBooks?: readonly (string | undefined)[];
  /** On export, the file spelling of a formula that names linked workbooks (`[1]` for `[Budget.xlsx]`). */
  externalFormula?: (formula: string) => string;
  /** On export, a cell formula on the named sheet with its GETPIVOTDATA calls over model pivots in Excel's model names. */
  modelFormula?: (formula: string, sheet: string) => string;
}

/** Warnings one conversion reports, so a hostile file cannot flood the host callback. */
const MAX_WARNINGS = 64;
/** UTF-8 bytes of file or host text that one error message keeps. */
const MAX_ERROR_TEXT_BYTES = 8 * 1024;
const ELLIPSIS = "…";
const ELLIPSIS_BYTES = 3;
/** UTF-8 bytes kept from each end of a cut text. */
const KEPT_END_BYTES = Math.floor((MAX_ERROR_TEXT_BYTES - ELLIPSIS_BYTES) / 2);
/** Most UTF-8 bytes that one UTF-16 code unit encodes to. */
const MAX_UTF8_BYTES_PER_UNIT = 3;
const LOW_SURROGATE_MIN = 0xdc00;
const LOW_SURROGATE_MAX = 0xdfff;
const ERROR_TEXT_ENCODER = new TextEncoder();

const RESOURCE_KEYS = Object.keys(DEFAULT_XLSX_RESOURCE_LIMITS) as (keyof XlsxResourceLimits)[];
const XLSX_OPERATION = { import: "xlsx-import", export: "xlsx-export" } as const;

function positive_limit(
  operation: "import" | "export",
  name: keyof XlsxResourceLimits,
  value: number,
): number {
  const integer_only = name !== "maxCompressionRatio";
  if (
    !Number.isFinite(value) ||
    value <= 0 ||
    (integer_only ? !Number.isSafeInteger(value) : false)
  ) {
    throw new SheetwriteError(
      "xlsx-invalid-options",
      XLSX_OPERATION[operation],
      integer_only
        ? errorMessage(
            "xlsx-resource-limit-not-positive-integer",
            `Sheetwrite: XLSX ${name} must be a positive integer`,
          )
        : errorMessage(
            "xlsx-resource-limit-not-positive",
            `Sheetwrite: XLSX ${name} must be positive`,
          ),
      { context: { format: "xlsx", resource: name } },
    );
  }
  const is_sheet_size = name === "maxRowsPerSheet" || name === "maxColumnsPerSheet";
  if (is_sheet_size && value > DEFAULT_XLSX_RESOURCE_LIMITS[name]) {
    throw new SheetwriteError(
      "xlsx-invalid-options",
      XLSX_OPERATION[operation],
      errorMessage(
        "xlsx-resource-limit-past-excel-sheet",
        `Sheetwrite: XLSX ${name} can be at most ${DEFAULT_XLSX_RESOURCE_LIMITS[name]}, as many as Excel's sheet has`,
      ),
      { context: { format: "xlsx", resource: name } },
    );
  }
  return value;
}

/** Resolve and validate every XLSX resource limit before codec work begins. */
export function createCodecContext(
  operation: "import" | "export",
  options?: XlsxWorkbookOptions,
): XlsxCodecContext {
  const overrides = options?.resourceLimits;
  if (overrides) {
    for (const key of Object.keys(overrides)) {
      if (key === "maxCells") {
        throw new SheetwriteError(
          "xlsx-invalid-options",
          XLSX_OPERATION[operation],
          errorMessage(
            "xlsx-max-cells-misplaced",
            "Sheetwrite: pass maxCells beside resourceLimits, not inside it",
          ),
          { context: { format: "xlsx", resource: key } },
        );
      }

      if (!RESOURCE_KEYS.includes(key as keyof XlsxResourceLimits)) {
        const resource = boundedErrorText(key);
        throw new SheetwriteError(
          "xlsx-invalid-options",
          XLSX_OPERATION[operation],
          errorMessage(
            "xlsx-resource-limit-unknown",
            `Sheetwrite: unknown XLSX resource limit ${resource}`,
          ),
          { context: { format: "xlsx", resource } },
        );
      }
    }
  }
  const limits = { ...DEFAULT_XLSX_RESOURCE_LIMITS };
  for (const key of RESOURCE_KEYS) {
    if (key === "maxCells") continue;
    const value = overrides?.[key];
    if (value !== undefined) limits[key] = positive_limit(operation, key, value);
  }
  if (options?.maxCells !== undefined) {
    limits.maxCells = positive_limit(operation, "maxCells", options.maxCells);
  }
  const context = { operation, limits: Object.freeze(limits), options, warningCount: 0 };
  checkAbort(context);
  return context;
}

/**
 * Cut file or host text that goes into an error to `MAX_ERROR_TEXT_BYTES` UTF-8
 * bytes, so a hostile part name or attribute cannot make an error large. The
 * start and the end stay, because a message names the failure after the data
 * it quotes. No cut splits a code point.
 */
export function boundedErrorText(text: string): string {
  if (text.length * MAX_UTF8_BYTES_PER_UNIT <= MAX_ERROR_TEXT_BYTES) return text;

  const whole = ERROR_TEXT_ENCODER.encodeInto(text, new Uint8Array(MAX_ERROR_TEXT_BYTES));
  if (whole.read === text.length) return text;

  const head = ERROR_TEXT_ENCODER.encodeInto(text, new Uint8Array(KEPT_END_BYTES));
  // Each tail unit encodes to at most three bytes, so the tail fits in its half.
  let tail_start = text.length - Math.floor(KEPT_END_BYTES / MAX_UTF8_BYTES_PER_UNIT);
  const first = text.charCodeAt(tail_start);
  if (first >= LOW_SURROGATE_MIN && first <= LOW_SURROGATE_MAX) tail_start += 1;
  return `${text.slice(0, head.read)}${ELLIPSIS}${text.slice(tail_start)}`;
}

/**
 * Normalize direct optional-package backend failures into the shared core
 * envelope. An abort is not a failure: once `signal` fired, the result is
 * `signal.reason`, unwrapped.
 */
export function xlsxFailure(
  error: unknown,
  operation: "import" | "export",
  backend: string,
  signal: AbortSignal | undefined,
): unknown {
  if (signal?.aborted) return signal.reason;
  if (error instanceof SheetwriteError) return error;
  if (isSheetwriteError(error)) {
    return new SheetwriteError(
      error.code,
      error.operation,
      // A failure from another realm keeps its own message and id.
      error.messageId === undefined
        ? boundedErrorText(error.message)
        : { id: error.messageId, text: boundedErrorText(error.message) },
      {
        cause: error,
        context: error.context,
        retryable: error.retryable,
      },
    );
  }
  return new SheetwriteError(
    operation === "import" ? "xlsx-import-failed" : "export-failed",
    XLSX_OPERATION[operation],
    error instanceof Error
      ? errorMessage("xlsx-relayed-failure", `${boundedErrorText(error.message)}`)
      : errorMessage("xlsx-operation-failed", `Sheetwrite XLSX ${operation} failed`),
    { cause: error, context: { format: "xlsx", backend } },
  );
}

/** Stop at a codec checkpoint once the caller's signal fired, with the signal's reason. */
export function checkAbort(context: XlsxCodecContext): void {
  const signal = context.options?.signal;
  if (signal?.aborted) throw signal.reason;
}

/**
 * True when `error` is the abort of this conversion. A catch that turns damaged
 * content into a warning or a dropped part must rethrow it first, because an
 * abort reason can be any value, also a `TypeError`.
 */
export function isAbort(context: XlsxCodecContext, error: unknown): boolean {
  const signal = context.options?.signal;
  return signal?.aborted === true && error === signal.reason;
}

export function assertResource(
  context: XlsxCodecContext,
  resource: keyof XlsxResourceLimits,
  actual: number,
): void {
  const limit = context.limits[resource];
  if (actual > limit) {
    throw new XlsxResourceError(resource, limit, actual, context.operation);
  }
}

/** What `context` allows, for a snapshot in the engine. */
export function engineSnapshotLimits(
  context: XlsxCodecContext,
): NonNullable<SnapshotValidationOptions["resourceLimits"]> {
  return {
    maxSheets: context.limits.maxSheets,
    maxRowsPerSheet: context.limits.maxRowsPerSheet,
    maxColumnsPerSheet: context.limits.maxColumnsPerSheet,
    maxMetadataEntries: Number.MAX_SAFE_INTEGER,
    maxSerializedBytes: context.limits.maxTotalUncompressedBytes,
  };
}

/** The snapshot options of the codec: its own limits. */
function codec_snapshot_options(context: XlsxCodecContext): SnapshotValidationOptions {
  return { storage: "paged", resourceLimits: engineSnapshotLimits(context) };
}

/** Validate a sparse codec snapshot from outside the codec, such as one passed to export. */
export function validateCodecSnapshot(input: unknown, context: XlsxCodecContext) {
  return validateWorkbookSnapshot(input, codec_snapshot_options(context));
}

/**
 * Validate the snapshot to export. The one core built from a store in this
 * call, which no other code has reached, gets the checks of
 * `validateReadSnapshot`; a snapshot a caller passed gets the full check of
 * data from outside.
 */
export function validateExportSnapshot(snapshot: WorkbookSnapshot, context: XlsxCodecContext) {
  return claimStoreBuiltSnapshot(snapshot)
    ? validatePlainWorkbookSnapshot(snapshot, codec_snapshot_options(context))
    : validateCodecSnapshot(snapshot, context);
}

/**
 * Validate the snapshot the reader assembled in this call from the package's
 * XML, which no other code has reached: the same checks, with direct reads.
 */
export function validateReadSnapshot(snapshot: WorkbookSnapshot, context: XlsxCodecContext) {
  return validatePlainWorkbookSnapshot(snapshot, codec_snapshot_options(context));
}

/**
 * `validateReadSnapshot` for the file the grid's File > Open reads: the
 * accepted snapshot comes back as core's check of it, which the store that
 * loads it takes in place of its own validation. Core calls this as the
 * read's last step and admits the check in the same synchronous run. The
 * snapshot is never written as text here, so its size as text has no limit.
 */
export function checkReadSnapshot(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  cells?: SnapshotCells,
): BuiltSnapshotCheck {
  const options = codec_snapshot_options(context);
  const limits = { ...options.resourceLimits, maxSerializedBytes: Number.MAX_SAFE_INTEGER };
  return checkBuiltWorkbookSnapshot(snapshot, { ...options, resourceLimits: limits }, cells);
}

/**
 * Warn about each part of `snapshot` that its validation corrected or left out,
 * so that nothing goes missing silently.
 */
export function warnRepairs(
  repairs: readonly { readonly path: string; readonly message: string }[] | undefined,
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): void {
  for (const { path, message } of repairs ?? []) {
    const index = /^sheets\[(\d+)\]/.exec(path)?.[1];
    const sheet = index === undefined ? undefined : snapshot.sheets[Number(index)];
    emitWarning(context, {
      code: "unsupported-feature",
      message,
      ...(sheet ? { sheet: sheet.name } : {}),
    });
  }
}

/** Reports that protection is lost. It isn't counted, so that no other warning can crowd it out. */
export function emitLockWarning(context: XlsxCodecContext, warning: XlsxWorkbookWarning): void {
  context.options?.onWarning?.(warning);
}

/** Report a fidelity warning. Warnings after the first `MAX_WARNINGS` are not reported. */
export function emitWarning(context: XlsxCodecContext, warning: XlsxWorkbookWarning): void {
  if (context.warningCount >= MAX_WARNINGS) return;
  context.warningCount += 1;
  context.options?.onWarning?.(warning);
}
