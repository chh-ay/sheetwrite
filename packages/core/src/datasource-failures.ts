// Data source requests that failed: when the grid asks for their rows again, and
// the error its `datasource-error` listeners get.

import { errorMessage } from "./error-text.js";
import { isSheetwriteError, normalizeSheetwriteError, SheetwriteError } from "./errors.js";
import type { DataSource, DataSourceErrorEvent } from "./types/data.js";

/** Pauses before each new try. Rows that still fail after the last one are given up. */
const RETRY_PAUSES_MS = [1_000, 2_000, 4_000, 8_000, 16_000];

/** Column bands copied into an error's context; a wide request can hold thousands. */
const MAX_ERROR_COLUMN_BANDS = 64;

function is_final(error: unknown): boolean {
  return (
    typeof error === "object" && error !== null && "retryable" in error && error.retryable === false
  );
}

/** Milliseconds until rows that failed `failures` times in a row are asked for again, or `null` for never. */
export function retryPause(
  datasource: DataSource,
  error: unknown,
  failures: number,
): number | null {
  if (datasource.retry === false || is_final(error)) return null;

  return RETRY_PAUSES_MS[failures - 1] ?? null;
}

/** Failed requests by ID. Each one waits for its next try, or has no timer and is given up. */
export class FailedRequests<Request extends { readonly id: number }> {
  private readonly held = new Map<
    number,
    { readonly request: Request; readonly timer: ReturnType<typeof setTimeout> | undefined }
  >();

  constructor(private readonly on_due: (request: Request) => void) {}

  /** Holds `request` and reports it due after `pause` milliseconds; `null` gives it up. */
  add(request: Request, pause: number | null): void {
    const timer = pause === null ? undefined : setTimeout(() => this.on_due(request), pause);
    this.held.set(request.id, { request, timer });
  }

  get(id: number): Request | undefined {
    return this.held.get(id)?.request;
  }

  remove(id: number): void {
    clearTimeout(this.held.get(id)?.timer);
    this.held.delete(id);
  }

  all(): Request[] {
    return Array.from(this.held.values(), ({ request }) => request);
  }

  givenUp(): Request[] {
    const requests: Request[] = [];

    for (const { request, timer } of this.held.values()) {
      if (timer === undefined) requests.push(request);
    }

    return requests;
  }
}

/**
 * What a `datasource-error` listener gets for a failed `request`. The context
 * holds identifiers and numbers only, since column keys are host text.
 */
export function datasourceRequestError(
  request: DataSourceErrorEvent["request"],
  error: unknown,
): SheetwriteError {
  // The controller's own page checks carry this code without the request, so
  // they are wrapped once to add it; host failures with another code keep
  // their identity.
  if (isSheetwriteError(error) && error.code !== "datasource-request-failed") {
    return normalizeSheetwriteError(error, "datasource-request-failed", "datasource-request");
  }

  return new SheetwriteError(
    "datasource-request-failed",
    "datasource-request",
    error instanceof Error
      ? errorMessage("datasource-request-error", `${error.message}`)
      : errorMessage("datasource-request-failed-unknown", "Sheetwrite datasource-request failed"),
    {
      cause: error,
      context: {
        sheet: request.sheet,
        start: request.start,
        end: request.end,
        revision: request.revision,
        columnBandCount: request.columns.length,
        columns: request.columns
          .slice(0, MAX_ERROR_COLUMN_BANDS)
          .map(({ start, end }) => ({ start, end })),
      },
      ...(is_final(error) ? { retryable: false } : {}),
    },
  );
}
