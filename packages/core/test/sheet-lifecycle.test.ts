import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import { conditionalFormulas, conditionalPaint } from "../src/conditional-paint-loader.js";
import { GridImpl, initSheetwrite } from "../src/grid.js";
import { createGridFromSnapshot } from "../src/persistence.js";
import { rebaseDocumentOperations } from "../src/rebase.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp, SheetLifecycleResult, Workbook } from "../src/types.js";
import { mountHost } from "./fixtures.js";

const column = { key: "value", header: "Value", width: 100 };

function workbook(
  sheets: Array<{
    id: string;
    name: string;
    visibility?: "visible" | "hidden" | "veryHidden";
  }>,
  active_sheet = sheets[0]!.id,
): Workbook {
  return {
    activeSheet: active_sheet,
    sheets: sheets.map((sheet) => ({ ...sheet, rowCount: 2, columns: [{ ...column }] })),
  };
}

function lifecycle_code(result: SheetLifecycleResult): string | undefined {
  if (result.status !== "rejected") return undefined;
  return result.issues.find((issue) => issue.kind === "sheet-lifecycle")?.code;
}

let restore_canvas: () => void;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_canvas = installCanvasTestStubs();
});

afterEach(() => {
  restore_canvas();
  document.body.replaceChildren();
});

describe("Grid worksheet lifecycle", () => {
  it("restores deleted-sheet formulas, spills, cross-sheet sources and styles with one undo", () => {
    const model = workbook([
      { id: "one", name: "One" },
      { id: "two", name: "Two" },
    ]);
    for (const sheet of model.sheets) {
      sheet.rowCount = 4;
      sheet.columns.push({ key: "second", header: "Second", width: 100 });
    }

    const grid = new GridImpl(mountHost(), { workbook: model });
    const anchor = { sheet: "one", row: 0, col: 0 };
    const outgoing = { sheet: "one", row: 3, col: 1 };
    const target = { sheet: "two", row: 0, col: 0 };
    const external_formula = { ...target, col: 1 };
    const incoming = { ...target, row: 1, col: 1 };
    grid.applyTransaction({
      patches: [
        { op: "set", addr: target, value: { kind: "literal", value: 10 } },
        {
          op: "set",
          addr: anchor,
          value: { kind: "formula", src: "=SEQUENCE(3)" },
          style: { font: { bold: true } },
        },
        {
          op: "setRangeStyle",
          range: { sheet: "one", start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
          style: { font: { italic: true } },
        },
        {
          op: "set",
          addr: outgoing,
          value: { kind: "formula", src: "=Two!A1" },
          style: { font: { italic: true } },
        },
        { op: "set", addr: external_formula, value: { kind: "formula", src: "='One'!A2+1" } },
        {
          op: "set",
          addr: incoming,
          value: { kind: "formula", src: "=One!A3" },
          style: { font: { underline: "single" } },
        },
      ],
    });
    // The document's sheets: which cell is active on each is the grid's view state.
    const document_sheets = () => grid.store.exportSnapshot?.().sheets;
    const before = document_sheets();

    expect(grid.removeSheet("one").status).toBe("applied");
    grid.actions.undo();
    expect(document_sheets()).toEqual(before);
    expect(grid.store.getFormula(anchor)).toBe("=SEQUENCE(3)");
    expect(grid.store.getCell({ ...anchor, row: 2 }).resolved).toBe(3);
    expect(grid.store.getSpillAnchor({ ...anchor, row: 2 })).toEqual(anchor);
    expect(grid.store.getCell({ ...anchor, row: 1 })).toMatchObject({
      resolved: 2,
      style: { font: { italic: true } },
    });
    expect(grid.store.getFormula(outgoing)).toBe("=Two!A1");
    expect(grid.store.getFormula(incoming)).toBe("=One!A3");
    expect(grid.store.getFormula(external_formula)).toBe("='One'!A2+1");
    expect(grid.store.getCell(external_formula).resolved).toBe(3);
    expect(grid.store.getCell(incoming)).toMatchObject({
      resolved: 3,
      style: { font: { underline: "single" } },
    });

    grid.actions.redo();
    expect(model.sheets.map((sheet) => sheet.id)).toEqual(["two"]);
    grid.destroy();
  });

  // A sheet that is removed and comes back keeps its engine handle, so an
  // undo recorded before the removal still finds its cells.
  it.each([
    {
      by: "the undo of its removal",
      remove: (grid: GridImpl) => grid.removeSheet("two").status,
      restore: (grid: GridImpl, _back: DocumentOp[]) => grid.actions.undo(),
    },
    {
      by: "another client's restore",
      remove: (grid: GridImpl) =>
        grid.store.applyTransaction(
          { patches: [{ op: "removeSheet", sheet: "two" }] },
          { source: "remote" },
        ).status,
      restore: (grid: GridImpl, back: DocumentOp[]) =>
        grid.store.applyTransaction({ patches: back }, { source: "remote" }),
    },
  ])("undoes a range edit made before a sheet was removed and brought back by $by", (row) => {
    const model = workbook([
      { id: "one", name: "One" },
      { id: "two", name: "Two" },
    ]);
    for (const sheet of model.sheets) sheet.rowCount = 4;
    const grid = new GridImpl(mountHost(), { workbook: model });
    const target = { sheet: "two", row: 0, col: 0 };
    const across = { sheet: "one", row: 0, col: 0 };
    const within = { sheet: "two", row: 1, col: 0 };
    grid.applyTransaction({
      patches: [
        { op: "set", addr: target, value: { kind: "literal", value: 7 } },
        { op: "set", addr: across, value: { kind: "formula", src: "=Two!A1" } },
        { op: "set", addr: within, value: { kind: "formula", src: "=Two!A1" } },
      ],
    });
    for (const addr of [across, within]) {
      grid.applyTransaction({
        patches: [
          {
            op: "setRangeStyle",
            range: { sheet: addr.sheet, start: addr, end: addr },
            style: { font: { bold: true } },
          },
        ],
      });
    }
    const sheet_two = grid.store.exportSnapshot?.().sheets.find((sheet) => sheet.id === "two");
    if (!sheet_two) throw new Error("the snapshot has no sheet two");
    const back: DocumentOp[] = [{ op: "addSheet", sheet: sheet_two }];

    expect(row.remove(grid)).toBe("applied");
    row.restore(grid, back);
    grid.actions.undo();
    grid.actions.undo();

    for (const addr of [across, within]) {
      expect(grid.store.getCell(addr).style?.font?.bold).toBeUndefined();
      expect(grid.store.getFormula(addr)).toBe("=Two!A1");
    }
    grid.destroy();
  });

  // A rule on another sheet keeps the removed sheet's engine handle in its
  // formula. The sheet itself gets that handle back; a new sheet never does,
  // so its ID is not the removed sheet's, though that ID is the default one.
  it.each([
    {
      outcome: "applies again once the removal is undone",
      // Returns the sheet whose A1 the rule's formula names.
      back(grid: GridImpl) {
        grid.actions.undo();
        return "sheet";
      },
      background: "#00ff00",
    },
    {
      outcome: "reads nothing from a new sheet added after the removal",
      back: (grid: GridImpl) => grid.addSheet({ name: "Other", rowCount: 4 }).sheet,
      background: undefined,
    },
  ])("a conditional format reading a removed sheet $outcome", async (row) => {
    await Promise.all([conditionalPaint.load(), conditionalFormulas.load()]);
    const model = workbook([
      { id: "one", name: "One" },
      { id: "sheet", name: "Two" },
    ]);
    const cell = { sheet: "one", row: 0, col: 0 };
    model.sheets[0]!.conditionalFormats = [
      {
        range: { sheet: "one", start: cell, end: cell },
        when: { kind: "formula", source: "=Two!$A$1>5" },
        style: { fill: { solid: "#00FF00" } },
      },
    ];
    const grid = new GridImpl(mountHost(), { workbook: model });
    const set_seven = (sheet: string) =>
      grid.applyTransaction({
        patches: [
          { op: "set", addr: { sheet, row: 0, col: 0 }, value: { kind: "literal", value: 7 } },
        ],
      });
    const background = () => {
      const view = grid.store.getVisibleWindow("one", { start: 0, end: 1 }, [0]);
      return view.styles[view.styleIds[0]!]?.backgroundColor;
    };
    set_seven("sheet");
    expect(background()).toBe("#00ff00");

    expect(grid.removeSheet("sheet").status).toBe("applied");
    set_seven(row.back(grid));
    expect(background()).toBe(row.background);
    grid.destroy();
  });

  // Excel rewrites a rule's reference to a deleted sheet as `#REF!` and
  // keeps the rest of the formula; undoing the deletion brings the text back.
  it("turns rule references to a removed sheet into #REF! and restores them on undo", () => {
    const model = workbook([
      { id: "one", name: "One" },
      { id: "two", name: "Two Data" },
      { id: "three", name: "Three" },
    ]);
    const at = (row: number) => {
      const cell = { sheet: "one", row, col: 0 };
      return { sheet: "one", start: cell, end: cell };
    };
    model.sheets[0]!.conditionalFormats = [
      {
        range: at(0),
        when: { kind: "formula", source: "= 'Two Data'!$A$1 > Three!$A$1" },
        style: { font: { bold: true } },
      },
      {
        range: at(1),
        when: { kind: "formula", source: "=Three!$A$1>5" },
        style: { font: { bold: true } },
      },
    ];
    const policy = "reject" as const;
    model.sheets[0]!.validationRules = [
      {
        id: "custom",
        range: at(0),
        policy,
        condition: { kind: "custom", formula: "='two data'!A1>5" },
      },
      {
        id: "list",
        range: at(1),
        policy,
        condition: { kind: "list", source: "='Two Data'!$A$1:$A$2" },
      },
      { id: "other", range: at(1), policy, condition: { kind: "custom", formula: "=Three!A1>5" } },
    ];
    const grid = new GridImpl(mountHost(), { workbook: model });
    const formulas = () => {
      const sheet = grid.store.getWorkbook().sheets.find((candidate) => candidate.id === "one")!;
      const validation = (sheet.validationRules ?? []).map(({ condition }) =>
        condition.kind === "custom"
          ? condition.formula
          : condition.kind === "list" && "source" in condition
            ? condition.source
            : undefined,
      );
      const formats = (sheet.conditionalFormats ?? []).map(({ when }) =>
        when.kind === "formula" ? when.source : undefined,
      );
      return [...formats, ...validation];
    };
    const written = formulas();

    expect(grid.removeSheet("two").status).toBe("applied");
    expect(formulas()).toEqual([
      "= #REF! > Three!$A$1",
      "=Three!$A$1>5",
      "=#REF!>5",
      "=#REF!",
      "=Three!A1>5",
    ]);

    grid.undo();
    expect(formulas()).toEqual(written);
    grid.redo();
    expect(formulas()[0]).toBe("= #REF! > Three!$A$1");
    grid.destroy();
  });

  // Excel rewrites a rule's reference to a renamed sheet with the new name,
  // quoted when it needs quotes. Undo brings back the text as it was written.
  it("writes a sheet's new name into the rule formulas that read it and restores them on undo", async () => {
    await Promise.all([conditionalPaint.load(), conditionalFormulas.load()]);
    const model = workbook([
      { id: "one", name: "One" },
      { id: "two", name: "Two" },
      { id: "three", name: "Three" },
    ]);
    const at = (sheet: string, row: number) => {
      const cell = { sheet, row, col: 0 };
      return { sheet, start: cell, end: cell };
    };
    const style = { fill: { solid: "#00FF00" } };
    model.sheets[0]!.conditionalFormats = [
      { range: at("one", 0), when: { kind: "formula", source: "= two!$A$1 > 5" }, style },
      { range: at("one", 1), when: { kind: "formula", source: "=Three!$A$1>5" }, style },
    ];
    const policy = "reject" as const;
    model.sheets[0]!.validationRules = [
      {
        id: "custom",
        range: at("one", 0),
        policy,
        condition: { kind: "custom", formula: "='Two'!A1>5" },
      },
      {
        id: "list",
        range: at("one", 1),
        policy,
        condition: { kind: "list", source: "=Two!$A$1:$A$2" },
      },
      {
        id: "other",
        range: at("one", 1),
        policy,
        condition: { kind: "custom", formula: "=Three!A1>5" },
      },
    ];
    // A rule may name its own sheet.
    model.sheets[1]!.conditionalFormats = [
      { range: at("two", 1), when: { kind: "formula", source: "=Two!$A$1>5" }, style },
    ];
    const grid = new GridImpl(mountHost(), { workbook: model });
    grid.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "two", row: 0, col: 0 }, value: { kind: "literal", value: 7 } },
      ],
    });
    const formulas = () =>
      grid
        .exportSnapshot()
        .sheets.flatMap((sheet) => [
          ...(sheet.conditionalFormats ?? []).map(({ when }) =>
            when.kind === "formula" ? when.source : undefined,
          ),
          ...(sheet.validationRules ?? []).map(({ condition }) =>
            condition.kind === "custom"
              ? condition.formula
              : condition.kind === "list" && "source" in condition
                ? condition.source
                : undefined,
          ),
        ]);
    const background = () => {
      const view = grid.store.getVisibleWindow("one", { start: 0, end: 1 }, [0]);
      return view.styles[view.styleIds[0]!]?.backgroundColor;
    };
    const written = formulas();
    expect(background()).toBe("#00ff00");

    expect(grid.renameSheet("two", "Other Name").status).toBe("applied");
    expect(formulas()).toEqual([
      "= 'Other Name'!$A$1 > 5",
      "=Three!$A$1>5",
      "='Other Name'!A1>5",
      "='Other Name'!$A$1:$A$2",
      "=Three!A1>5",
      "='Other Name'!$A$1>5",
    ]);
    expect(background()).toBe("#00ff00");

    grid.undo();
    expect(formulas()).toEqual(written);
    expect(background()).toBe("#00ff00");
    grid.destroy();
  });

  it("enforces one visible sheet, deterministic fallback, history, and veryHidden preservation", () => {
    const model = workbook(
      [
        { id: "left", name: "Left" },
        { id: "active", name: "Active" },
        { id: "hidden", name: "Hidden", visibility: "hidden" },
        { id: "right", name: "Right" },
        { id: "secret", name: "Secret", visibility: "veryHidden" },
      ],
      "active",
    );
    const grid = new GridImpl(mountHost(), { workbook: model });

    expect(grid.setSheetVisibility("active", "hidden").status).toBe("applied");
    expect(grid.getActiveSheet()).toBe("right");
    expect(model.activeSheet).toBe("right");
    grid.undo();
    expect(model.sheets.find((sheet) => sheet.id === "active")!.visibility).toBe("visible");
    grid.redo();
    expect(model.sheets.find((sheet) => sheet.id === "active")!.visibility).toBe("hidden");

    expect(grid.setSheetVisibility("left", "veryHidden").status).toBe("applied");
    const rejected_hide = grid.setSheetVisibility("right", "hidden");
    expect(lifecycle_code(rejected_hide)).toBe("last-visible-sheet");
    expect(model.sheets.find((sheet) => sheet.id === "right")!.visibility).toBeUndefined();
    expect(lifecycle_code(grid.removeSheet("right"))).toBe("last-visible-sheet");

    expect(grid.setSheetVisibility("hidden", "visible").status).toBe("applied");
    expect(grid.removeSheet("right").status).toBe("applied");
    expect(grid.getActiveSheet()).toBe("hidden");
    const snapshot = grid.exportSnapshot();
    expect(snapshot.sheets.find((sheet) => sheet.id === "secret")!.visibility).toBe("veryHidden");
    expect(snapshot.sheets.find((sheet) => sheet.id === "left")!.visibility).toBe("veryHidden");

    const hydrated = createGridFromSnapshot(mountHost(), snapshot);
    expect(hydrated.getActiveSheet()).toBe("hidden");
    expect(
      hydrated.exportSnapshot().sheets.find((sheet) => sheet.id === "secret")!.visibility,
    ).toBe("veryHidden");
    hydrated.destroy();
    grid.destroy();
  });

  it("rebases visibility conservatively without inventing order intent", () => {
    expect(
      rebaseDocumentOperations(
        [{ op: "setSheetVisibility", sheet: "one", visibility: "hidden" }],
        [{ op: "setSheetVisibility", sheet: "one", visibility: "hidden" }],
      ),
    ).toEqual({
      status: "rebased",
      operations: [{ op: "setSheetVisibility", sheet: "one", visibility: "hidden" }],
    });

    const visibility_conflict = rebaseDocumentOperations(
      [{ op: "setSheetVisibility", sheet: "one", visibility: "visible" }],
      [{ op: "setSheetVisibility", sheet: "one", visibility: "hidden" }],
    );
    expect(visibility_conflict.status).toBe("conflict");
    if (visibility_conflict.status === "conflict") {
      expect(visibility_conflict.conflict.code).toBe("sheet-lifecycle");
    }

    const removed = rebaseDocumentOperations(
      [{ op: "setSheetVisibility", sheet: "one", visibility: "hidden" }],
      [{ op: "removeSheet", sheet: "one" }],
    );
    expect(removed.status).toBe("conflict");
    if (removed.status === "conflict") expect(removed.conflict.code).toBe("sheet-removed");
  });
});
