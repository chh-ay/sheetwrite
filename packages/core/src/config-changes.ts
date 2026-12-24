// What a new `GridConfig` changes, so `setConfig` rebuilds only the chrome that shows it.

import type { GridConfig } from "./types/grid.js";

/** Settings no chrome shows: typing, pointing, pasting, fills and Sort read them when they run. */
const READ_WHEN_USED: readonly (keyof GridConfig)[] = [
  "customLists",
  "autoComplete",
  "generateGetPivotData",
  "paste",
];

/** Settings the toolbar and the ribbon do not show. */
const NOT_IN_TOOLBAR: readonly (keyof GridConfig)[] = [
  ...READ_WHEN_USED,
  "contextMenu",
  "freezeBars",
  "tabs",
];

/**
 * Whether no chrome changes between two configurations, by shallow
 * own-property comparison. Fresh-but-identical flag objects from declarative
 * hosts compare equal. Ribbon settings compare by field so a re-render does
 * not reset the user's layout choice. Arrays, functions, and other nested
 * objects recreated inline compare different (conservatively rebuilding).
 */
export function sameChrome(a: GridConfig | undefined, b: GridConfig | undefined): boolean {
  return same_settings(a, b, READ_WHEN_USED);
}

/** Whether the toolbar or the ribbon built for `a` is the one `b` asks for. */
export function sameToolbar(a: GridConfig | undefined, b: GridConfig | undefined): boolean {
  return same_settings(a, b, NOT_IN_TOOLBAR);
}

function same_settings(
  a: GridConfig | undefined,
  b: GridConfig | undefined,
  ignored: readonly (keyof GridConfig)[],
): boolean {
  if (a === b) return true;
  if (!a || !b) return false;

  const compared = (config: GridConfig) =>
    (Object.keys(config) as Array<keyof GridConfig>).filter((key) => !ignored.includes(key));
  const a_keys = compared(a);
  if (a_keys.length !== compared(b).length) return false;

  return a_keys.every((key) =>
    key === "ribbon" ? same_ribbon(a.ribbon, b.ribbon) : Object.is(a[key], b[key]),
  );
}

function same_ribbon(a: GridConfig["ribbon"], b: GridConfig["ribbon"]): boolean {
  if (typeof a !== "object" || typeof b !== "object") return Object.is(a, b);

  return a.mode === b.mode && a.compactWidth === b.compactWidth;
}
