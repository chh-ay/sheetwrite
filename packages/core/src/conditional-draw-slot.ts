import type * as ConditionalDraw from "./conditional-draw.js";

/**
 * How a cell draws data bars and icons, once this thread has it. The render
 * worker bundles it, since a worker built as one file cannot load a chunk;
 * the main thread loads it with `conditionalPaint`, before any window style
 * carries a bar or an icon. Painters read it, never import it.
 */
export const conditionalDraw: { current?: typeof ConditionalDraw } = {};
