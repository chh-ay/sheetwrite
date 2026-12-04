// Verifies published entrypoints resolve under real Node ESM semantics.
// Extensionless relative specifiers in dist/ would make every import below
// throw ERR_MODULE_NOT_FOUND when run with `node` (not Bun).
import * as Charts from "../packages/charts/dist/index.js";
import { createGridController } from "../packages/core/dist/bundled/adapter.js";
import { createGrid, initSheetwrite } from "../packages/core/dist/bundled/index.js";
import * as FormulaAssist from "../packages/formula-assist/dist/index.js";
import * as Xlsx from "../packages/xlsx/dist/index.js";

console.log(
  typeof createGrid,
  typeof initSheetwrite,
  typeof createGridController,
  typeof Xlsx.xlsxAddon,
  typeof Charts.createChartViewCache,
  typeof Charts.chartsAddon,
  typeof FormulaAssist.formulaAssistAddon,
);
