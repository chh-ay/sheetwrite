// Where the command chrome's height comes from before the chrome itself: the
// grid and the shell hold its place while the lazily loaded ribbon or toolbar
// arrives, so the page never shifts when it mounts. The heights live only in
// ribbon.css, as sums of the chrome's control height; the stand-in carries the
// chrome's classes and takes them from there.

import { SheetwriteError } from "../errors.js";
import type { GridConfig, RibbonConfig, RibbonMode } from "../types/grid.js";

/** Automatic layout switches below this width in CSS pixels. */
const RIBBON_COMPACT_WIDTH = 768;

/**
 * Whether a ribbon `width` CSS pixels wide is compact in `mode`. The ribbon
 * decides its layout with it, and owners reserve its height with it before
 * the chunk loads, so the first frame already has the final height.
 */
export function ribbonIsCompact(
  width: number,
  mode: RibbonMode = "full",
  compactWidth = RIBBON_COMPACT_WIDTH,
): boolean {
  return mode === "compact" || (mode === "auto" && width < compactWidth);
}

/**
 * An empty element with the classes of the chrome that will mount: the
 * ribbon with `config` (in the layout it takes at `width` CSS pixels), or the
 * toolbar when `config` is null. ribbon.css gives it the chrome's height and
 * look, so the owner places it where the chrome goes and swaps it out once
 * the chunk arrives.
 */
export function chromePlaceholder(config: RibbonConfig | null, width: number): HTMLDivElement {
  const placeholder = document.createElement("div");
  placeholder.className =
    config === null
      ? "sheetwrite-scope sheetwrite-command-toolbar"
      : "sheetwrite-scope sheetwrite-ribbon";
  placeholder.dataset.size = "sm";
  if (config !== null) {
    const compact = ribbonIsCompact(width, config.mode, config.compactWidth);
    placeholder.dataset.mode = compact ? "compact" : "full";
  }
  placeholder.setAttribute("aria-hidden", "true");
  return placeholder;
}

/**
 * Reject a breakpoint that would make automatic layout unpredictable. Owners
 * call this before the lazy ribbon chunk loads, so bad input fails at the call.
 */
export function assertRibbonConfig(config: GridConfig["ribbon"]): void {
  if (typeof config !== "object" || config.compactWidth === undefined) return;
  if (Number.isFinite(config.compactWidth) && config.compactWidth > 0) return;

  throw new SheetwriteError(
    "invalid-argument",
    "create-grid",
    "Ribbon compactWidth must be a positive finite number",
  );
}
