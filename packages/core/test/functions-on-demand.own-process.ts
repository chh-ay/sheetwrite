// A workbook that uses functions whose code loads on demand, opened as in a
// browser. `own-process.test.ts` runs this file with
// `SHEETWRITE_ENGINE_FAMILIES=lazy`, so no other test has loaded the families.
import { describe, expect, it } from "bun:test";

import { conditionalPaint } from "../src/conditional-paint-loader.js";
import { isEngineFamilyLoaded, onEngineFamilies } from "../src/engine.js";
import { previewFormula } from "../src/functions.js";
import {
  type CellScalar,
  type EngineFamily,
  initSheetwrite,
  SheetwriteStore,
} from "../src/index.js";
import { makeWorkbook } from "./fixtures.js";

if (process.env.SHEETWRITE_ENGINE_FAMILIES !== "lazy") {
  throw new Error("Run this file with SHEETWRITE_ENGINE_FAMILIES=lazy; see own-process.test.ts");
}

const LOADING = "#GETTING_DATA";
const FAMILIES: readonly EngineFamily[] = ["finance", "text", "dates"];

/** Formulas and Excel's results. */
const FORMULAS: readonly [string, CellScalar][] = [
  ["=ROUND(PMT(0.05/12,60,10000),2)", -188.71],
  ["=ROUND(FV(0.06/12,10,-200,-500,1),2)", 2581.4],
  ['=PROPER("ada LOVELACE")', "Ada Lovelace"],
  ['=REPT("ab",3)&CHAR(33)', "ababab!"],
  ['=NUMBERVALUE("1.234,5",",",".")', 1234.5],
  ["=WEEKNUM(DATE(2026,1,15))", 3],
  ["=NETWORKDAYS(DATE(2026,1,1),DATE(2026,1,31))", 22],
  ["=YEARFRAC(DATE(2026,1,1),DATE(2026,7,1))", 0.5],
  // A function around the call must not take the wait for an error or a value.
  ['=IFERROR(CODE("A"),"none")', 65],
  ['=IF(ISERROR(REPT("x",2)),"error","text")', "text"],
  ['=COUNT(PV(0.01,12,-100),"a")', 1],
  ["=SUM(A1,WEEKNUM(DATE(2026,1,1)))", -187.71],
];

/** Resolves when the next engine families have arrived in every store. */
function next_arrival(): Promise<void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  const stop = onEngineFamilies(() => {
    stop();
    resolve();
  });
  return promise;
}

describe("functions whose code loads on demand", () => {
  it("shows their results after one load, and only #GETTING_DATA before", async () => {
    await initSheetwrite();
    const store = new SheetwriteStore(makeWorkbook(FORMULAS.length));
    const shown = (opened = store): CellScalar[] =>
      FORMULAS.map((_, row) => opened.getCell({ sheet: "s1", row, col: 0 }).resolved);
    const results = FORMULAS.map(([, result]) => result);

    try {
      const set = store.applyTransaction({
        patches: FORMULAS.map(([src], row) => ({
          op: "set",
          addr: { sheet: "s1", row, col: 0 },
          value: { kind: "formula", src },
        })),
      });
      expect(set.status).toBe("applied");
      expect(shown()).toEqual(FORMULAS.map(() => LOADING));
      expect(FAMILIES.filter(isEngineFamilyLoaded)).toEqual([]);

      const reopened = SheetwriteStore.fromSnapshot(store.exportSnapshot());
      expect(shown(reopened)).toEqual(FORMULAS.map(() => LOADING));

      const wrong: unknown[] = [];
      const { promise, resolve } = Promise.withResolvers<void>();
      const stop = store.on("change", () => {
        for (const [row, value] of shown().entries()) {
          if (value !== LOADING && value !== FORMULAS[row]![1])
            wrong.push([FORMULAS[row]![0], value]);
        }
        if (FAMILIES.every(isEngineFamilyLoaded)) resolve();
      });

      await promise;
      stop();
      expect(wrong).toEqual([]);
      expect(shown()).toEqual(results);
      expect(shown(reopened)).toEqual(results);
      reopened.dispose();
    } finally {
      store.dispose();
    }
  });

  it("loads a validation rule's code with the workbook, before the first entry", async () => {
    expect(isEngineFamilyLoaded("engineering")).toBe(false);
    const cell = { row: 0, col: 0 };
    const workbook = makeWorkbook(1);
    workbook.sheets[0]!.validationRules = [
      {
        id: "never",
        range: { sheet: "s1", start: cell, end: cell },
        condition: { kind: "custom", formula: '=HEX2DEC("FF")=1' },
        policy: "reject",
      },
    ];
    const arrival = next_arrival();
    const store = new SheetwriteStore(workbook);

    try {
      await arrival;
      expect(isEngineFamilyLoaded("engineering")).toBe(true);

      const entry = store.applyTransaction({
        patches: [
          { op: "set", addr: { sheet: "s1", ...cell }, value: { kind: "literal", value: 1 } },
        ],
      });
      expect(entry.status).toBe("rejected");
    } finally {
      store.dispose();
    }
  });

  it("previews a formula once its code has loaded", async () => {
    expect(isEngineFamilyLoaded("stats")).toBe(false);
    const store = new SheetwriteStore(makeWorkbook(1));
    const preview = () =>
      previewFormula(store, { sheet: "s1", row: 0, col: 0 }, "=NORM.S.DIST(0,TRUE)");

    try {
      const arrival = next_arrival();
      expect(preview()).toEqual({ status: "unavailable", reason: "loading" });

      await arrival;
      expect(preview()).toEqual({ status: "value", value: 0.5 });
    } finally {
      store.dispose();
    }
  });

  it("colors cells by a rule once its code has loaded, without an edit", async () => {
    await conditionalPaint.load();
    expect(isEngineFamilyLoaded("math")).toBe(false);
    const cell = { row: 0, col: 0 };
    const workbook = makeWorkbook(1);
    workbook.sheets[0]!.conditionalFormats = [
      {
        range: { sheet: "s1", start: cell, end: cell },
        when: { kind: "formula", source: '=ROMAN(9)="IX"' },
        style: { fill: { solid: "#00FF00" } },
      },
    ];
    const store = new SheetwriteStore(workbook);
    const color = (): string | undefined => {
      const view = store.getVisibleWindow("s1", { start: 0, end: 1 }, [0]);
      return view.styles[view.styleIds[0]!]?.backgroundColor;
    };

    try {
      let changes = 0;
      const stop = store.on("change", () => (changes += 1));
      expect(color()).toBeUndefined();

      // The code of the format and that of its formula arrive one after the other.
      while (!isEngineFamilyLoaded("math") || !isEngineFamilyLoaded("objects")) {
        await next_arrival();
      }
      stop();
      expect(changes).toBeGreaterThan(0);
      expect(color()).toBe("#00ff00");
    } finally {
      store.dispose();
    }
  });
});
