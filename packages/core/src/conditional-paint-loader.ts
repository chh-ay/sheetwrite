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
  const paint = await import("./conditional-paint.js");
  conditionalDraw.current = paint.conditionalDrawing;
  return paint;
});
