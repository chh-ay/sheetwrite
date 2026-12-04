import { errorMessage } from "./error-text.js";
import { datasourceFailure } from "./errors.js";
import type { DataSource, DataSourcePage, DataSourceRequest, RowData } from "./types/data.js";

/** Row-only page shape accepted by the full-width compatibility adapter. */
export interface LegacyRowPage {
  /** Zero-based index of the first row in the page. */
  readonly start: number;
  /** The rows, each with a value for every column. */
  readonly rows: readonly RowData[];
}

/** Loads one row-only page for the full-width compatibility adapter. */
export type LegacyRowLoader = (
  request: DataSourceRequest,
) => Promise<LegacyRowPage> | LegacyRowPage;

/** Adapts a row loader to protocol 2; full-width loading is horizontally non-scalable. */
export function legacyFullWidthDataSource(loadRows: LegacyRowLoader): DataSource {
  return {
    capabilities: { protocol: 2, columns: "full-width" },
    getRows(request) {
      const pending = loadRows(request);
      return Promise.resolve(pending).then((page): DataSourcePage => {
        if (!page || !Number.isSafeInteger(page.start) || !Array.isArray(page.rows)) {
          throw datasourceFailure(
            errorMessage(
              "legacy-datasource-page-invalid",
              "Legacy datasource page must contain a safe start and rows array",
            ),
          );
        }
        const declared_keys = request.columns.flatMap((band) => [...band.keys]);
        const declared = new Set(declared_keys);
        const rows = page.rows.map((row) => {
          if (row === null || typeof row !== "object" || Array.isArray(row)) {
            throw datasourceFailure(
              errorMessage(
                "legacy-datasource-row-not-object",
                "Legacy datasource rows must be keyed objects",
              ),
            );
          }
          for (const key of Reflect.ownKeys(row)) {
            if (typeof key !== "string" || !declared.has(key)) {
              throw datasourceFailure(
                errorMessage(
                  "legacy-datasource-row-key-undeclared",
                  "Legacy datasource row contains an undeclared key",
                ),
              );
            }
          }
          const normalized: RowData = Object.create(null) as RowData;
          for (const key of declared_keys) {
            normalized[key] = Object.hasOwn(row, key) ? row[key]! : null;
          }
          return normalized;
        });
        return {
          protocol: 2,
          start: page.start,
          columns: request.columns,
          rows,
        };
      });
    },
  };
}
