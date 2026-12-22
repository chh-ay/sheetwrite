import type { SourceSnapshot } from "@sheetwrite/wasm";

/** The formulas of one range, copied out of the engine. */
export class RangeSourceProjection {
  constructor(
    readonly formulaOffsets: Uint32Array,
    readonly formulaSources: readonly string[],
  ) {
    if (formulaOffsets.length !== formulaSources.length) {
      throw new Error("invalid persisted-source projection");
    }
  }

  formulaAt(offset: number): string | null {
    const index = sorted_index_of(this.formulaOffsets, offset);
    return index < 0 ? null : (this.formulaSources[index] ?? null);
  }

  *formulas(): IterableIterator<readonly [offset: number, source: string]> {
    for (let index = 0; index < this.formulaOffsets.length; index++) {
      yield [this.formulaOffsets[index]!, this.formulaSources[index]!];
    }
  }
}

/** Copies `snapshot` out of the engine and frees it, even when decoding fails. */
export function consumeSourceSnapshot(snapshot: SourceSnapshot): RangeSourceProjection {
  try {
    return new RangeSourceProjection(snapshot.formulaOffsets(), snapshot.formulaSources());
  } finally {
    snapshot.free();
  }
}

function sorted_index_of(values: Uint32Array, target: number): number {
  let low = 0;
  let high = values.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (values[middle]! < target) low = middle + 1;
    else high = middle;
  }
  return low < values.length && values[low] === target ? low : -1;
}
