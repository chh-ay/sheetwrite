import type { ActiveRequest } from "./datasource-requests.js";
import { errorMessage } from "./error-text.js";
import { datasourceFailure } from "./errors.js";
import type { DataSourcePage } from "./types/data.js";

/** Throws when `page` isn't an answer to `request`; returns the physical columns it brings. */
export function checkedColumns(
  page: DataSourcePage,
  request: ActiveRequest,
  row_count: number,
  /** Whether the request's sheet is still open with the same columns. */
  is_current: boolean,
): readonly number[] {
  if (!page || !Array.isArray(page.rows) || !Array.isArray(page.columns)) {
    throw datasourceFailure(
      errorMessage(
        "datasource-page-shape-invalid",
        "Datasource page must have rows and columns arrays",
      ),
    );
  }

  if (!Number.isSafeInteger(page.start)) {
    throw datasourceFailure(
      errorMessage("datasource-page-start-invalid", "Datasource page start must be a safe integer"),
    );
  }

  const loaded_end = page.start + page.rows.length;
  if (
    !Number.isSafeInteger(loaded_end) ||
    page.start < request.start ||
    loaded_end > request.end ||
    loaded_end > row_count
  ) {
    throw datasourceFailure(
      errorMessage(
        "datasource-page-rows-exceed-request",
        "Datasource page rows exceed requested coverage",
      ),
    );
  }

  if (!is_current) {
    throw datasourceFailure(
      errorMessage(
        "datasource-schema-changed-while-pending",
        "Datasource schema changed while a page was pending",
      ),
    );
  }

  const response_columns: number[] = [];
  const declared_keys: string[] = [];
  let request_cursor = 0;
  let previous_end = -1;
  for (const band of page.columns) {
    if (
      !band ||
      !Number.isSafeInteger(band.start) ||
      !Number.isSafeInteger(band.end) ||
      band.start < 0 ||
      band.start >= band.end ||
      band.end > request.schema.keys.length ||
      !Array.isArray(band.keys) ||
      band.keys.length !== band.end - band.start ||
      band.start < previous_end
    ) {
      throw datasourceFailure(
        errorMessage(
          "datasource-page-column-bands-malformed",
          "Datasource page contains malformed column bands",
        ),
      );
    }

    while (
      request_cursor < request.bands.length &&
      request.bands[request_cursor]!.end <= band.start
    ) {
      request_cursor += 1;
    }

    const requested_band = request.bands[request_cursor];
    if (!requested_band || band.start < requested_band.start || band.end > requested_band.end) {
      throw datasourceFailure(
        errorMessage(
          "datasource-page-columns-exceed-request",
          "Datasource page column coverage exceeds the request",
        ),
      );
    }

    for (let offset = 0; offset < band.keys.length; offset += 1) {
      const expected = request.schema.keys[band.start + offset]!;
      if (band.keys[offset] !== expected) {
        throw datasourceFailure(
          errorMessage(
            "datasource-page-column-keys-mismatch",
            "Datasource page column keys do not match the current schema",
          ),
        );
      }

      declared_keys.push(expected);
      response_columns.push(band.start + offset);
    }

    previous_end = band.end;
  }

  const declared = new Set(declared_keys);
  for (const row of page.rows) {
    if (row === null || typeof row !== "object" || Array.isArray(row)) {
      throw datasourceFailure(
        errorMessage(
          "datasource-page-row-not-object",
          "Datasource page rows must be keyed objects",
        ),
      );
    }

    const own_keys = Reflect.ownKeys(row);
    if (own_keys.length !== declared_keys.length) {
      throw datasourceFailure(
        errorMessage(
          "datasource-page-row-keys-mismatch",
          "Datasource page row keys do not match declared coverage",
        ),
      );
    }

    for (const key of own_keys) {
      if (typeof key !== "string" || !declared.has(key)) {
        throw datasourceFailure(
          errorMessage(
            "datasource-page-row-key-undeclared",
            "Datasource page row contains an undeclared key",
          ),
        );
      }
    }

    for (const key of declared_keys) {
      if (!Object.hasOwn(row, key)) {
        throw datasourceFailure(
          errorMessage(
            "datasource-page-row-key-missing",
            "Datasource page row is missing a declared key",
          ),
        );
      }
    }
  }

  return response_columns;
}
