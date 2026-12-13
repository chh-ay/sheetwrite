/**
 * Writes excel-checks-0.8.0.xlsx: the open Excel checks in one workbook, one
 * sheet per check (see scripts/excel-checks/workbook.ts), and beside it, under
 * inputs/, the Sheetwrite exports that some checks open (see
 * scripts/excel-checks/inputs.ts). Prints the exports' warnings.
 *
 *   bun run build && bun scripts/excel-checks-workbook.ts [output.xlsx]
 *
 * scripts/excel-checks-read.ts reads the copy Excel saved back.
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

import { exportedInputs, INPUTS_DIRECTORY } from "./excel-checks/inputs.js";
import { excelChecksWorkbook, loadSheetwrite, WORKBOOK_NAME } from "./excel-checks/workbook.js";

const SECONDS_PER_MINUTE = 60;

const output = process.argv[2] ?? WORKBOOK_NAME;
const sheetwrite = await loadSheetwrite();
const workbook = await excelChecksWorkbook(sheetwrite);
writeFileSync(output, workbook.bytes);
const seconds = workbook.checks.reduce((total, check) => total + check.seconds, 0);
process.stdout.write(
  `Wrote ${output}: ${workbook.checks.length} checks, about ${Math.ceil(seconds / SECONDS_PER_MINUTE)} minutes of steps.\n`,
);
for (const warning of workbook.warnings) process.stdout.write(`Export warning: ${warning}\n`);

const inputs = join(dirname(output), INPUTS_DIRECTORY);
mkdirSync(inputs, { recursive: true });
for (const input of await exportedInputs(sheetwrite)) {
  writeFileSync(join(inputs, input.file), input.bytes);
  process.stdout.write(`Wrote ${join(inputs, input.file)}.\n`);
  for (const warning of input.warnings) {
    process.stdout.write(`Export warning (${input.file}): ${warning}\n`);
  }
}
