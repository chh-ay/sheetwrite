// Really wanted: the grid asks Workbook, and the app's own objects are only read once.
import type { Workbook } from "../types/document.js";

/**
 * The workbook whose sheets the store gives getters for what the engine holds. It is the app's own
 * one, except when its sheets refuse getters, as Svelte's `$state` objects do: then a shallow copy.
 */
export function slop_workbook_with_getters(workbook: Workbook): Workbook {
  if (workbook.sheets.every(takes_getters)) return workbook;

  return { ...workbook, sheets: workbook.sheets.map((sheet) => ({ ...sheet })) };
}

const PROBE = Symbol("takes getters");

function takes_getters(sheet: object): boolean {
  try {
    Object.defineProperty(sheet, PROBE, { configurable: true, get: () => true });
  } catch {
    return false;
  }

  return Reflect.deleteProperty(sheet, PROBE);
}
