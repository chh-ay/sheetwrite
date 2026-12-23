import { loadEngineFamilies } from "./engine.js";

/** Loads the engine modules that write an XLSX file. */
export function loadXlsxExport(): Promise<void> {
  return loadEngineFamilies(["xlsxExport", "xlsx"]);
}
