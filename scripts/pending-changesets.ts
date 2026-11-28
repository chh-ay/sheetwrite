/**
 * `bun scripts/pending-changesets.ts`, from the checkout root: fails when
 * `.changeset/` holds a changeset that releases a package, so the docs deploy
 * refuses a commit whose packages are newer than npm's. An empty changeset
 * (`---\n---`) releases nothing and does not block.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { changesetFiles, changesetPackages } from "./changeset-ci.js";

// The checkout the workflow runs in, not this file's directory: the guard
// test runs this script in a temporary repository.
const checkout_root = process.cwd();
const pending = changesetFiles(checkout_root).filter(
  (file) =>
    changesetPackages(readFileSync(resolve(checkout_root, ".changeset", file), "utf8")).length > 0,
);

if (pending.length > 0) {
  // `%0A` is a line break inside a workflow command.
  console.error(`::error::Unreleased changesets at this commit:%0A${pending.join("%0A")}`);
  process.exit(1);
}
