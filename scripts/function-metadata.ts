/**
 * Writes `packages/core/src/generated/function-metadata.ts`, the built-in
 * function table core loads for `listFunctions()`, formula help and Explain
 * Formula. The core build, typecheck and unit tests run this first, so the
 * table always matches the formula contract inventory and the engine source.
 */
import { join, resolve } from "node:path";

import {
  loadFormulaContractInventory,
  loadFormulaReferenceEntries,
  renderFunctionMetadata,
} from "./formula-docs.js";
import { readFunctionDeclarations } from "./function-declarations.js";
import { writeIfChanged } from "./script-io.js";

/** Repository-relative path of the generated table. */
const FUNCTION_METADATA_PATH = "packages/core/src/generated/function-metadata.ts";

export async function engineVolatileFunctions(repositoryRoot: string): Promise<Set<string>> {
  const declarations = await readFunctionDeclarations(repositoryRoot);
  return new Set(declarations.flatMap(({ name, volatile }) => (volatile ? name : [])));
}

/** Renders the table from the formula contract inventory, the engine's volatile functions and Excel's syntax lines. */
async function render_function_metadata_module(repository_root: string): Promise<string> {
  const [inventory, volatile_names, reference] = await Promise.all([
    loadFormulaContractInventory(repository_root),
    engineVolatileFunctions(repository_root),
    loadFormulaReferenceEntries(repository_root),
  ]);
  return renderFunctionMetadata(inventory, volatile_names, reference);
}

/** Writes the table unless it is already current. */
export async function generateFunctionMetadata(repositoryRoot: string): Promise<void> {
  await writeIfChanged(
    join(repositoryRoot, FUNCTION_METADATA_PATH),
    await render_function_metadata_module(repositoryRoot),
  );
}

if (import.meta.main) {
  await generateFunctionMetadata(resolve(import.meta.dir, ".."));
}
