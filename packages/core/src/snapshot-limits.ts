import { unknownLimit } from "./limit-names.js";
import { nonNegativeInteger } from "./validation-schema.js";

/** Allocation mode used when enforcing snapshot construction capacity. */
export type SnapshotStorageMode = "dense" | "paged";

/**
 * Resource ceilings applied before snapshot normalization or store allocation.
 * Opening a saved document applies those on its size only when an app sets them.
 */
export interface SnapshotResourceLimits {
  /** Workbook sheets; defaults to 256. */
  maxSheets: number;
  /** Rows in any sheet; 1,048,576 by default and at most, as in Excel. */
  maxRowsPerSheet: number;
  /** Columns in any sheet; 16,384 by default and at most, as in Excel. */
  maxColumnsPerSheet: number;
  /** Aggregate workbook/sheet metadata array entries; defaults to 1,000,000. */
  maxMetadataEntries: number;
  /** UTF-8 JSON bytes inspected while validating a snapshot; defaults to 512 MiB. */
  maxSerializedBytes: number;
  /**
   * Cells of the whole workbook that have content or a format of their own;
   * 25,000,000 by default, and at most for edits. Empty cells don't count,
   * however large the sheets are. Sheets with a data source don't count either.
   */
  maxFilledCells: number;
}

/** The engine numbers a sheet's cells with 32 bits. */
const PLACES_MAX = 0xffff_ffff;

/** The most rows of a sheet with this many columns: with all Excel's columns, fewer than Excel's. */
export function rowsThatFit(
  columns: number,
  limits: Pick<SnapshotResourceLimits, "maxRowsPerSheet">,
): number {
  return Math.min(limits.maxRowsPerSheet, Math.floor(PLACES_MAX / Math.max(columns, 1)));
}

/** The most columns of a sheet with this many rows, as {@link rowsThatFit}. */
export function columnsThatFit(rows: number): number {
  return Math.floor(PLACES_MAX / Math.max(rows, 1));
}

/** Conservative defaults that allow a sheet as tall as Excel's. */
export const DEFAULT_SNAPSHOT_RESOURCE_LIMITS: Readonly<SnapshotResourceLimits> = Object.freeze({
  // Bound sheet-indexed schema and store allocations.
  maxSheets: 256,
  // Excel's worksheet height, shared with XLSX.
  maxRowsPerSheet: 1_048_576,
  // Match the XLSX worksheet-width boundary.
  maxColumnsPerSheet: 16_384,
  // Bound aggregate names, ranges, cells, and sheet metadata inspection.
  maxMetadataEntries: 1_000_000,
  // Bound synchronous JSON-safety traversal without constructing a JSON string. Chrome's and
  // Node's longest string has this many characters, enough for about 7,000,000 numbers.
  maxSerializedBytes: 512 * 1024 * 1024,
  // At 13 bytes each, full sheets take about 325 MB.
  maxFilledCells: 25_000_000,
});

/**
 * The limits for opening a document that exists: only those in `overrides`,
 * which an app sets to protect itself. Refusing a document for a default one
 * would lose it, because several people can edit it past every limit that
 * holds for each of them alone.
 */
export function openingLimits(
  overrides: Partial<SnapshotResourceLimits> = {},
): Partial<SnapshotResourceLimits> {
  const none = Number.MAX_SAFE_INTEGER;
  return {
    ...overrides,
    maxSheets: overrides.maxSheets ?? none,
    maxMetadataEntries: overrides.maxMetadataEntries ?? none,
    maxSerializedBytes: overrides.maxSerializedBytes ?? none,
    maxFilledCells: overrides.maxFilledCells ?? none,
  };
}

/** The most filled cells that edits may reach in a workbook opened with `limits`. */
export function filledCellsMax(limits: Pick<SnapshotResourceLimits, "maxFilledCells">): number {
  return Math.min(limits.maxFilledCells, DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxFilledCells);
}

/** Validation and allocation policy for an untrusted workbook snapshot. */
export interface SnapshotValidationOptions {
  /** Allocation model used for capacity checks; defaults to `dense`. */
  storage?: SnapshotStorageMode;
  /**
   * Overrides for the snapshot size limits. They are non-negative safe integers
   * merged over `DEFAULT_SNAPSHOT_RESOURCE_LIMITS`. More rows or columns than
   * Excel's sheet has are refused.
   */
  resourceLimits?: Partial<SnapshotResourceLimits>;
}

export interface ResolvedSnapshotValidationOptions {
  readonly storage: SnapshotStorageMode;
  readonly limits: Readonly<SnapshotResourceLimits>;
}

const SNAPSHOT_RESOURCE_KEYS = Object.keys(
  DEFAULT_SNAPSHOT_RESOURCE_LIMITS,
) as (keyof SnapshotResourceLimits)[];

/** An option that is refused, as a validation error of the options. */
interface RefusedOption {
  readonly path: string;
  readonly code: "invalid-value";
  readonly message: string;
}

/** What `options` ask for, or why they are refused. */
export function resolveSnapshotOptions(
  options: SnapshotValidationOptions,
): ResolvedSnapshotValidationOptions | RefusedOption {
  const storage = options.storage ?? "dense";
  if (storage !== "dense" && storage !== "paged") {
    return {
      path: "options.storage",
      code: "invalid-value",
      message: "Snapshot storage must be dense or paged",
    };
  }
  // The defaults are within the engine's ceilings already.
  if (options.resourceLimits === undefined)
    return { storage, limits: DEFAULT_SNAPSHOT_RESOURCE_LIMITS };
  const unknown = unknownLimit(options.resourceLimits, SNAPSHOT_RESOURCE_KEYS);
  if (unknown !== undefined) {
    return {
      path: `options.resourceLimits.${unknown.name}`,
      code: "invalid-value",
      message: `${unknown.name} does not exist. ${unknown.hint}`,
    };
  }
  const overrides: Partial<SnapshotResourceLimits> = {};
  for (const resource of SNAPSHOT_RESOURCE_KEYS) {
    const override = options.resourceLimits[resource];
    if (override === undefined) continue;
    if (!nonNegativeInteger(override)) {
      return {
        path: `options.resourceLimits.${resource}`,
        code: "invalid-value",
        message: `${resource} must be a non-negative safe integer`,
      };
    }
    const excel_size =
      resource === "maxRowsPerSheet" || resource === "maxColumnsPerSheet"
        ? DEFAULT_SNAPSHOT_RESOURCE_LIMITS[resource]
        : Infinity;
    if (override > excel_size) {
      return {
        path: `options.resourceLimits.${resource}`,
        code: "invalid-value",
        message: `${resource} can be at most ${excel_size}, as many as Excel's sheet has`,
      };
    }
    overrides[resource] = override;
  }
  return { storage, limits: resolve_snapshot_resource_limits(overrides) };
}

/**
 * `DEFAULT_SNAPSHOT_RESOURCE_LIMITS` with validated `overrides` over it.
 * `assertWorkbookAllocationLimits` returns them to the store.
 */
function resolve_snapshot_resource_limits(
  overrides: Partial<SnapshotResourceLimits> = {},
): SnapshotResourceLimits {
  const limits: SnapshotResourceLimits = { ...DEFAULT_SNAPSHOT_RESOURCE_LIMITS };
  for (const resource of SNAPSHOT_RESOURCE_KEYS) {
    const override = overrides[resource];
    if (override !== undefined) limits[resource] = override;
  }
  return limits;
}
