import { expect, it } from "bun:test";

import { createEngine } from "../loader-node.mjs";
import { engineModules } from "../pkg/sheetwrite_modules_bun.js";

it("rejects a compiled engine that lacks a family or is not compiled, naming each", async () => {
  const { stats: _stats, ...families } = engineModules.families;
  await expect(
    createEngine({
      engine: engineModules.engine,
      families: { ...families, text: new Uint8Array() },
    }),
  ).rejects.toThrow("needs a WebAssembly.Module for stats, text");
});
