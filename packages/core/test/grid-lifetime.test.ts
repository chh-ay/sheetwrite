import { expect, it } from "bun:test";

// Objects held by other suites in the shared `bun test` process can keep a
// referent alive, so the collection runs in a fresh process (grid-lifetime-probe.ts).
it("frees destroyed grids and the old document of a live grid after import", async () => {
  const probe = Bun.spawn(
    [
      process.execPath,
      "--preload",
      "./test/test-setup.ts",
      "./packages/core/test/grid-lifetime-probe.ts",
    ],
    { cwd: new URL("../../..", import.meta.url).pathname, stdout: "pipe", stderr: "pipe" },
  );
  const [stdout, stderr, exit_code] = await Promise.all([
    new Response(probe.stdout).text(),
    new Response(probe.stderr).text(),
    probe.exited,
  ]);

  expect(exit_code, `grid lifetime probe failed:\n${stderr}`).toBe(0);
  expect(JSON.parse(stdout.trim())).toEqual({ tracked: 43, retained: [] });
});
