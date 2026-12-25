import { afterEach, describe, expect, it } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  capturePublishedRelease,
  ENGINE_FIRST_LOAD_FILES,
  engineBudgetFailures,
  leakedLazyAssets,
  measureEngineModules,
} from "./size-report.js";

it("finds a lazy file that a page loads at once", () => {
  const asset = (path: string, ...roles: string[]) => ({
    path,
    kind: "javascript" as const,
    roles,
  });
  const assets = [
    asset("main.js", "core-initial", "react-initial"),
    asset("ribbon.js", "chrome-async"),
    asset("xlsx.js", "core-initial", "xlsx-async"),
  ];
  expect(leakedLazyAssets({ bundler: "vite", assets })).toEqual(["xlsx.js"]);
});

describe("published release capture", () => {
  const metadata = (url: string) => {
    const version = "1.2.3";
    return Response.json({
      version,
      dist: { fileCount: 3, tarball: `${url}.tgz`, unpackedSize: 30 },
    });
  };

  it("waits for a newly published tarball", async () => {
    let missing_tarballs = 2;
    const waits: number[] = [];
    const release = await capturePublishedRelease("1.2.3", {
      fetch: async (url) => {
        if (!url.endsWith(".tgz")) return metadata(url);
        if (missing_tarballs > 0) {
          missing_tarballs -= 1;
          return new Response("", { status: 404 });
        }
        return new Response(new Uint8Array(5));
      },
      sleep: async (milliseconds) => {
        waits.push(milliseconds);
      },
      log: () => {},
    });
    expect(waits).toEqual([10_000, 20_000]);
    expect(release.metrics["package.@sheetwrite/wasm.tarballBytes"]?.actual).toBe(5);
  });

  it("fails when the version stays missing", async () => {
    const waits: number[] = [];
    const capture = capturePublishedRelease("1.2.3", {
      fetch: async () => new Response("", { status: 404 }),
      sleep: async (milliseconds) => {
        waits.push(milliseconds);
      },
      log: () => {},
    });
    await expect(capture).rejects.toThrow("Published package not found");
    expect(waits.reduce((total, wait) => total + wait, 0)).toBeLessThanOrEqual(600_000);
    expect(waits.length).toBeGreaterThan(5);
  });

  it("fails at once on other statuses", async () => {
    const capture = capturePublishedRelease("1.2.3", {
      fetch: async () => new Response("", { status: 500 }),
      sleep: async () => {
        throw new Error("should not wait");
      },
      log: () => {},
    });
    await expect(capture).rejects.toThrow("Published package not found");
  });
});

describe("engine module budgets", () => {
  const roots: string[] = [];
  afterEach(async () => {
    await Promise.all(roots.splice(0).map((root) => rm(root, { recursive: true, force: true })));
  });

  /** An unpacked engine package with the primary, the first-load glue and two families. */
  async function engine_package(): Promise<string> {
    const root = await mkdtemp(join(tmpdir(), "sheetwrite-engine-budgets-"));
    roots.push(root);
    await mkdir(join(root, "pkg/families"), { recursive: true });
    for (const path of [
      ...ENGINE_FIRST_LOAD_FILES,
      "pkg/families/lambda.wasm",
      "pkg/families/text.wasm",
    ]) {
      await writeFile(join(root, path), path.repeat(40));
    }
    return root;
  }

  it("budgets the primary, each family and the first load, and fails the module over its budget", async () => {
    const root = await engine_package();
    const roomy = 1_000_000;
    const engine = await measureEngineModules(root, {
      firstLoadBrotliBytes: roomy,
      modules: { primary: roomy, lambda: roomy, text: 1 },
    });

    expect(engine.modules.map((entry) => [entry.name, entry.path])).toEqual([
      ["primary", "pkg/sheetwrite_wasm_bg.wasm"],
      ["lambda", "pkg/families/lambda.wasm"],
      ["text", "pkg/families/text.wasm"],
    ]);
    expect(engineBudgetFailures(engine)).toEqual([
      expect.stringMatching(/^Engine text is \d+ Brotli bytes, over its budget of 1$/),
    ]);
    const exact = { ...engine.firstLoad, budgetBytes: engine.firstLoad.brotliBytes };
    expect(engineBudgetFailures({ modules: [], firstLoad: exact })).toEqual([]);
    expect(
      engineBudgetFailures({
        modules: [],
        firstLoad: { ...exact, budgetBytes: exact.brotliBytes - 1 },
      }),
    ).toEqual([expect.stringContaining("Engine first load")]);
  });

  it("rejects a family without a budget and a budget without a family", async () => {
    const root = await engine_package();
    const measure = measureEngineModules(root, {
      firstLoadBrotliBytes: 1,
      modules: { primary: 1, lambda: 1, pivot: 1 },
    });

    await expect(measure).rejects.toThrow("no budget: text; no module: pivot");
  });
});
