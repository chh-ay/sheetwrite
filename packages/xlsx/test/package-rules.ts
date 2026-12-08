/**
 * The rule sets `packageProblems` runs on every package after its structural checks, one per
 * line in name order, so each new rule set is one added line. Each takes the unzipped package
 * and names the part and rule of each problem.
 */

import { cellRecordProblems } from "./cell-rules.js";
import { chartPartProblems } from "./chart-rules.js";
import { columnProblems } from "./column-rules.js";
import { cellMetadataProblems } from "./metadata-rules.js";
import { dataModelProblems } from "./model-rules.js";
import { pivotPartProblems } from "./pivot-rules.js";
import { type Files, tablePartProblems } from "./table-rules.js";

export const PACKAGE_RULES: readonly ((files: Files) => string[])[] = [
  cellMetadataProblems,
  cellRecordProblems,
  chartPartProblems,
  columnProblems,
  dataModelProblems,
  pivotPartProblems,
  tablePartProblems,
];
