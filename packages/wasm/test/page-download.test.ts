import { expect, it } from "bun:test";

it("takes over the engine download a page has started, and downloads its own if that is no good", async () => {
  const probe = new URL("./page-download-probe.ts", import.meta.url).pathname;
  const child = Bun.spawn([process.execPath, probe], { stdout: "pipe", stderr: "pipe" });
  const [stdout, stderr, exitCode] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);
  expect({ stderr, exitCode }).toEqual({ stderr: "", exitCode: 0 });

  expect(JSON.parse(stdout)).toEqual({
    good: ["/engine"],
    // A response can be read once, so a second engine downloads its own.
    secondEngine: ["/engine", "/engine"],
    missing: ["/missing", "/missing"],
    appPage: ["/app-page", "/app-page"],
    cutOff: ["/cut-off", "/cut-off"],
    otherVersion: ["/engine-1", "/engine-2"],
    redirected: ["/latest", "/engine"],
    offline: ["/engine"],
    // The page asked for the first file, and the loader only for the second.
    bundle: ["sheetwrite_wasm_bg.wasm", "rest.wasm"],
  });
});
