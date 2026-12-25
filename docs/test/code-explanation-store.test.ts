import { describe, expect, it } from "bun:test";

import { explanationIdPrefix } from "../src/lib/code-explanation-store.js";
import { hashIdentifier } from "../src/lib/hash-identifier.js";

const REPOSITORY_ROOT = new URL("../../", import.meta.url).pathname;
const PAGE = "docs/src/content/docs/start/first-grid.mdx";

describe("explanationIdPrefix", () => {
  it("hashes the document's repository path, not where the checkout is", () => {
    expect(explanationIdPrefix(`${REPOSITORY_ROOT}${PAGE}`)).toBe(
      `sw-explains-${hashIdentifier(PAGE)}`,
    );
  });
});
