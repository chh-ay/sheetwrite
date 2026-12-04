import { describe, expect, it } from "bun:test";

import { lazyPaintModule, onPaintModuleLoaded } from "../src/lazy-paint.js";

describe("lazy paint modules", () => {
  it("load once, then tell every renderer to repaint", async () => {
    let imports = 0;
    const module = lazyPaintModule(async () => {
      imports++;
      return { painter: "loaded" };
    });
    let repaints = 0;
    const stop = onPaintModuleLoaded(() => repaints++);

    expect(module.current).toBeUndefined();
    await Promise.all([module.load(), module.load()]);
    stop();

    expect(module.current).toEqual({ painter: "loaded" });
    expect(imports).toBe(1);
    expect(repaints).toBe(1);
  });

  it("can load again after a failed import", async () => {
    let attempts = 0;
    const module = lazyPaintModule(async () => {
      attempts++;
      if (attempts === 1) throw new Error("offline");
      return 42;
    });

    await expect(module.load()).rejects.toThrow("offline");
    expect(await module.load()).toBe(42);
    expect(module.current).toBe(42);
  });
});
