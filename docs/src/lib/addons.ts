import { initSheetwrite } from "@sheetwrite/core";

/**
 * Load `@sheetwrite/xlsx` on first use and install its add-on. The import is
 * dynamic because the page shows that XLSX code stays out of the first chunk.
 */
export async function installXlsx(): Promise<void> {
  const { xlsxAddon: xlsx_addon } = await import("@sheetwrite/xlsx");

  await initSheetwrite({ addons: [xlsx_addon()] });
}
