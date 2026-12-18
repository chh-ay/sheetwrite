// Runs the suite with sheet data read by the experimental reader module:
// bun test --preload ./packages/xlsx/test/module-reader-preload.ts packages/xlsx/test
import { useModuleReaderByDefault } from "../src/resources.js";

useModuleReaderByDefault(true);
