import { expect, it } from "bun:test";

// The suites together take a few seconds, more than the default 5 s on a loaded machine.
const OWN_PROCESS_SUITES_TIMEOUT_MS = 30_000;

/**
 * Suites whose state is process-wide, each run by `bun test` in a process of
 * its own, with the environment it needs before the engine package loads:
 * add-ons installed for every grid, engine families that load on demand, or
 * a release of the engine's memory.
 */
const SUITES: ReadonlyArray<{ path: string; env?: Record<string, string> }> = [
  ...[
    "search,text,dates",
    "search,dates,text",
    "text,search,dates",
    "text,dates,search",
    "dates,search,text",
    "dates,text,search",
  ].map((order) => ({
    path: "packages/core/test/arrival-order.own-process.ts",
    env: { SHEETWRITE_ENGINE_FAMILIES: "lazy", ARRIVAL_ORDER: order },
  })),
  { path: "packages/core/test/custom-functions.own-process.ts" },
  {
    path: "packages/core/test/engine-families.own-process.ts",
    env: { SHEETWRITE_ENGINE_FAMILIES: "lazy" },
  },
  {
    path: "packages/core/test/functions-on-demand.own-process.ts",
    env: { SHEETWRITE_ENGINE_FAMILIES: "lazy" },
  },
  { path: "packages/core/test/pivots-addon.own-process.ts" },
  { path: "packages/xlsx/test/cancelled-open.own-process.ts" },
  { path: "packages/xlsx/test/import-out-of-memory.own-process.ts" },
];

async function failures_of({ path, env }: (typeof SUITES)[number]) {
  const probe = Bun.spawn([process.execPath, "test", `./${path}`], {
    cwd: new URL("../../..", import.meta.url).pathname,
    env: { ...Bun.env, ...env },
    stdout: "pipe",
    stderr: "pipe",
  });
  const [exit_code, stderr] = await Promise.all([probe.exited, new Response(probe.stderr).text()]);

  return { path, exitCode: exit_code, failures: stderr.match(/^\(fail\).*$/gmu) ?? [] };
}

it(
  "passes every suite that needs a process of its own",
  async () => {
    const results = await Promise.all(SUITES.map(failures_of));

    expect(results).toEqual(SUITES.map(({ path }) => ({ path, exitCode: 0, failures: [] })));
  },
  OWN_PROCESS_SUITES_TIMEOUT_MS,
);
