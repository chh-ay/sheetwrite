import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * The production docs check runs every browser spec but those tagged
 * `@fixture`: the `/test/` fixture pages they visit exist only in a test build.
 * This check derives the fixture routes from `docs/src/routes/test.*.tsx` and
 * requires the title of every test of a spec that names one to carry the tag, and no other
 * spec to carry it.
 */

const ROOT = fileURLToPath(new URL("../", import.meta.url));
const ROUTES_DIR = join(ROOT, "docs/src/routes");
const SPECS_DIR = join(ROOT, "test/browser");

/** The first path segment under `/test/` of each fixture route file. */
export function fixtureRoutes(routeFiles: readonly string[]): string[] {
  return routeFiles
    .map((file) => /^test\.([^.]+)\./u.exec(file)?.[1])
    .filter((segment): segment is string => segment !== undefined)
    .map((segment) => `/test/${segment}`);
}

/** A problem with a spec's tagging, or undefined when it is tagged right. */
export function specProblem(source: string, routes: readonly string[]): string | undefined {
  const visits = routes.some((route) => new RegExp(`${route}(?![\\w-])`, "u").test(source));
  const tests = source.match(/\btest\(/gu)?.length ?? 0;
  const tagged = source.match(/ @fixture\b/gu)?.length ?? 0;
  if (visits && tagged !== tests) {
    return `visits a /test/ fixture page, so the title of each of its ${tests} test() calls needs @fixture`;
  }
  if (!visits && source.includes("@fixture")) {
    return "is tagged @fixture but visits no /test/ fixture page";
  }
  return undefined;
}

if (import.meta.main) {
  const routes = fixtureRoutes(readdirSync(ROUTES_DIR));
  let failed = false;
  for (const file of readdirSync(SPECS_DIR)
    .filter((name) => name.endsWith(".spec.ts"))
    .sort()) {
    const problem = specProblem(readFileSync(join(SPECS_DIR, file), "utf8"), routes);
    if (problem) {
      console.error(`test/browser/${file} ${problem}`);
      failed = true;
    }
  }
  if (failed) process.exitCode = 1;
}
