import { readdir, readFile } from "node:fs/promises";
import { basename, dirname, join, sep } from "node:path";

import { formatTokens } from "../docs/src/lib/grid-result.js";
import {
  AUTHORED_NAVIGATION,
  type NavigationItem,
  type NavigationSection,
  navigationPages,
} from "../docs/src/lib/navigation.js";
import { sectionCardsMarkdown } from "../docs/src/lib/section-cards.js";
import { markdownTwinPath, SITE_URL } from "../docs/src/lib/seo.js";
import { entryLabel, entrySlug, routeForContentPath } from "./docs-paths.js";
import { fenceBlocks } from "./markdown-fences.js";
import type { ApiEntryPoint, ApiExport, ApiPackage, PublicApiManifest } from "./public-api.js";

/**
 * Plain-text documentation endpoints for AI agents:
 *
 * - `llms.txt` is the curated, task-based index an agent reads first.
 * - `llms-full.txt` is the readable text of every authored guide plus every
 *   public API declaration, so an agent can answer without parsing site HTML.
 * - Every docs page has a Markdown copy beside its HTML (`markdownTwinPath`),
 *   the same readable text for that one page; the index links these copies.
 *
 * Both files come from the authored Markdown/MDX under
 * `docs/src/content/docs` and from the compiler-verified public API manifest.
 * Presentation markup, copy controls, and page metadata are never copied
 * through: API declarations come from the manifest, and the generator-owned
 * pages (API reference pages, formula/compatibility tables, the performance
 * evidence page) are linked from the index, through their Markdown copies,
 * instead of being repeated in the full text. The caller passes its in-memory generated file list, which is the
 * authoritative set of generator-owned pages, so this module never guesses
 * which page the generator owns and never reads a stale generated page.
 */
const LLMS_SITE_BASE = SITE_URL;
const LLMS_INDEX_PATH = "docs/public/llms.txt";
export const LLMS_FULL_PATH = "docs/public/llms-full.txt";
/** The Markdown copies go under the site's public folder, at each page's address. */
export const MARKDOWN_TWIN_ROOT = "docs/public";
const FORMULA_TABLE_ROOT = "docs/src/generated/formula-tables";

const content_root = "docs/src/content/docs";

/** One generated endpoint: the absolute path to write and the exact bytes it must hold. */
export interface LlmsFile {
  readonly path: string;
  readonly content: string;
}

/** An expected generated file from `scripts/docs.ts`; the content is optional. */
export interface LlmsGeneratedFile {
  readonly path: string;
  readonly content?: string;
}

const SITE_SUMMARY =
  "Sheetwrite is an Excel-compatible spreadsheet for web apps, not a data grid with formulas added on: a formula engine checked against Excel, a deep XLSX round trip, pivot tables, the data model with DAX measures, charts and dashboards, a canvas grid for millions of rows, collaboration and version history. It runs headless in Node, Deno, Bun and Cloudflare Workers, has React, Vue and Svelte adapters, and is MIT licensed.";

/** What an agent needs before it can pick an entry point without inventing one. */
const AGENT_WORKFLOW: readonly string[] = [
  "Choose one base package for your framework: `@sheetwrite/core` for vanilla, or `@sheetwrite/react`, `@sheetwrite/vue`, or `@sheetwrite/svelte`. Adapters bring core and the WebAssembly engine transitively and expose a package-local `styles.css`. Add optional feature packages, such as `@sheetwrite/xlsx`, only when the relevant guide requires them.",
  "Initialize the runtime before mounting a grid. The imperative core awaits `initSheetwrite()` once per document; framework components initialize WebAssembly automatically after client mount, so server-rendered hosts need a client-only boundary.",
  'Check the runtime floor (Installation › Supported browsers): Chrome and Edge 140, Firefox 133, Safari 18.2, Node 26.15.1, Bun 1.4.5. On an older runtime `initSheetwrite()` rejects, before it downloads the engine, with a `SheetwriteError` whose `code` is `"unsupported-runtime"`; retrying does not help, so show the supported versions instead.',
  'On Cloudflare Workers, and in Node 26, Deno 2 and Bun when every family should be compiled up front, start the engine with `import { engineModules } from "@sheetwrite/wasm/modules"` and `await initSheetwrite({ source: engineModules })`; no `.wasm` file is fetched. `bun build --compile` embeds every `.wasm` file, so the executable runs without Bun or `node_modules`. Browsers and bundlers use the default start.',
  "The `.wasm` files have their own subpaths: `@sheetwrite/wasm/engine.wasm`, `@sheetwrite/wasm/families/<name>.wasm`, `@sheetwrite/wasm/history.wasm` and `@sheetwrite/queries/wasm`. The 0.7 paths `@sheetwrite/wasm/wasm` and `@sheetwrite/wasm/history/wasm` are gone (Upgrade to 0.8.0).",
  'Every function, pivot table and data model computes with the one engine, `@sheetwrite/wasm`. Its function families load on demand: a formula whose family has not arrived shows `#GETTING_DATA` and recalculates when it does. To load families up front, use `await createGrid(host, { workbook, engine: { preload: "all" } })`, or without a grid `await initSheetwrite({ preload: "all" })`, or `await loadEngineFamilies(["finance"])`. Read Formulas that load on demand and Formula functions before you use a function.',
  "Formulas follow the documented Excel rules, not assumptions: `OFFSET`, `INDIRECT`, `RAND`, `RANDBETWEEN`, `TODAY` and `NOW` are volatile and recalculate after each edit; space is the intersection operator, a parenthesized comma list is a union, and `Jan:Mar!B2` is a 3-D reference; a circular reference shows 0, as in Excel, unless the workbook turns on iterative calculation, a document setting that snapshots and XLSX files keep.",
  "The built-in toolbar and ribbon are opt-in: `config` shows the toolbar and `config: { ribbon: true }` shows the Excel-style ribbon. XLSX import and export need `@sheetwrite/xlsx` and `initSheetwrite({ addons: [xlsxAddon()] })`; workbook import keeps parts Sheetwrite does not model and writes them back on save.",
  'Links open as in Excel: the default `hyperlinkActivation: "open"` opens an `https:` or `mailto:` link in a new tab with `noopener,noreferrer` and goes to a link into the workbook; no other scheme is ever opened. `preventDefault()` on the `hyperlink-activate` event stops it, and `"event-only"`, `"internal-navigation"` or `"disabled"` change it.',
  "Your app owns the document. Sheetwrite never changes your own row objects, so read Runtime ownership and Grid lifecycle before choosing between `defaultRows` and an explicit `workbook` plus `data` or `datasource`.",
  "The framework components report each new grid as `{ grid, generation, reason }`, with reason `initial`, `input-reset` or `renderer-reset`; changing a prop that resets the grid creates a new one. Destroy the grid when its element leaves the page.",
  "`Grid` and `SheetwriteStore` are `Disposable`: in a scope that owns one, declare it with `using` (`using store = new SheetwriteStore(workbook, options)`) and it is freed at the end of the scope, also when the scope throws.",
  "To read resolved values without loading a whole range into arrays, iterate `store.cellValues(range)`: it yields `{ row, col, value }` row by row, reads 4,096 rows at a time, and stops reading once `.filter()`, `.map()` or `.take()` have enough. For a full read into arrays, `getDataWindow` is faster.",
  'A grid in a shadow root needs the stylesheet adopted by that root: `import sheetwrite from "@sheetwrite/core/styles.css" with { type: "css" }` gives a `CSSStyleSheet` for `root.adoptedStyleSheets` (Styles and themes). Where CSS module scripts are not supported, add a `<link rel="stylesheet">` inside the root.',
  "Verify every symbol, option, event, and error code against the public API declarations in `llms-full.txt` or the generated API pages before using it. Anything absent from those declarations is not public API.",
  "Recover through typed errors with stable codes (Error handling), and read Compatibility and limits before claiming Excel, Google Sheets, LibreOffice, or OpenFormula parity.",
];

interface AuthoredDocument {
  readonly route: string;
  readonly title: string;
  readonly description: string;
  readonly body: string;
}

interface GeneratedPage {
  readonly route: string;
  readonly title: string;
  readonly description: string;
}

interface GeneratedInventory {
  readonly indexPage: GeneratedPage | undefined;
  readonly pages: readonly GeneratedPage[];
}

/** Both endpoints and every page's Markdown copy, exactly as the docs pipeline must write them. */
export async function expectedLlmsFiles(
  manifest: PublicApiManifest,
  repositoryRoot: string,
  generatedFiles: readonly LlmsGeneratedFile[],
): Promise<LlmsFile[]> {
  const inventory = await generated_inventory(repositoryRoot, generatedFiles);
  const documents = in_navigation_order(await authored_documents(repositoryRoot, generatedFiles));
  const version = await release_versions(manifest, repositoryRoot);
  return [
    {
      path: join(repositoryRoot, LLMS_INDEX_PATH),
      content: render_index(manifest, documents, inventory, version),
    },
    {
      path: join(repositoryRoot, LLMS_FULL_PATH),
      content: render_full_text(manifest, documents, version),
    },
    ...(await markdown_twins(repositoryRoot, documents, generatedFiles)),
  ];
}

function twin_url(route: string): string {
  return site_url(markdownTwinPath(route));
}

/** The Markdown copy of every docs page, authored and generated. */
async function markdown_twins(
  repository_root: string,
  documents: readonly AuthoredDocument[],
  generated_files: readonly LlmsGeneratedFile[],
): Promise<LlmsFile[]> {
  const document_root = join(repository_root, content_root);
  const table_root = join(repository_root, FORMULA_TABLE_ROOT);
  const tables = new Map(
    generated_files.flatMap((file) =>
      file.path.startsWith(`${table_root}${sep}`) && file.content !== undefined
        ? [[basename(file.path, ".html"), file.content] as const]
        : [],
    ),
  );
  const generated_pages = await Promise.all(
    generated_files
      .filter((file) => file.path.startsWith(`${document_root}${sep}`) && /\.mdx?$/.test(file.path))
      .map(async (file): Promise<AuthoredDocument> => {
        const { data, body } = parse_frontmatter(
          file.content ?? (await readFile(file.path, "utf8")),
        );
        const route = routeForContentPath(document_root, file.path);
        return {
          route,
          title: data.get("title") ?? route,
          description: data.get("description") ?? "",
          body,
        };
      }),
  );
  const pages = [...documents, ...generated_pages];
  const descriptions = new Map(pages.map((page) => [page.route, page.description]));
  return pages.map((page) => ({
    path: join(repository_root, MARKDOWN_TWIN_ROOT, markdownTwinPath(page.route)),
    content: render_twin(page, descriptions, tables),
  }));
}

/** One page's Markdown copy: its title, description, web address and readable text. */
function render_twin(
  page: AuthoredDocument,
  descriptions: ReadonlyMap<string, string>,
  tables: ReadonlyMap<string, string>,
): string {
  const body = page.body
    .replace(/<div class="sw-section-cards"><\/div>/g, () =>
      sectionCardsMarkdown(page.route, (href) => descriptions.get(href), site_url),
    )
    .replace(
      /<FormulaReference family="([^"]+)">\s*<\/FormulaReference>/g,
      (match, family: string) => {
        const table = tables.get(family);
        return table === undefined ? match : formula_table_markdown(table);
      },
    );
  return [
    `# ${page.title}`,
    "",
    ...(page.description.length === 0 ? [] : [`> ${page.description}`, ""]),
    `Web page: ${site_url(page.route)}`,
    "",
    convert_document_body(body),
    "",
  ].join("\n");
}

const TABLE_ROW = /<tr\b[^>]*>([\s\S]*?)<\/tr>/g;
const TABLE_CELL = /<td\b[^>]*>([\s\S]*?)<\/td>/g;
const INDEX_ITEM =
  /<li data-formula-name="[^"]*"><a href="([^"]+)">([^<]+)<\/a><span>([\s\S]*?)<\/span><\/li>/g;

/** Markup as text, without the spaces `strip_tags` puts where tags were. */
function tag_free(markup: string): string {
  return plain_text(markup.replace(/<[^>]*>/g, ""));
}

/**
 * A formula table (a family's functions, or the A to Z index) as a Markdown
 * list: each function's syntax or name, linked to its page, and what it does.
 */
function formula_table_markdown(table_html: string): string {
  const items: string[] = [];
  for (const [, row = ""] of table_html.matchAll(TABLE_ROW)) {
    const [syntax_cell = "", summary_cell = ""] = [...row.matchAll(TABLE_CELL)].map(
      ([, cell = ""]) => cell,
    );
    const syntax = /<code\b[^>]*>([\s\S]*?)<\/code>/.exec(syntax_cell)?.[1];
    const href = /<a href="([^"]+)"/.exec(syntax_cell)?.[1];
    if (syntax === undefined || href === undefined) continue;
    items.push(`- [\`${tag_free(syntax)}\`](${absolute_url(href)}): ${tag_free(summary_cell)}`);
  }
  for (const [, href = "", name = "", summary = ""] of table_html.matchAll(INDEX_ITEM)) {
    items.push(`- [${tag_free(name)}](${absolute_url(href)}): ${tag_free(summary)}`);
  }
  return items.join("\n");
}

function site_url(route: string): string {
  return `${LLMS_SITE_BASE}${route}`;
}

function absolute_url(url: string): string {
  return url.startsWith("/") ? site_url(url) : url;
}

function unquote(value: string): string {
  const match = /^(["'])(.*)\1$/.exec(value);
  return match?.[2] ?? value;
}

function parse_frontmatter(source: string): { data: ReadonlyMap<string, string>; body: string } {
  if (!source.startsWith("---\n")) return { data: new Map(), body: source };
  const end = source.indexOf("\n---", 3);
  if (end === -1) return { data: new Map(), body: source };
  const data = new Map<string, string>();
  for (const line of source.slice(4, end).split("\n")) {
    const match = /^([A-Za-z][A-Za-z0-9_-]*):\s*(.*)$/.exec(line);
    if (match === null) continue;
    const [, key, raw_value] = match;
    if (key !== undefined && raw_value !== undefined) data.set(key, unquote(raw_value.trim()));
  }
  return { data, body: source.slice(end + 4).replace(/^\n/, "") };
}

/**
 * Split the generator's expected files into the pages the index links as HTML
 * (generated reference material) and the API index page. Entry and symbol pages
 * are skipped: their declarations are reproduced from the manifest instead.
 * Function pages are skipped too: each family page lists its functions.
 */
async function generated_inventory(
  repository_root: string,
  generated_files: readonly LlmsGeneratedFile[],
): Promise<GeneratedInventory> {
  const document_root = join(repository_root, content_root);
  const api_root = join(document_root, "api");
  const api_index_path = join(api_root, "index.md");
  // A function's page sits in its family's folder; the family page, listed, links each one.
  const function_page_roots = join(document_root, "reference", "formula-functions");
  const pages: GeneratedPage[] = [];
  let index_page: GeneratedPage | undefined;
  for (const file of generated_files) {
    if (!file.path.startsWith(`${document_root}${sep}`) || !/\.mdx?$/.test(file.path)) continue;
    if (file.path !== api_index_path && file.path.startsWith(`${api_root}${sep}`)) continue;
    if (dirname(file.path).startsWith(`${function_page_roots}${sep}`)) continue;
    const page = await generated_page(repository_root, file);
    if (file.path === api_index_path) index_page = page;
    else pages.push(page);
  }
  pages.sort((left, right) => left.route.localeCompare(right.route));
  return { indexPage: index_page, pages };
}

async function generated_page(
  repository_root: string,
  file: LlmsGeneratedFile,
): Promise<GeneratedPage> {
  const { data } = parse_frontmatter(file.content ?? (await readFile(file.path, "utf8")));
  const route = routeForContentPath(join(repository_root, content_root), file.path);
  return { route, title: data.get("title") ?? route, description: data.get("description") ?? "" };
}

/**
 * Authored pages in sidebar reading order (depth-first); pages the sidebar
 * does not list follow in route order.
 */
function in_navigation_order<T extends { readonly route: string }>(
  documents: readonly T[],
  sections: readonly NavigationSection[] = AUTHORED_NAVIGATION,
): T[] {
  const order = new Map(
    navigationPages(sections.flatMap((section) => section.items)).map(
      (page, index) => [page.href, index] as const,
    ),
  );
  const rank = (document: T): number => order.get(document.route) ?? order.size;
  return [...documents].sort(
    (left, right) => rank(left) - rank(right) || left.route.localeCompare(right.route),
  );
}

/** Every content page the generator does not own, in route order. */
async function authored_documents(
  repository_root: string,
  generated_files: readonly LlmsGeneratedFile[],
): Promise<AuthoredDocument[]> {
  const document_root = join(repository_root, content_root);
  const api_root = join(document_root, "api");
  const generated = new Set(generated_files.map((file) => file.path));
  const documents: AuthoredDocument[] = [];
  const visit = async (directory: string): Promise<void> => {
    for (const entry of await readdir(directory, { withFileTypes: true })) {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) {
        // The API subtree is generated whole; a page left behind by a removed
        // symbol is still generated content, not an authored guide.
        if (path === api_root) continue;
        await visit(path);
        continue;
      }
      if (!entry.isFile() || !/\.mdx?$/.test(entry.name) || generated.has(path)) continue;
      const route = routeForContentPath(document_root, path);
      const { data, body } = parse_frontmatter(await readFile(path, "utf8"));
      documents.push({
        route,
        title: data.get("title") ?? route,
        description: data.get("description") ?? first_paragraph(body),
        body,
      });
    }
  };
  await visit(document_root);
  return documents.sort((left, right) => left.route.localeCompare(right.route));
}

/** Guides without a frontmatter description fall back to their opening sentence. */
function first_paragraph(body: string): string {
  for (const line of body.split("\n")) {
    const trimmed = line.trim();
    if (trimmed.length === 0 || /^[#|<`\-*_>]|\]/u.test(trimmed)) continue;
    return truncate(plain_text(trimmed), 200);
  }
  return "";
}

function truncate(value: string, limit: number): string {
  return value.length <= limit ? value : `${value.slice(0, limit - 1).trimEnd()}…`;
}

async function release_versions(
  manifest: PublicApiManifest,
  repository_root: string,
): Promise<string> {
  const versions = new Set<string>();
  for (const pkg of manifest.packages) {
    const directory = pkg.name.replace(/^@[^/]+\//, "");
    try {
      const parsed: unknown = JSON.parse(
        await readFile(join(repository_root, "packages", directory, "package.json"), "utf8"),
      );
      const version = Reflect.get(parsed as object, "version");
      if (typeof version === "string") versions.add(version);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
      // A workspace without a local manifest has no version to report.
    }
  }
  return [...versions].sort().join(", ");
}

function render_index(
  manifest: PublicApiManifest,
  documents: readonly AuthoredDocument[],
  inventory: GeneratedInventory,
  version: string,
): string {
  const by_route = new Map(documents.map((document) => [document.route, document]));
  const lines: string[] = ["# Sheetwrite", "", `> ${SITE_SUMMARY}`, ""];
  const release = version.length === 0 ? "" : ` at version ${version}`;
  lines.push(
    `Sheetwrite packages are released together${release}. This index is generated from the repository documentation and the compiler-verified public API manifest.`,
    "",
    "## Full text",
    "",
    `- [llms-full.txt](${site_url("/llms-full.txt")}): every authored guide plus every public API declaration in one plain-text file. Fetch this when you need to answer a question or write code.`,
    `- Every docs page also has a Markdown copy at its address with \`.md\` in place of the trailing slash, such as ${twin_url("/docs/start/installation/")}. The links below open these copies; fetch one when you need a single page.`,
    "",
    "## Agent workflow",
    "",
  );
  for (const [index, step] of AGENT_WORKFLOW.entries()) lines.push(`${index + 1}. ${step}`);

  const listed = new Set<string>();
  const entries = (items: readonly NavigationItem[]): string[] =>
    navigationPages(items).flatMap((page) => {
      const document = by_route.get(page.href);
      if (document === undefined || listed.has(page.href)) return [];
      listed.add(page.href);
      return [index_entry(document)];
    });
  for (const section of AUTHORED_NAVIGATION) {
    // Each group starts a block; later standalone pages continue the current block.
    const blocks: string[][] = [];
    for (const item of section.items) {
      if (item.items === undefined) {
        const page_lines = entries([item]);
        if (page_lines.length === 0) continue;

        const current_block = blocks.at(-1);
        if (current_block === undefined) blocks.push(page_lines);
        else current_block.push(...page_lines);
        continue;
      }

      // A group keeps its name so a reader sees where its pages belong.
      const group_lines = entries([item]);
      if (group_lines.length > 0) blocks.push([`### ${item.label}`, "", ...group_lines]);
    }
    if (blocks.length > 0) {
      const section_text = blocks.map((block) => block.join("\n")).join("\n\n");
      lines.push("", `## ${section.label}`, "", section_text);
    }
  }

  const remaining = documents.filter((document) => !listed.has(document.route));
  if (remaining.length > 0) {
    lines.push("", "## More guides", "");
    for (const document of remaining) lines.push(index_entry(document));
  }

  if (inventory.indexPage !== undefined) {
    lines.push("", "## Public API", "");
    lines.push(
      `- [${inventory.indexPage.title}](${twin_url(inventory.indexPage.route)})${
        inventory.indexPage.description.length === 0 ? "" : `: ${inventory.indexPage.description}`
      }`,
    );
    for (const pkg of manifest.packages) {
      const entry = pkg.entryPoints.find((candidate) => candidate.subpath === ".");
      if (entry === undefined) continue;
      const route = `/docs/api/${entrySlug(pkg.name, entry.subpath)}/`;
      lines.push(
        `- [\`${pkg.name}\`](${twin_url(route)}): ${entry.exports.length} exports across ${pkg.entryPoints.length} entry points (primary entry point: ${entry.classification}).`,
      );
    }
    lines.push(
      `- [Public API declarations](${site_url("/llms-full.txt")}): every export signature grouped by package and entry point. Do not invent symbols absent from it.`,
    );
  }

  if (inventory.pages.length > 0) {
    lines.push(
      "",
      "## Generated reference pages",
      "",
      "These pages are generated from checked inventories and evidence, so llms-full.txt does not repeat them; fetch their Markdown copies below.",
      "",
    );
    for (const page of inventory.pages) {
      const suffix = page.description.length === 0 ? "" : `: ${page.description}`;
      lines.push(`- [${page.title}](${twin_url(page.route)})${suffix}`);
    }
  }
  return `${lines.join("\n").trimEnd()}\n`;
}

function index_entry(document: AuthoredDocument): string {
  const suffix = document.description.length === 0 ? "" : `: ${document.description}`;
  return `- [${document.title}](${twin_url(document.route)})${suffix}`;
}

function render_full_text(
  manifest: PublicApiManifest,
  documents: readonly AuthoredDocument[],
  version: string,
): string {
  const anchors = unique_anchors(documents);
  const descriptions = new Map(documents.map((document) => [document.route, document.description]));
  const lines: string[] = [
    "# Sheetwrite — full documentation text",
    "",
    `> ${SITE_SUMMARY}`,
    "",
    `Every authored guide in the Sheetwrite documentation, followed by every compiler-verified public API declaration. Generated reference tables (API pages, formula functions, compatibility results, entry-point inventory, performance evidence) are published as HTML and are linked from ${site_url("/llms.txt")} instead of being repeated here.`,
    "",
    `Packages: ${version.length === 0 ? "versioned together" : version}. Canonical HTML: ${site_url("/docs/")}`,
    "",
    "## Contents",
    "",
  ];
  for (const document of documents) {
    lines.push(`- [${document.title}](#${anchors.get(document.route) ?? ""})`);
  }
  lines.push("- [Public API declarations](#public-api-declarations)", "", "## Authored guides");

  for (const document of documents) {
    // Markdown renderers slug headings by different rules and give repeated
    // titles different suffixes, so each guide carries its Contents anchor.
    lines.push(
      "",
      `<a id="${anchors.get(document.route) ?? ""}"></a>`,
      "",
      `### ${document.title}`,
      "",
      `Source: ${site_url(document.route)}`,
      "",
    );
    const body = document.body.replace(/<div class="sw-section-cards"><\/div>/g, () =>
      sectionCardsMarkdown(document.route, (href) => descriptions.get(href), site_url),
    );
    lines.push(convert_document_body(body));
  }

  lines.push(
    "",
    "## Public API declarations",
    "",
    "Every symbol below is compiler-verified from the declaration files the packages ship. Entry-point classification, signatures, and source JSDoc are the complete public surface; anything absent is not public API.",
  );
  for (const pkg of manifest.packages) {
    lines.push("", `### \`${pkg.name}\``);
    for (const entry of pkg.entryPoints) lines.push(...render_entry(pkg, entry));
  }
  return `${lines.join("\n").trimEnd()}\n`;
}

function render_entry(pkg: ApiPackage, entry: ApiEntryPoint): string[] {
  const label = entryLabel(pkg, entry);
  const lines = [
    "",
    `#### \`${label}\` — ${entry.classification}`,
    "",
    `Declaration target: \`${entry.target}\``,
  ];
  if (entry.source !== undefined) lines.push(`Source entry: \`${entry.source}\``);
  lines.push(`Page: ${site_url(`/docs/api/${entrySlug(pkg.name, entry.subpath)}/`)}`);
  for (const item of entry.exports) lines.push(...render_export(item));
  return lines;
}

function render_export(item: ApiExport): string[] {
  const lines = [
    "",
    `##### \`${item.name}\` — ${item.kind}`,
    "",
    "```ts",
    ...item.signature.split("\n"),
    "```",
  ];
  const documentation = plain_text(absolutize_markdown_links(item.documentation));
  if (documentation.length > 0) lines.push("", documentation);
  if (item.memberDocs.length > 0) {
    lines.push("", "Members:");
    for (const member of item.memberDocs) {
      const text = plain_text(absolutize_markdown_links(member.documentation));
      lines.push(`- \`${member.name}\`${text.length === 0 ? "" : ` — ${text}`}`);
    }
  }
  return lines;
}

/** One Contents anchor per guide route; a repeated title gets a numbered suffix. */
function unique_anchors(documents: readonly AuthoredDocument[]): ReadonlyMap<string, string> {
  const anchors = new Map<string, string>();
  const used = new Set<string>(["contents", "authored-guides", "public-api-declarations"]);
  for (const { route, title } of documents) {
    const base = title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    const stem = base.length === 0 ? "section" : base;
    let anchor = stem;
    let counter = 2;
    while (used.has(anchor)) anchor = `${stem}-${counter++}`;
    used.add(anchor);
    anchors.set(route, anchor);
  }
  return anchors;
}

const LANGUAGE_PATTERN = /^[A-Za-z][A-Za-z0-9+#.-]*$/;

/**
 * Reads one authored document as plain text: fenced code is preserved verbatim
 * (only the info string is reduced to its language), MDX chrome is dropped or
 * flattened, and inline HTML keeps its visible text. Dropped chrome leaves
 * blank lines, so a run of blank prose lines becomes one; blank lines inside
 * code stay as written.
 */
function convert_document_body(body: string): string {
  const lines = body.split("\n");
  const blocks = fenceBlocks(lines);
  const output: string[] = [];
  let block_index = 0;
  let previous_prose_blank = true;
  for (let index = 0; index < lines.length; index += 1) {
    const block = blocks[block_index];
    if (block?.start === index) {
      const language = block.info.trim().split(/\s+/)[0] ?? "";
      output.push(`${block.marker}${LANGUAGE_PATTERN.test(language) ? language : ""}`);
      output.push(...lines.slice(index + 1, block.closed ? block.end : block.end + 1));
      if (block.closed) output.push(lines[block.end]?.trim() ?? block.marker);
      index = block.end;
      block_index += 1;
      previous_prose_blank = false;
      continue;
    }

    // A component tag can span lines; read it whole.
    let line = lines[index] ?? "";
    if (/^\s*<[A-Z][A-Za-z]*\b/.test(line) && !/>\s*$/.test(line)) {
      while (index + 1 < lines.length && !/>\s*$/.test(line)) {
        index += 1;
        line += ` ${(lines[index] ?? "").trim()}`;
      }
    }
    const prose = convert_prose_line(formatTokens(line));
    const blank = prose.trim() === "";
    if (!(blank && previous_prose_blank)) output.push(blank ? "" : prose);
    previous_prose_blank = blank;
  }
  if (output.at(-1) === "") output.pop();
  return output.join("\n");
}

/** Callout components and the label each gets in plain text. */
const CALLOUT_LABELS: Readonly<Record<string, string>> = {
  Note: "Note",
  Info: "Note",
  Tip: "Tip",
  Check: "Done",
  Warning: "Warning",
  Danger: "Caution",
};

/** An attribute of a component tag, as written. */
function tag_attribute(tag: string, name: string): string | undefined {
  return new RegExp(`\\s${name}="([^"]*)"`).exec(tag)?.[1];
}

/**
 * One content component tag as plain text: a titled block keeps its title in
 * bold, a figure keeps its alt text, a callout its label, and the rest of the
 * chrome is dropped.
 */
function component_text(tag: string): string {
  const name = /^<\/?([A-Z][A-Za-z0-9]*)/.exec(tag.trim())?.[1] ?? "";
  if (tag.trim().startsWith("</")) return "";
  const title = tag_attribute(tag, "title");
  if (name === "Update") return `### ${tag_attribute(tag, "version") ?? ""}`;
  if (name in CALLOUT_LABELS)
    return title === undefined ? `${CALLOUT_LABELS[name]}:` : `**${title}**`;
  if (name === "Card") {
    const href = tag_attribute(tag, "href");
    return title === undefined
      ? ""
      : href === undefined
        ? `**${title}**`
        : `**[${title}](${href})**`;
  }
  if (title !== undefined) return `**${title}**`;
  const alt = tag_attribute(tag, "alt") ?? tag_attribute(tag, "label");
  return alt === undefined ? "" : `(Figure: ${alt})`;
}

function convert_prose_line(line: string): string {
  if (is_mdx_import(line)) return "";
  if (/^\s*<\/?[A-Z][A-Za-z0-9]*(\s[^>]*)?\/?>\s*$/.test(line)) {
    return plain_text(absolutize_markdown_links(component_text(line)));
  }
  // A one-line callout: `<Note>text</Note>`.
  const callout = /^\s*<(Note|Info|Tip|Check|Warning|Danger)>(.*)<\/\1>\s*$/.exec(line);
  if (callout !== null) {
    return `${CALLOUT_LABELS[callout[1] ?? ""]}: ${plain_text(absolutize_markdown_links(convert_inline_html(callout[2] ?? "")))}`;
  }
  return plain_text(absolutize_markdown_links(convert_inline_html(line)));
}

/** MDX pulls its components in with JavaScript import statements that carry no prose. */
function is_mdx_import(line: string): boolean {
  return (
    /^\s*(?:import|export)\s+(?:type\s+)?[^;]*\bfrom\s+["'][^"']+["']\s*;?\s*$/.test(line) ||
    /^\s*import\s+["'][^"']+["']\s*;?\s*$/.test(line)
  );
}

function convert_inline_html(line: string): string {
  const { masked, restore } = mask_inline_code(line);
  const stripped = masked
    .replace(/<!--.*?-->/g, "")
    .replace(
      /<a\b[^>]*href="([^"]*)"[^>]*>([\s\S]*?)<\/a>/g,
      (_match, href: string, inner: string) => `${strip_tags(inner)} (${absolute_url(href)})`,
    )
    .replace(/<code>([\s\S]*?)<\/code>/g, "`$1`")
    // A result legend writes one term and its definition per line.
    .replace(/<dt>([\s\S]*?)<\/dt>\s*<dd>([\s\S]*?)<\/dd>/g, "- **$1**: $2")
    .replace(/<(?:b|strong)>([\s\S]*?)<\/(?:b|strong)>/g, "**$1**")
    .replace(/<(?:em|i)>([\s\S]*?)<\/(?:em|i)>/g, "*$1*")
    .replace(/<\/?[A-Za-z][^>]*>/g, "");
  return restore(stripped);
}

/**
 * Generic type arguments such as `Partial<Theme>` look like HTML tags, so code
 * spans are held aside while inline HTML is stripped.
 */
function mask_inline_code(line: string): { masked: string; restore: (value: string) => string } {
  const spans: string[] = [];
  const masked = line.replace(/`[^`]*`/g, (span) => {
    spans.push(span);
    return `\uE000${spans.length - 1}\uE001`;
  });
  return {
    masked,
    restore: (value: string) =>
      value.replace(/\uE000(\d+)\uE001/g, (match, index: string) => {
        return spans[Number.parseInt(index, 10)] ?? match;
      }),
  };
}

function strip_tags(value: string): string {
  const text = plain_text(decode_entities(value.replace(/<[^>]*>/g, " ")));
  return text.replace(/\s+([.,;:!?)\]])/g, "$1");
}

function absolutize_markdown_links(text: string): string {
  return text.replace(/\]\((\/[^)\s]+)\)/g, (_match, url: string) => `](${absolute_url(url)})`);
}

const NAMED_ENTITIES: Readonly<Record<string, string>> = {
  amp: "&",
  apos: "'",
  gt: ">",
  lt: "<",
  nbsp: " ",
  quot: '"',
};

function decode_entities(text: string): string {
  return text.replace(/&(#x?[0-9a-fA-F]+|[a-zA-Z]+);/g, (match, entity: string) => {
    if (!entity.startsWith("#")) return NAMED_ENTITIES[entity.toLowerCase()] ?? match;
    const code = /^#x/i.test(entity)
      ? Number.parseInt(entity.slice(2), 16)
      : Number.parseInt(entity.slice(1), 10);
    return Number.isFinite(code) && code > 0 ? String.fromCodePoint(code) : match;
  });
}

function plain_text(value: string): string {
  return decode_entities(value)
    .replace(/[ \t]+/g, " ")
    .trim();
}
