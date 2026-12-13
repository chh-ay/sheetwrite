// The Download .xlsx export, loaded on the first press (ui/ExcelDownload.tsx),
// so the XLSX codec and the Power Query codec stay out of the page's first load.
import { installXlsx } from "@docs/lib/addons.js";
import {
  downloadBytes,
  type Grid,
  toXlsxWorkbook,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";

const XLSX_MIME = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

export interface XlsxDownload {
  readonly byteLength: number;
  readonly warnings: readonly XlsxWorkbookWarning[];
}

/**
 * Exports the live workbook, with the reader's edits, through the public XLSX
 * API and downloads it as `filename`, once the reader confirms a save that
 * loses what the opened file held; undefined when the reader cancels. With
 * `powerQuery`, saved queries are written as Power Query parts; without it,
 * only their tables' values.
 */
export async function downloadWorkbookXlsx(
  grid: Pick<Grid, "exportSnapshot" | "confirmXlsxExport">,
  filename: string,
  powerQuery: boolean,
): Promise<XlsxDownload | undefined> {
  const [, codec] = await Promise.all([
    installXlsx(),
    powerQuery
      ? import("@sheetwrite/queries").then(({ loadPowerQueryCodec: load_power_query_codec }) =>
          load_power_query_codec(),
        )
      : undefined,
  ]);
  const warnings: XlsxWorkbookWarning[] = [];
  const bytes = await toXlsxWorkbook(grid, {
    onWarning: (warning) => warnings.push(warning),
    ...(codec === undefined ? {} : { powerQuery: codec }),
  });

  if (!(await grid.confirmXlsxExport(warnings))) return undefined;
  downloadBytes(bytes, filename, XLSX_MIME);
  return { byteLength: bytes.byteLength, warnings };
}
