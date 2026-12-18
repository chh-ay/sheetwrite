import { describe, expect, it } from "bun:test";

import { createActionGuard } from "../src/lib/action-guard.js";

describe("createActionGuard", () => {
  it("runs only the last choice made while an action runs, once it ends", async () => {
    const guard = createActionGuard(() => undefined);
    const ran: string[] = [];
    const first = Promise.withResolvers<void>();
    const failure = () => "failed";

    const running = guard.run(() => first.promise, failure);
    const repeat = guard.run(() => ran.push("repeat"), failure);
    const replaced = guard.runLatest(() => ran.push("replaced"), failure);
    const latest = guard.runLatest(() => ran.push("latest"), failure);
    expect(await repeat).toBe(false);
    expect(await replaced).toBe(false);
    expect(ran).toEqual([]);

    first.resolve();
    expect(await running).toBe(true);
    expect(await latest).toBe(true);
    expect(ran).toEqual(["latest"]);
    expect(guard.state.pending).toBe(false);
  });

  it("runs a waiting choice after the running action fails", async () => {
    const guard = createActionGuard(() => undefined);
    const ran: string[] = [];
    const first = Promise.withResolvers<void>();

    const running = guard.run(
      () => first.promise,
      () => "the first failed",
    );
    const choice = guard.runLatest(
      () => ran.push("choice"),
      () => "the choice failed",
    );
    first.reject(new Error("boom"));
    expect(await running).toBe(false);
    expect(await choice).toBe(true);
    expect(ran).toEqual(["choice"]);
  });
});
