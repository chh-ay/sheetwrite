import { getEngine } from "./engine.js";

/** A column name that no spelling rule of table references changes. */
const PLAIN_COLUMN_NAME = /^[\p{L}\p{N}_]+$/u;

/**
 * What stands between the brackets of `Sales[...]` for the column `name`,
 * with the escapes the engine writes: `Cost '# 1` for `Cost # 1`.
 */
export function tableColumnText(name: string): string {
  if (PLAIN_COLUMN_NAME.test(name)) return name;
  return getEngine().renameStructuredReference("=[x]", "", ["x"], [name]).slice(2, -1);
}
