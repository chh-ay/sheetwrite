// The command sets that add-ons register, page-wide, when they install. The
// ribbon, the toolbar and their KeyTips read the built-in tabs with these
// groups in place (`registryTabs` in ribbon-model.ts). This module imports no
// command, so an add-on that registers its set loads none of the ribbon.

import type { CommandSet } from "./command-spec.js";

const SETS: CommandSet[] = [];

/** Add `set` to every ribbon and toolbar created after this call. */
export function registerCommandSet(set: CommandSet): void {
  SETS.push(set);
}

export function commandSets(): readonly CommandSet[] {
  return SETS;
}
