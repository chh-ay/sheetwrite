/**
 * Keeps one rule for what a cell shows: `packages/core/src/cell-look.ts` says it is
 * its own format, else its column's. Code that reads a column's `cellStyle` or `numberFormat` itself forgets a part of
 * that rule sooner or later, and then shows, finds or saves another text than the grid paints.
 *
 * The check asks TypeScript which property a name means, so it also finds
 * `const { numberFormat } = columns[3]`. Usage: `bun scripts/check-cell-look.ts`.
 */
import { join, relative, resolve } from "node:path";

import { type Node, SyntaxKind } from "typescript/ast";
import {
  isBindingElement,
  isIdentifier,
  isInterfaceDeclaration,
  isPropertyAccessExpression,
} from "typescript/ast/is";
import type { Project, Symbol } from "typescript/async";
import { createFileSystemLayer } from "typescript/fs";

import { withTypeScriptApi } from "./typescript-api.js";

const ROOT = resolve(import.meta.dirname, "..");
const PACKAGES = ["core", "xlsx"];
const LOOK_FIELDS = new Set(["cellStyle", "numberFormat"]);

/** Code that takes a column in, checks it, builds it or keeps its number in the engine. */
const COLUMN_BUILDERS = new Set([
  "packages/core/src/adapter.ts",
  "packages/core/src/cell-look.ts",
  "packages/core/src/cell-style-validation.ts",
  "packages/core/src/store/style-list.ts",
  "packages/xlsx/src/reader-assembly.ts",
  "packages/xlsx/src/reader-columns.ts",
]);

/** The names in `file` that may mean a look field, each with the node whose type has it. */
function look_names(file: Node): { name: Node; field: string; owner: Node }[] {
  const found: { name: Node; field: string; owner: Node }[] = [];
  const visit = (node: Node): void => {
    if (isPropertyAccessExpression(node) && LOOK_FIELDS.has(node.name.text)) {
      found.push({ name: node.name, field: node.name.text, owner: node.expression });
    }
    if (isBindingElement(node) && node.parent.kind === SyntaxKind.ObjectBindingPattern) {
      const key = node.propertyName ?? node.name;
      if (key && isIdentifier(key) && LOOK_FIELDS.has(key.text)) {
        found.push({ name: key, field: key.text, owner: node.parent });
      }
    }
    node.forEachChild(visit);
  };
  visit(file);
  return found;
}

async function belongs_to_column(symbol: Symbol | undefined, project: Project): Promise<boolean> {
  for (const handle of symbol?.declarations ?? []) {
    const declaration = await handle.resolve(project);
    const owner = declaration?.parent;
    if (owner && isInterfaceDeclaration(owner) && owner.name.text === "Column") return true;
  }
  return false;
}

/** `file:line: text` for each read of a column's look outside `COLUMN_BUILDERS`. */
export async function findColumnReads(
  config: string,
  sources: ReadonlyMap<string, string> = new Map(),
): Promise<string[]> {
  const directory = resolve(config, "..");
  return withTypeScriptApi(`column reads of ${relative(ROOT, config)}`, directory, async (api) => {
    const snapshot = await api.createSnapshot({
      fileSystem: createFileSystemLayer([...sources]),
      openProjects: [config],
    });
    const project = snapshot.getConfiguredProject(config);
    if (!project) throw new Error(`TypeScript did not load ${config}`);

    const found: string[] = [];
    for (const file_name of await project.program.getSourceFileNames()) {
      const path = relative(ROOT, resolve(file_name));
      if (!path.startsWith(relative(ROOT, join(directory, "src"))) || COLUMN_BUILDERS.has(path)) {
        continue;
      }

      const file = await project.program.getSourceFile(file_name);
      if (!file) continue;

      for (const { name, field, owner } of look_names(file)) {
        const type = await project.checker.getNonNullableType(
          await project.checker.getTypeAtLocation(owner),
        );
        const symbol = await project.checker.getPropertyOfType(type, field);
        if (!(await belongs_to_column(symbol, project))) continue;

        const line = file.text.slice(0, name.pos).split("\n").length;
        const text = file.text.split("\n")[line - 1]?.trim() ?? "";
        found.push(`${path}:${line}: ${text}`);
      }
    }
    return found;
  });
}

if (import.meta.main) {
  const configs = PACKAGES.map((name) => join(ROOT, "packages", name, "tsconfig.json"));
  const found = (await Promise.all(configs.map((config) => findColumnReads(config)))).flat();
  if (found.length > 0) {
    console.error(
      `These lines read a column's look themselves. Ask shownFormat or shownNumberFormat (packages/core/src/cell-look.ts):\n${found.join("\n")}`,
    );
    process.exit(1);
  }
}
