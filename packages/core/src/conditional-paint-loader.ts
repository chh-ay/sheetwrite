import { lazyPaintModule } from "./lazy-paint.js";

/**
 * Colour scales, data bars and icon sets: their math and their painter,
 * loaded only by documents that hold one (see `lazy-paint.ts`). Kept apart
 * from conditional-format.ts so the render worker loads it without the rule
 * model.
 */
export const conditionalPaint = lazyPaintModule(() => import("./conditional-paint.js"));

/**
 * The formulas of cell-value, text, blank, error and date rules, loaded only
 * by documents that hold one. Until it arrives such a rule holds nowhere;
 * its arrival repaints, which sends the rules to the engine again.
 */
export const conditionalFormulas = lazyPaintModule(() => import("./conditional-formulas.js"));
