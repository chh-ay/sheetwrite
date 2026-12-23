import { expect, it } from "bun:test";

/** The notes of a page in state `ready_state`, whose bundler set `NODE_ENV`. */
async function notes_of(NODE_ENV: string, ready_state: string, start = ""): Promise<string[]> {
  const probe = new URL("./late-download-probe.ts", import.meta.url).pathname;
  const child = Bun.spawn([process.execPath, probe, ready_state, start], {
    env: { ...process.env, NODE_ENV },
    stdout: "pipe",
    stderr: "inherit",
  });
  const text = await new Response(child.stdout).text();
  expect(await child.exited).toBe(0);

  return JSON.parse(text);
}

it("tells a developer once that a page which starts with a sheet could load it sooner", async () => {
  const [development, with_script, with_bytes, opened_later, production] = await Promise.all([
    notes_of("development", "interactive"),
    notes_of("development", "interactive", "early"),
    notes_of("development", "interactive", "bytes"),
    notes_of("development", "complete"),
    notes_of("production", "interactive"),
  ]);

  expect(development).toEqual([expect.stringContaining("/docs/start/first-load/")]);
  expect({ with_script, with_bytes, opened_later, production }).toEqual({
    with_script: [],
    with_bytes: [],
    opened_later: [],
    production: [],
  });
});
