import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { brotliDecompressSync } from "node:zlib";

const root = resolve(import.meta.dir, "..");
const workflow = readFileSync(resolve(root, ".github/workflows/ci.yml"), "utf8");

describe("contributor and CI toolchain contract", () => {
  it("rejects the invalid Brotli block switch from CVE-2026-111497", () => {
    // Public Node/Bun regression input; the vulnerable decoder reports -9.
    const invalid = Buffer.from("200010414141fcffff07002228f00b60f7f41f000000", "hex");
    expect(() => brotliDecompressSync(invalid)).toThrow(
      expect.objectContaining({ code: "ERR__ERROR_FORMAT_BLOCK_SWITCH", errno: -17 }),
    );
  });

  it("installs no tool by piping a download into a shell in CI", () => {
    expect(workflow).not.toMatch(/curl[^\n]*\|\s*(?:ba)?sh/);
  });

  it.each(["base", "engine", "wasm"])(
    "versions the crate %s with the npm engine package",
    (folder) => {
      // Changesets edits only package.json; changeset:version copies the version into the crate.
      const { version } = JSON.parse(
        readFileSync(resolve(root, "packages/wasm/package.json"), "utf8"),
      ) as { version: string };
      const crate_entry = `name = "sheetwrite-${folder}"\nversion = "${version}"`;
      expect(readFileSync(resolve(root, `crates/${folder}/Cargo.toml`), "utf8")).toContain(
        crate_entry,
      );
      expect(readFileSync(resolve(root, "Cargo.lock"), "utf8")).toContain(crate_entry);
    },
  );
});
