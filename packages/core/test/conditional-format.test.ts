import { beforeAll, describe, expect, it, spyOn } from "bun:test";

import { MAX_CONDITIONAL_FORMAT_RULES } from "../src/conditional-format.js";
import { conditionalPaint } from "../src/conditional-paint-loader.js";
import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import { initSheetwrite } from "../src/grid.js";
import { PLAIN_LOOK } from "../src/plain-look.js";
import { SheetwriteStore } from "../src/store.js";
import type { ConditionalFormatRule } from "../src/types.js";
import { makeWorkbook } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
  await conditionalPaint.load();
});

function style_at(store: SheetwriteStore, row: number) {
  const view = store.getVisibleWindow("s1", { start: row, end: row + 1 }, [1]);
  return view.styles[view.styleIds[0]!] ?? PLAIN_LOOK;
}

describe("conditional formula formats", () => {
  it("uses range-anchor relative references and updates after dependency edits", () => {
    const workbook = makeWorkbook(3);
    workbook.sheets[0]!.conditionalFormats = [
      {
        range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 2, col: 1 } },
        when: { kind: "formula", source: "=A1>$C$1" },
        style: { fill: { solid: "#00FF00" } },
      },
    ];
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 0, col: 0 }, value: { kind: "literal", value: 1 } },
        { op: "set", addr: { sheet: "s1", row: 1, col: 0 }, value: { kind: "literal", value: 5 } },
        { op: "set", addr: { sheet: "s1", row: 2, col: 0 }, value: { kind: "literal", value: 8 } },
        { op: "set", addr: { sheet: "s1", row: 0, col: 2 }, value: { kind: "literal", value: 4 } },
      ],
    });

    expect(style_at(store, 0).backgroundColor).toBeUndefined();
    expect(style_at(store, 1).backgroundColor).toBe("#00ff00");
    expect(style_at(store, 2).backgroundColor).toBe("#00ff00");

    store.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 1, col: 0 }, value: { kind: "literal", value: 2 } },
      ],
    });
    expect(style_at(store, 1).backgroundColor).toBeUndefined();
    expect(style_at(store, 2).backgroundColor).toBe("#00ff00");
  });

  it("uses array order as precedence and applies stopIfTrue before mask folding", () => {
    const workbook = makeWorkbook(1);
    const range = { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 0, col: 1 } };
    workbook.sheets[0]!.conditionalFormats = [
      {
        range,
        when: { kind: "formula", source: "=TRUE" },
        style: { font: { color: "#111111", bold: true } },
      },
      {
        range,
        when: { kind: "formula", source: "=TRUE" },
        style: { font: { color: "#222222", italic: true } },
      },
    ];
    const store = new SheetwriteStore(workbook);
    expect(style_at(store, 0)).toMatchObject({
      color: "#111111",
      bold: true,
      italic: true,
    });

    workbook.sheets[0]!.conditionalFormats![0]!.stopIfTrue = true;
    store.applyTransaction({
      patches: [
        {
          op: "setSheetMeta",
          sheet: "s1",
          patch: { conditionalFormats: structuredClone(workbook.sheets[0]!.conditionalFormats) },
        },
      ],
    });
    expect(style_at(store, 0)).toMatchObject({ color: "#111111", bold: true });
    expect(style_at(store, 0).italic).toBeUndefined();
  });

  it.each<[string, ConditionalFormatRule["when"], number, Record<string, unknown>]>([
    [
      "a colour scale blends between its points",
      {
        kind: "colorScale",
        points: [
          { type: "min", color: "#FF0000" },
          { type: "max", color: "#00FF00" },
        ],
      },
      1,
      { backgroundColor: "#55AA00" },
    ],
    [
      "a data bar grows from an axis placed by the negative numbers",
      { kind: "dataBar", min: { type: "autoMin" }, max: { type: "autoMax" }, color: "#0000FF" },
      1,
      {
        conditionalBar: expect.objectContaining({
          start: expect.closeTo(1 / 3),
          end: expect.closeTo(2 / 3),
          color: "#0000FF",
          axis: { at: expect.closeTo(1 / 3), color: "#000000" },
        }),
      },
    ],
    [
      "an icon set picks the band of the highest threshold reached",
      {
        kind: "iconSet",
        icons: "3Arrows",
        showValue: false,
        thresholds: [
          { type: "percent", value: 0 },
          { type: "percent", value: 33 },
          { type: "percent", value: 67 },
        ],
      },
      2,
      { conditionalIcon: { set: "3Arrows", index: 2 }, hideValue: true },
    ],
    [
      "a comparison reads a reference operand",
      { kind: "compare", operator: "between", min: 40, max: "=$C$1" },
      1,
      { bold: true },
    ],
    ["a top rule reads the whole range", { kind: "top", rank: 1 }, 2, { bold: true }],
  ])("%s", (_, when, row, expected) => {
    const workbook = makeWorkbook(4);
    workbook.sheets[0]!.conditionalFormats = [
      {
        range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
        when,
        style: { font: { bold: true } },
      },
    ];
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        ...[0, 50, 100, -50].map((value, index) => ({
          op: "set" as const,
          addr: { sheet: "s1", row: index, col: 1 },
          value: { kind: "literal" as const, value },
        })),
        { op: "set", addr: { sheet: "s1", row: 0, col: 2 }, value: { kind: "literal", value: 60 } },
      ],
    });

    expect(style_at(store, row)).toMatchObject(expected);
  });

  it("a colour scale follows an edit outside the window it colours", () => {
    const workbook = makeWorkbook(4);
    workbook.sheets[0]!.conditionalFormats = [
      {
        range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
        when: {
          kind: "colorScale",
          points: [
            { type: "min", color: "#FF0000" },
            { type: "max", color: "#00FF00" },
          ],
        },
        style: {},
      },
    ];
    const store = new SheetwriteStore(workbook);
    const set = (row: number, value: number) =>
      store.applyTransaction({
        patches: [
          { op: "set", addr: { sheet: "s1", row, col: 1 }, value: { kind: "literal", value } },
        ],
      });
    for (const [row, value] of [0, 50, 100, -50].entries()) set(row, value);
    expect(style_at(store, 1).backgroundColor).toBe("#55AA00");

    // B3 drops from 100 to 50, so B2's 50 is now the highest number.
    set(2, 50);
    expect(style_at(store, 1).backgroundColor).toBe("#00FF00");
  });

  it("reads a rule over several areas together, its formulas written for the first", () => {
    const workbook = makeWorkbook(6);
    const area = (r0: number, r1: number) => ({
      sheet: "s1",
      start: { row: r0, col: 1 },
      end: { row: r1, col: 1 },
    });
    workbook.sheets[0]!.conditionalFormats = [
      {
        range: area(4, 5),
        ranges: [area(0, 1)],
        when: { kind: "top", rank: 2 },
        style: { font: { bold: true } },
      },
      {
        range: area(4, 5),
        ranges: [area(0, 1)],
        when: { kind: "formula", source: "=B5>1" },
        style: { font: { italic: true } },
      },
    ];
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [1, 2, 50, 60, 8, 9].map((value, row) => ({
        op: "set" as const,
        addr: { sheet: "s1", row, col: 1 },
        value: { kind: "literal" as const, value },
      })),
    });
    // The top 2 of B1:B2 and B5:B6 are 8 and 9, not B3:B4's 50 and 60;
    // each cell's formula reads the cell itself, B1:B2 above the first area too.
    const shown = (row: number) => {
      const style = style_at(store, row);
      return [style.bold === true, style.italic === true];
    };
    expect([0, 1, 2, 3, 4, 5].map(shown)).toEqual([
      [false, false],
      [false, true],
      [false, false],
      [false, false],
      [true, true],
      [true, true],
    ]);

    // Removing B5:B6 leaves B1:B2, which the formula is now written for.
    store.applyTransaction({ patches: [{ op: "removeRows", sheet: "s1", at: 4, count: 2 }] });
    const [top, formula] = store.exportSnapshot().sheets[0]!.conditionalFormats!;
    expect([top!.range, top!.ranges]).toEqual([area(0, 1), undefined]);
    expect(formula!.when).toEqual({ kind: "formula", source: "=B1>1" });
  });

  it("shows the other formats when the engine refuses one, and warns once", () => {
    const workbook = makeWorkbook(2);
    const range = { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 1, col: 1 } };
    workbook.sheets[0]!.conditionalFormats = [
      {
        range,
        when: { kind: "equal", value: "x".repeat(9_000) },
        style: { font: { italic: true } },
      },
      { range, when: { kind: "greaterThan", value: 5 }, style: { font: { bold: true } } },
    ];
    const store = new SheetwriteStore(workbook);
    store.applyTransaction({
      patches: [
        { op: "set", addr: { sheet: "s1", row: 1, col: 1 }, value: { kind: "literal", value: 8 } },
      ],
    });

    const warn = spyOn(console, "warn").mockImplementation(() => {});
    try {
      expect([0, 1].map((row) => style_at(store, row).bold === true)).toEqual([false, true]);
      expect(warn).toHaveBeenCalledTimes(1);
    } finally {
      warn.mockRestore();
    }
  });

  it("rejects rules past the limit before snapshot allocation", () => {
    const snapshot = new SheetwriteStore(makeWorkbook(1)).exportSnapshot();
    snapshot.sheets[0]!.conditionalFormats = Array.from(
      { length: MAX_CONDITIONAL_FORMAT_RULES + 1 },
      (): ConditionalFormatRule => ({
        range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
        when: { kind: "greaterThan", value: 0 },
        style: { font: { bold: true } },
      }),
    );
    const validation = validateWorkbookSnapshot(snapshot);
    expect(validation.ok).toBe(false);
    if (!validation.ok) {
      expect(validation.errors).toContainEqual(
        expect.objectContaining({ path: "sheets[0].conditionalFormats", code: "resource-limit" }),
      );
    }
  });
});
