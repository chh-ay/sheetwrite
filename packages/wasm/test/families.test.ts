import { afterEach, beforeEach, describe, expect, it, jest } from "bun:test";

import { createFamilyLoader } from "../families.mjs";

const NORM_DIST_AT_ONE = 0.841344746068543;
const WASM_HEADER = [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0];
const text = (value: string) => [value.length, ...new TextEncoder().encode(value)];
/** Exports what the loader calls: `__set_stack_limits(i32, i32)`. */
const FITTING = new WebAssembly.Module(
  new Uint8Array([
    ...WASM_HEADER,
    ...[1, 6, 1, 0x60, 2, 0x7f, 0x7f, 0],
    ...[3, 2, 1, 0],
    ...[7, 22, 1, ...text("__set_stack_limits"), 0, 0],
    ...[10, 4, 1, 2, 0, 0x0b],
  ]),
);
/** Imports a function that this engine doesn't have, as a file of another build does. */
const FOREIGN = new WebAssembly.Module(
  new Uint8Array([
    ...WASM_HEADER,
    ...[1, 4, 1, 0x60, 0, 0],
    ...[2, 13, 1, ...text("primary"), ...text("x"), 0, 0],
  ]),
);
/** What the loader uses of an engine. */
const ENGINE = {
  exports: {
    __wbindgen_malloc: () => 0,
    __wbindgen_free: () => {},
    setFamilyStack: () => {},
    setResidentFamilies: () => {},
    takePendingFamilies: () => 0,
  },
};

/** In a fresh process: the loader reads the preload choice once, when the package loads. */
async function run_lazily(probe: string): Promise<unknown> {
  const child = Bun.spawn([process.execPath, new URL(probe, import.meta.url).pathname], {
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
  return JSON.parse(stdout);
}

it("moves cells around a broken name before the code for objects is there", async () => {
  expect(await run_lazily("./broken-name-probe.ts")).toEqual({
    "row 3 goes": ["changed", "changed", "changed", "changed", "changed", "changed"],
    "its sheet goes": ["changed", "changed", "changed"],
    loaded: false,
  });
});

it("undoes and redoes edits of a workbook without objects before their code is there", async () => {
  expect(await run_lazily("./split-edits-probe.ts")).toEqual({
    steps: [
      "changed",
      "changed A5 =SUM(A1:A3) 7",
      "changed A6 =SUM(A1:A4) 7",
      "changed A5 =SUM(A1:A3) 7",
      "changed",
      "changed A5 =SUM(A1:A3) 7",
      "changed A6 =SUM(A1:A4) 7",
    ],
    loaded: [],
  });
});

it("loads a family a formula asks for and recalculates the formula", async () => {
  expect(await run_lazily("./families-probe.ts")).toEqual({
    before: "#GETTING_DATA",
    statsBefore: false,
    arrivedStatsOnly: true,
    after: NORM_DIST_AT_ONE,
    arrayWithLambda: true,
    callsPerArrival: 1,
  });
});

it("tells that cells wait until the formulas that recalculated ask for nothing more", async () => {
  const loader = createFamilyLoader({ compile: async () => FITTING });
  loader.attach(ENGINE);
  const told: boolean[] = [];
  loader.onAwaiting((is_awaiting) => told.push(is_awaiting));
  const needed = ["dates", "finance"];
  loader.onAsked(() => {
    void loader.loadPending({ names: needed.splice(0, 1) });
  });
  // The formulas recalculate, and one of them needs the next family.
  loader.onResident(() => loader.noteAsked());

  loader.noteAsked();
  await Bun.sleep(0);
  expect(loader.isResident("finance")).toBe(true);
  expect(told).toEqual([true, false]);
});

it("tells a listener that comes later what an engine asked for before", async () => {
  const loader = createFamilyLoader({ compile: async () => FITTING });
  loader.attach(ENGINE);
  loader.noteAsked();
  await Bun.sleep(0);

  loader.onAsked(() => {
    void loader.loadPending({ names: ["dates"] });
  });
  await Bun.sleep(0);
  expect(loader.isResident("dates")).toBe(true);
});

describe("a family that does not load", () => {
  beforeEach(() => {
    jest.useFakeTimers();
  });
  afterEach(() => {
    jest.useRealTimers();
  });

  /**
   * A loader whose families in `unreachable` fail, and those in `foreign` are from another build;
   * `asked` counts the requests of each.
   */
  function loader_without(...names: string[]) {
    const unreachable = new Set(names);
    const foreign = new Set<string>();
    const asked: Record<string, number> = {};
    const reports: string[][] = [];
    const loader = createFamilyLoader({
      compile: (name) => {
        asked[name] = (asked[name] ?? 0) + 1;
        return unreachable.has(name)
          ? Promise.reject(new Error(`no ${name}`))
          : Promise.resolve(foreign.has(name) ? FOREIGN : FITTING);
      },
    });
    loader.attach(ENGINE);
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
    return { loader, unreachable, foreign, asked, reports, ask, pass };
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

  it("counts as missing while the server has a file of another build", async () => {
    const { loader, foreign, asked, reports, ask, pass } = loader_without();
    foreign.add("lambda").add("array");
    await expect(loader.load(["lambda"])).rejects.toThrow("lambda.wasm is from another build");

    // `array` needs `lambda`, so it is refused only after `lambda` arrives.
    await ask(["array"]);
    await pass(20_000);
    expect(reports).toEqual([["lambda"]]);

    foreign.delete("lambda");
    await ask([], true);
    await pass(20_000);
    expect(reports).toEqual([["lambda"], ["array"]]);
    expect([loader.isResident("array"), loader.isResident("lambda")]).toEqual([false, true]);

    foreign.clear();
    await ask([], true);
    expect(loader.isResident("array")).toBe(true);
    expect(loader.hasFailed()).toBe(false);
    expect(asked).toEqual({ array: 6, lambda: 7 });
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
