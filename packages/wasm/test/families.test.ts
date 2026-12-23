import { expect, it } from "bun:test";

const NORM_DIST_AT_ONE = 0.841344746068543;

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
