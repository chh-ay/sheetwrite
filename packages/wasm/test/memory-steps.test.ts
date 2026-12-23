import { expect, it } from "bun:test";

import { createEngine } from "../loader-node.mjs";

// Some browsers copy the whole memory at each growth, so many small steps take a minute there.
it("makes its memory larger by a share of its size at each step", async () => {
  const engine = await createEngine();
  const memory = engine.getMemory();
  const store = new engine.CellStore();
  const sheet = store.addSheet(1, 200_000);
  const sizes = [memory.buffer.byteLength];
  for (let row = 0; row < 200_000; row++) {
    store.setString(sheet, row, 0, `the text of row ${row}`, 0);
    const size = memory.buffer.byteLength;
    if (size !== sizes.at(-1)) sizes.push(size);
  }

  const steps = sizes.slice(1).map((size, index) => size / (sizes[index] ?? size));
  expect(steps.length).toBeGreaterThan(2);
  expect(Math.min(...steps)).toBeGreaterThan(1.1);
  store.free();
});
