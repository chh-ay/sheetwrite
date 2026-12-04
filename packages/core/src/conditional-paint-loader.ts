import { conditionalDraw } from "./conditional-draw-slot.js";
import { lazyPaintModule } from "./lazy-paint.js";

/**
 * Colour scales, data bars and icon sets: their math, and how a cell draws
 * them, loaded only by documents that hold one (see `lazy-paint.ts`). The
 * drawing goes into `conditionalDraw`, where the render worker has its own
 * copy. Kept apart from conditional-format.ts so the rule model stays free
 * of dynamic imports.
 */
export const conditionalPaint = lazyPaintModule(async () => {
  const [paint, draw] = await Promise.all([
    import("./conditional-paint.js"),
    import("./conditional-draw.js"),
  ]);
  conditionalDraw.current = draw;
  return paint;
});

/**
 * The formulas of cell-value, text, blank, error and date rules, loaded only
 * by documents that hold one. Until it arrives such a rule holds nowhere;
 * its arrival repaints, which sends the rules to the engine again.
 */
export const conditionalFormulas = lazyPaintModule(() => import("./conditional-formulas.js"));
