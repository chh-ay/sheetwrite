import { lazyModule } from "./lazy-module.js";

/**
 * The date picker's code (`date-picker.ts`), which loads on the first edit
 * that shows it, or with the other grid UI at idle (`lazy-ui.ts`). It is a
 * module of its own so the editor reaches it without reaching the other
 * lazy editors, which import the editor's types.
 */
export const datePickerModule = lazyModule(() => import("./date-picker.js"));
