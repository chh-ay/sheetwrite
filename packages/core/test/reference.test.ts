import { describe, expect, it } from "bun:test";

import type { SourceSnapshot } from "@sheetwrite/wasm";

import { consumeSourceSnapshot, RangeSourceProjection } from "../src/reference.js";

describe("formulas of a range", () => {
  it("finds a formula by its cell offset", () => {
    const projection = new RangeSourceProjection(Uint32Array.of(1, 8), ["=A1", "=B2"]);

    expect(projection.formulaAt(1)).toBe("=A1");
    expect(projection.formulaAt(2)).toBeNull();
    expect([...projection.formulas()]).toEqual([
      [1, "=A1"],
      [8, "=B2"],
    ]);
  });

  it("frees the engine's snapshot exactly once", () => {
    let frees = 0;
    const snapshot = {
      formulaOffsets: () => Uint32Array.of(2),
      formulaSources: () => ["=C3"],
      free: () => {
        frees += 1;
      },
    } as unknown as SourceSnapshot;

    const projection = consumeSourceSnapshot(snapshot);
    expect(projection.formulaAt(2)).toBe("=C3");
    expect(frees).toBe(1);
  });
});
