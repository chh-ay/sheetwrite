// Runs the suite with sheet data read by the experimental reader module, once it is built:
//   bun scripts/wasm-pack.ts build crates/xlsx-wasm --target web --out-dir ../../packages/xlsx/test/module-reader/pkg
//   bun test --preload ./packages/xlsx/test/module-reader/preload.ts packages/xlsx/test
import { useSheetDataReader } from "../../src/resources.js";
import { ingestModuleWorksheetRows, readModuleSharedStrings } from "./reader-module.js";

useSheetDataReader({
  readSharedStrings: readModuleSharedStrings,
  ingestWorksheetRows: ingestModuleWorksheetRows,
});
