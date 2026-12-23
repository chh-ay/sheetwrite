// What holds engine memory besides the stores. A memory release moves it to the new instance too.

import type { EngineInstance } from "@sheetwrite/wasm";

/** The copy in the new instance, before anything uses it. */
export interface PreparedMove {
  /** Uses the copy and frees the old one. It can't fail. */
  commit(): void;
  abort(): void;
}

export interface MovedWithEngine {
  /** Null when it holds nothing. */
  prepareMove(instance: EngineInstance): PreparedMove | null;
}

// Weak, because a host may drop a grid without destroying it.
const holders = new Set<WeakRef<MovedWithEngine>>();

export function moveWithEngine(holder: MovedWithEngine): void {
  holders.add(new WeakRef(holder));
}

export function* movedWithEngine(): Generator<MovedWithEngine> {
  for (const reference of holders) {
    const holder = reference.deref();
    if (holder) yield holder;
    else holders.delete(reference);
  }
}
