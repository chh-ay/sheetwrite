import { access, readdir, readFile } from "node:fs/promises";
import { join, relative, resolve, sep } from "node:path";

import type { ApiHead } from "../docs/src/lib/api-head.js";
import { isGeneratedContentPath } from "../docs/src/lib/generated-content.js";

export const repositoryRoot = resolve(import.meta.dir, "..");
export const contentRoot = join(repositoryRoot, "docs/src/content/docs");
export const generatedDataRoot = join(repositoryRoot, "docs/src/generated");
export const generatedManifestPath = join(generatedDataRoot, "public-api.json");
export const docsContractPath = join(generatedDataRoot, "docs-contract.json");

/**
 * Public files the docs generator owns: the changelog feed. `.gitignore` lists
 * the same directories, and the generator removes a file once nothing produces it.
 */
export const generatedPublicRoots = [
  join(repositoryRoot, "docs/public/changelog"),
  // The docs pages' Markdown copies (scripts/docs-llms.ts).
  join(repositoryRoot, "docs/public/docs"),
] as const;

/**
 * Whether the docs generator owns the content page at this absolute path
 * (see docs/src/lib/generated-content.ts).
 */
export function isGeneratedContent(path: string): boolean {
  return isGeneratedContentPath(posix(relative(contentRoot, path)));
}

export const MIGRATION_ROUTES = {
  "docs/README.md": "/docs/start/installation/",
  "docs/getting-started.md": "/docs/start/installation/",
  "docs/concepts.md": "/docs/concepts/runtime-ownership/",
  "docs/configuration.md": "/docs/features/grid/options-and-presentation/",
  "docs/framework-integration.md": "/docs/frameworks/lifecycle/",
  "docs/interaction.md": "/docs/features/grid/selection-and-keyboard/",
  "docs/data-operations.md": "/docs/features/data/data-operations/",
  "docs/formulas.md": "/docs/features/formulas/authoring-and-references/",
  "docs/collaboration.md": "/docs/features/collaboration/",
  "docs/worker-rendering.md": "/docs/features/worker-rendering/",
  "docs/styling.md": "/docs/features/formatting/styles/",
  "docs/accessibility.md": "/docs/features/accessibility/",
} as const;

export const PACKAGE_DIRECTORIES: Readonly<Record<string, string>> = {
  "@sheetwrite/charts": "packages/charts",
  "@sheetwrite/core": "packages/core",
  "@sheetwrite/formula-assist": "packages/formula-assist",
  "@sheetwrite/queries": "packages/queries",
  "@sheetwrite/react": "packages/react",
  "@sheetwrite/svelte": "packages/svelte",
  "@sheetwrite/vue": "packages/vue",
  "@sheetwrite/wasm": "packages/wasm",
  "@sheetwrite/xlsx": "packages/xlsx",
};

export const REQUIRED_SEARCH_TARGETS = [
  { term: "rendererKind", packageName: "@sheetwrite/core", subpath: ".", owner: "Grid" },
  {
    term: "onGridChange",
    packageName: "@sheetwrite/core",
    subpath: "./adapter",
    owner: "GridAdapterEventHandlers",
  },
  { term: "applyTransaction", packageName: "@sheetwrite/core", subpath: ".", owner: "Grid" },
  { term: "getCellAtPoint", packageName: "@sheetwrite/core", subpath: ".", owner: "Grid" },
] as const;

export interface ExpectedFile {
  path: string;
  content: string;
}

export interface MarkdownDocument {
  path: string;
  content: string;
}

/** Every Markdown page under `root`, by path. */
export async function markdownDocuments(root: string): Promise<MarkdownDocument[]> {
  const documents: MarkdownDocument[] = [];
  const visit = async (directory: string): Promise<void> => {
    for (const entry of await readdir(directory, { withFileTypes: true })) {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) await visit(path);
      else if (entry.isFile() && /\.mdx?$/.test(entry.name)) {
        documents.push({ path, content: await readFile(path, "utf8") });
      }
    }
  };
  await visit(root);
  return documents.sort((left, right) => left.path.localeCompare(right.path));
}

export interface Fence {
  language: string;
  meta: string;
  code: string;
  line: number;
}

export function posix(path: string): string {
  return path.split(sep).join("/");
}

export async function exists(path: string): Promise<boolean> {
  try {
    await access(path);
    return true;
  } catch {
    return false;
  }
}

export function stableJson(value: unknown): string {
  return `${JSON.stringify(value, null, 2)}\n`;
}

/**
 * The YAML frontmatter that starts a generated docs page. Symbol pages add
 * their declaration `kind`, which the page title shows as a chip.
 */
/**
 * A generated page's frontmatter. `kind` names an API symbol's declaration
 * kind; `symbols` counts an entry point's exported symbols, so the page can
 * render its symbol filter on the server.
 */
export function frontmatter(
  title: string,
  description: string,
  details: { kind?: string; symbols?: number; headTitle?: string; api?: ApiHead } = {},
): string {
  const { kind, symbols, headTitle: head_title, api } = details;
  const head_title_line =
    head_title === undefined ? "" : `headTitle: ${JSON.stringify(head_title)}\n`;
  const kind_line = kind === undefined ? "" : `kind: ${JSON.stringify(kind)}\n`;
  const symbols_line = symbols === undefined ? "" : `symbols: ${symbols}\n`;
  // JSON is YAML, too.
  const api_line = api === undefined ? "" : `api: ${JSON.stringify(api)}\n`;
  return `---\ntitle: ${JSON.stringify(title)}\n${head_title_line}description: ${JSON.stringify(description)}\n${kind_line}${symbols_line}${api_line}---\n\n`;
}
