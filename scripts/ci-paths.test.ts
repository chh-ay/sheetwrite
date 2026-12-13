import { describe, expect, it } from "bun:test";

import { requiresDocumentationBuild } from "./ci-paths.js";

describe("documentation CI path classification", () => {
  it("takes the expensive lane for mixed, unknown, and empty change sets", () => {
    expect(requiresDocumentationBuild(["README.md", "docs/src/router.tsx"])).toBeTrue();
    expect(requiresDocumentationBuild(["new-subsystem/config.json"])).toBeTrue();
    expect(requiresDocumentationBuild([])).toBeTrue();
  });

  it("skips the documentation build for Rust integration test changes only", () => {
    expect(
      requiresDocumentationBuild([
        "crates/engine/tests/allocation.rs",
        "crates/queries/tests/execution.rs",
      ]),
    ).toBeFalse();
    expect(requiresDocumentationBuild(["crates/engine/src/tests/formulas_e2e.rs"])).toBeTrue();
  });
});
