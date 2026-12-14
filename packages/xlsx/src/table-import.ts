import type { CellScalar, ColumnarData, XlsxTableImportBackend } from "@sheetwrite/core";

import { readWorkbook } from "./reader.js";
import { assertResource, createCodecContext, xlsxFailure } from "./resources.js";

function header_keys(header: readonly CellScalar[]): string[] {
  const keys = new Array<string>(header.length);
  const seen = new Set<string>();
  for (let column = 0; column < header.length; column++) {
    const raw = header[column];
    let key = raw === null || raw === undefined ? "" : String(raw);
    if (key === "") key = `column${column + 1}`;
    while (seen.has(key)) key = `${key}_${column + 1}`;
    seen.add(key);
    keys[column] = key;
  }
  return keys;
}

/** The default backend that imports the first sheet as a table, within the size limits. */
export const sheetwriteTableImportBackend: XlsxTableImportBackend = {
  name: "sheetwrite-ooxml-table",
  async fromXlsxTable(data, options): Promise<ColumnarData> {
    try {
      const context = createCodecContext("import", options);
      const snapshot = await readWorkbook(data, context, { preserveOpaqueParts: false });
      const sheet = snapshot.sheets[0];
      const columns: Record<string, CellScalar[]> = Object.create(null);
      if (!sheet) return { rowCount: 0, columns };
      const values = new Map<number, CellScalar>();
      for (const block of sheet.cells) {
        for (const cell of block.cells) {
          const row = block.startRow + cell.rowOffset;
          const col = block.startCol + cell.colOffset;
          const value =
            cell.value.kind === "literal"
              ? cell.value.value
              : cell.value.kind === "formula"
                ? cell.value.src
                : cell.value.kind === "error"
                  ? cell.value.error
                  : null;
          values.set(row * sheet.columns.length + col, value);
        }
      }
      const header = sheet.columns.map((_column, col) => values.get(col) ?? null);
      const keys = header_keys(header);
      const row_count = Math.max(0, sheet.rowCount - 1);
      assertResource(context, "maxCells", row_count * keys.length);
      for (const [col, key] of keys.entries()) {
        const output = new Array<CellScalar>(row_count).fill(null);
        columns[key] = output;
        for (let row = 0; row < row_count; row++) {
          output[row] = values.get((row + 1) * sheet.columns.length + col) ?? null;
        }
      }
      return { rowCount: row_count, columns };
    } catch (error) {
      throw xlsxFailure(error, "import", "sheetwrite-ooxml-table", options?.signal);
    }
  },
};
