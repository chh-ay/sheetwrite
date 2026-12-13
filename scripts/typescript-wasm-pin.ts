import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * The docs playground's "Check types" fetches TypeScript's compiler
 * (`tsc.wasm`) from unpkg instead of deploying it, pinned by version and
 * checked with Subresource Integrity. The pin
 * (`docs/src/playground/typescript-wasm.json`) comes from the
 * `@typescript/typescript-wasip1-wasm` that docs installs, so the compiler the
 * page fetches is the one its worker was built and tested with.
 *
 *   bun scripts/typescript-wasm-pin.ts           write the pin from the installed package
 *   bun scripts/typescript-wasm-pin.ts --check   fail when the pin and the installed package differ
 */
const PACKAGE = "@typescript/typescript-wasip1-wasm";
const PACKAGE_ROOT = `${dirname(
  Bun.resolveSync(`${PACKAGE}/package.json`, fileURLToPath(new URL("../docs/", import.meta.url))),
)}/`;
const PIN_PATH = fileURLToPath(
  new URL("../docs/src/playground/typescript-wasm.json", import.meta.url),
);

interface Pin {
  readonly version: string;
  readonly url: string;
  readonly integrity: string;
}

async function installed_pin(): Promise<Pin> {
  const manifest = JSON.parse(await readFile(`${PACKAGE_ROOT}package.json`, "utf8")) as {
    version: string;
  };
  const wasm = await readFile(`${PACKAGE_ROOT}lib/tsc.wasm`);
  return {
    version: manifest.version,
    url: `https://unpkg.com/${PACKAGE}@${manifest.version}/lib/tsc.wasm`,
    integrity: `sha384-${createHash("sha384").update(wasm).digest("base64")}`,
  };
}

const expected = await installed_pin();
if (process.argv.includes("--check")) {
  const pinned = JSON.parse(await readFile(PIN_PATH, "utf8")) as Pin;
  const stale = (["version", "url", "integrity"] as const).filter(
    (key) => pinned[key] !== expected[key],
  );
  if (stale.length > 0) {
    console.error(
      `docs/src/playground/typescript-wasm.json differs from the installed ${PACKAGE} ${expected.version} in ${stale.join(", ")}; run \`bun scripts/typescript-wasm-pin.ts\``,
    );
    process.exit(1);
  }
} else {
  await writeFile(PIN_PATH, `${JSON.stringify(expected, null, 2)}\n`);
}
