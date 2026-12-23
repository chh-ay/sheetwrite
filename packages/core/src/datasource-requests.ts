import type { RowBand } from "./datasource-intervals.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DataSourceColumnBand } from "./types/data.js";

type RequestPriority = "visible" | "speculative";

/**
 * Who asked for the rows, which decides when a request for them is obsolete:
 * the view, a formula in the view, `ensureLoaded` (never obsolete), or the
 * prefetch. A prefetch that the view reaches gets `visible` priority and keeps
 * its origin.
 */
type RequestOrigin = "view" | "formula" | "durable" | "prefetch";
export type AbortReason = "obsolete" | "reversal" | "jump" | "reset" | "destroy";

export type ColumnSchema = readonly { readonly key: string }[];

export interface SchemaSnapshot {
  readonly sheet: SheetId;
  readonly keys: readonly string[];
  readonly singletonIndices: Map<number, readonly number[]>;
  allIndices?: readonly number[];
  allBands?: readonly DataSourceColumnBand[];
}

export interface PendingDemand extends RowBand {
  readonly columns: readonly number[];
  readonly origin: RequestOrigin;
  readonly priority: RequestPriority;
  readonly direction: -1 | 0 | 1;
  /** Pages in a row that came back without any of these rows. */
  readonly attempt: number;
  /** Requests in a row that failed for these rows. */
  readonly failures: number;
}

export interface ActiveRequest extends RowBand {
  readonly id: number;
  readonly sheet: SheetId;
  readonly columns: readonly number[];
  readonly bands: readonly DataSourceColumnBand[];
  readonly schema: SchemaSnapshot;
  readonly revision: number;
  /** The cells of own edits that the server may not have had when it was asked. */
  readonly unconfirmed: readonly Range[];
  /** The server's number of a row here, less the number here. */
  readonly serverOffset: number;
  /** How many own row changes `serverOffset` counts with. */
  readonly rowEdits: number;
  /** The server may have had row changes that this grid placed the rows without. */
  readonly isUnsure: boolean;
  readonly controller: AbortController;
  readonly releaseRevision: () => void;
  origin: RequestOrigin;
  priority: RequestPriority;
  direction: -1 | 0 | 1;
  readonly attempt: number;
  readonly failures: number;
  /** Controller clock time the request was sent. */
  readonly startedAt: number;
}
