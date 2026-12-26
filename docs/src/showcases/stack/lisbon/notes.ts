import type { CellValue, WorkbookSnapshot, XlsxWorkbookWarning } from "@sheetwrite/core";

/** The reader and the writer give at most so many warnings. */
const MOST_WARNINGS = 64;
const KILOBYTE = 1024;

/** Parts that stay in the file as they are, and that the grid doesn't show. */
const KEPT_PARTS: readonly (readonly [RegExp, string])[] = [
  [/^xl\/charts\/chart/, "charts"],
  [/^xl\/drawings\/drawing/, "drawings"],
  [/^xl\/pivotTables\//, "pivot tables"],
  [/^xl\/(slicers|timelines)\//, "slicers"],
  [/^xl\/vbaProject/, "macros"],
];

const count = (number: number, one: string, many = `${one}s`) =>
  `${number.toLocaleString("en-US")} ${number === 1 ? one : many}`;

/** The cells with something in them, by their sheet and place. */
function filled(snapshot: WorkbookSnapshot): Map<string, CellValue> {
  const cells = new Map<string, CellValue>();
  for (const { name, cells: blocks } of snapshot.sheets) {
    for (const { startRow, startCol, cells: stored } of blocks) {
      for (const { rowOffset, colOffset, value } of stored) {
        if (value.kind === "literal" && value.value === null) continue;
        cells.set(`${startRow + rowOffset} ${startCol + colOffset} ${name}`, value);
      }
    }
  }
  return cells;
}

/** What the reader or the writer says about anything that isn't as it was, in its own words. */
function reported(who: "reader" | "writer", warnings: readonly XlsxWorkbookWarning[]): string {
  const [first, ...others] = new Set(warnings.map(({ message }) => message));
  if (first === undefined) return "";
  const at_least = warnings.length < MOST_WARNINGS ? "" : "at least ";
  const more = others.length === 0 ? "" : ` (and ${at_least}${others.length} more)`;
  return ` The ${who} reports: ${first}${more}.`;
}

/** What came out of the file, as the reader reports it. */
export function openedNote(
  snapshot: WorkbookSnapshot,
  warnings: readonly XlsxWorkbookWarning[],
): string {
  const cells = [...filled(snapshot).values()];
  const formulas = cells.filter(({ kind }) => kind === "formula").length;
  const sheets = count(snapshot.sheets.length, "sheet");
  const names = (snapshot.workbook.xlsxSource?.parts ?? []).map(({ name }) => name);
  const hidden = KEPT_PARTS.filter(([part]) => names.some((name) => part.test(name)));
  const kept =
    hidden.length === 0
      ? ""
      : ` In the file, but not shown: ${hidden.map(([, words]) => words).join(", ")}.`;
  const changed = reported("reader", warnings) || " The reader reports nothing lost.";
  return `Opened: ${sheets}, ${count(cells.length, "cell")}, ${count(formulas, "formula")}.${kept}${changed}`;
}

/** Compares what was written with what is read from it again. */
export function savedNote(
  written: WorkbookSnapshot,
  read: WorkbookSnapshot,
  file: { readonly bytes: number; readonly warnings: readonly XlsxWorkbookWarning[] },
): string {
  const before = filled(written);
  const after = filled(read);
  const same = [...before].filter(([place, value]) => is_same(value, after.get(place))).length;
  const size = Math.max(1, Math.round(file.bytes / KILOBYTE)).toLocaleString("en-US");
  const all = count(before.size, "cell");
  return `${size} KB written and read again: ${same.toLocaleString("en-US")} of ${all} came back the same.${reported("writer", file.warnings)}`;
}

function is_same(before: CellValue, after: CellValue | undefined): boolean {
  if (before.kind === "formula") return after?.kind === "formula" && after.src === before.src;
  if (before.kind === "literal") {
    return after?.kind === "literal" && Object.is(after.value, before.value);
  }
  return JSON.stringify(before) === JSON.stringify(after);
}

export function refusedNote(name: string, code: string): string {
  return code === "xlsx-resource-limit"
    ? `${name} goes past the reader's limits. Nothing has changed.`
    : `${name} isn't an .xlsx file that can be read. Nothing has changed.`;
}
