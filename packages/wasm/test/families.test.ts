import { afterEach, beforeEach, describe, expect, it, jest } from "bun:test";

import { createFamilyLoader } from "../families.mjs";

const NORM_DIST_AT_ONE = 0.841344746068543;
/** An empty module: these loaders have no engine to install it in. */
const MODULE = new WebAssembly.Module(new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]));

it("loads a family a formula asks for and recalculates the formula", async () => {
  // A fresh process: the loader reads the preload choice once, when the package loads.
  const probe = new URL("./families-probe.ts", import.meta.url).pathname;
  const child = Bun.spawn([process.execPath, probe], {
    env: { ...process.env, SHEETWRITE_ENGINE_FAMILIES: "lazy" },
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr, exitCode] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  expect(stderr).toBe("");
  expect(exitCode).toBe(0);

  expect(JSON.parse(stdout)).toEqual({
    before: "#GETTING_DATA",
    statsBefore: false,
    arrivedStatsOnly: true,
    after: NORM_DIST_AT_ONE,
    arrayWithLambda: true,
    callsPerArrival: 1,
  });
});

describe("a family that does not load", () => {
  beforeEach(() => {
    jest.useFakeTimers();
  });
  afterEach(() => {
    jest.useRealTimers();
  });

  /**
   * A loader whose families in `unreachable` fail; `asked` counts the requests of each. It has the
   * calculation, which every other family requires.
   */
  function loader_without(...names: string[]) {
    const unreachable = new Set(names);
    const asked: Record<string, number> = {};
    const reports: string[][] = [];
    const loader = createFamilyLoader({
      compile: (name) => {
        asked[name] = (asked[name] ?? 0) + 1;
        return unreachable.has(name)
          ? Promise.reject(new Error(`no ${name}`))
          : Promise.resolve(MODULE);
      },
      compileSync: () => MODULE,
    });
    loader.preloadSync(["calculation"]);
    loader.onFailure((failed) => reports.push(failed));

    /** Asks as a painted frame does, or with `retry` as a change by the user does. */
    const ask = async (names: string[], retry = false) => {
      await loader.loadPending({ names, retry }).catch(() => {});
    };
    /** Lets `ms` pass, one second at a time, with the requests each timer starts. */
    const pass = async (ms: number) => {
      for (let passed = 0; passed < ms; passed += 1_000) {
        jest.advanceTimersByTime(1_000);
        for (let turn = 0; turn < 10; turn++) await Promise.resolve();
      }
    };
    return { loader, unreachable, asked, reports, ask, pass };
  }

  it("holds back no other family", async () => {
    const { loader } = loader_without("finance");
    const arrivals: number[] = [];
    loader.onResident((mask) => arrivals.push(mask));

    await expect(loader.load(["finance", "dates", "text"])).rejects.toThrow("no finance");
    expect(["finance", "dates", "text"].map(loader.isResident)).toEqual([false, true, true]);
    expect(arrivals).toHaveLength(2);
  });

  it("keeps a family back until the one it requires is there", async () => {
    const { loader, unreachable, asked } = loader_without("lambda");
    await expect(loader.load(["array"])).rejects.toThrow("no lambda");
    expect(loader.isResident("array")).toBe(false);

    unreachable.clear();
    await loader.load(["array"]);
    expect([loader.isResident("array"), loader.isResident("lambda")]).toEqual([true, true]);
    expect(asked).toEqual({ array: 1, lambda: 2 });
  });

  it("is tried four more times and reported once, however many frames ask for it", async () => {
    const { loader, asked, reports, ask, pass } = loader_without("finance");
    for (let frame = 0; frame < 60; frame++) await ask(["finance"]);
    expect(asked.finance).toBe(1);
    expect(loader.hasFailed()).toBe(false);

    await pass(20_000);
    expect(asked.finance).toBe(5);
    expect(reports).toEqual([["finance"]]);
    expect(loader.hasFailed()).toBe(true);

    for (let frame = 0; frame < 60; frame++) await ask(["finance"]);
    await pass(60_000);
    expect(asked.finance).toBe(5);
    expect(reports).toHaveLength(1);
  });

  it("is tried again by a change, and when the browser is back online", async () => {
    const { loader, unreachable, asked, reports, ask, pass } = loader_without("finance", "dates");
    await ask(["finance", "dates"]);
    await pass(20_000);
    expect(reports).toHaveLength(1);

    await ask([], true);
    expect(asked).toEqual({ finance: 6, dates: 6 });
    expect(reports).toHaveLength(1);

    unreachable.delete("dates");
    globalThis.dispatchEvent(new Event("online"));
    await pass(1_000);
    expect(loader.isResident("dates")).toBe(true);
    expect(loader.hasFailed()).toBe(true);

    unreachable.clear();
    await ask([], true);
    await pass(20_000);
    expect(loader.isResident("finance")).toBe(true);
    expect(loader.hasFailed()).toBe(false);
    expect(reports).toHaveLength(1);
  });

  it("tells that cells wait until every family has arrived, or it is reported", async () => {
    const { loader, unreachable, ask, pass } = loader_without("finance");
    const told: boolean[] = [];
    loader.onAwaiting((is_awaiting) => told.push(is_awaiting));

    await ask(["dates"]);
    await pass(1_000);
    expect(told).toEqual([true, false]);

    await ask(["finance", "text"]);
    await pass(1_000);
    expect(told).toEqual([true, false, true]);
    const told_late: boolean[] = [];
    loader.onAwaiting((is_awaiting) => told_late.push(is_awaiting))();
    expect(told_late).toEqual([true]);

    await pass(20_000);
    await ask([]);
    expect(told).toEqual([true, false, true, false]);

    unreachable.clear();
    await ask([], true);
    expect(loader.isResident("finance")).toBe(true);
    expect(told.at(-1)).toBe(false);
  });

  it("is left to the caller when only a load of its own asked for it", async () => {
    const { loader, asked, reports, pass } = loader_without("xlsx");
    await expect(loader.load(["xlsx"])).rejects.toThrow("no xlsx");
    await pass(20_000);
    expect(asked.xlsx).toBe(1);
    expect(reports).toEqual([]);
  });
});
