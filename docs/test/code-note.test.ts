import { expect, it } from "bun:test";

import { codeNote } from "../src/lib/code-note.js";

it.each([
  ["ProtectedRange.ranges: readonly Range[]", "Range[]", "required"],
  ["ProtectedRange.label?: string | undefined", "string", "optional"],
  ["Range.start: { row: number; col: number; }", "{row, col}", "required"],
  ['Column.type: "number" | "text" | "general" | "date"', "one of 4 values", "required"],
  [
    "GridEventHandlers.onChange?: ((event: ChangeEvent) => void) | undefined",
    "function",
    "optional",
  ],
  ["Workbook.names?: Record<string, { ref: string; }>", "Record", "optional"],
])("a key says its type and whether it must be there: %s", (signature, type, need) => {
  expect(codeNote(signature, true)).toEqual({ type, need });
});

it.each([
  [
    "Grid.setProtectedRange(range: ProtectedRange): ApplyTransactionResult",
    "→ ApplyTransactionResult",
  ],
  ["function createGrid(host: HTMLElement, options: { data?: Data; }): Promise<Grid>", "→ Promise"],
  [
    "Grid.on<E extends keyof GridEvents>(event: E, run: (e: GridEvents[E]) => void): () => void",
    "→ function",
  ],
  ["const workbook: Workbook", "Workbook"],
  ["let source: Workbook | Store | undefined", "Workbook | Store"],
  ["interface GridOptions { data?: Data }", "interface"],
])("a name that is no key says its type or its result: %s", (signature, type) => {
  expect(codeNote(signature, false)).toEqual({ type });
});

it("a member that is read is neither required nor optional, and a default replaces both", () => {
  expect(codeNote("MutationIssue.kind: IssueKind", false)).toEqual({ type: "IssueKind" });
  expect(codeNote("NoticeOptions.kind?: NoticeKind", true, '"info"')).toEqual({
    type: "NoticeKind",
    need: 'default "info"',
  });
});
