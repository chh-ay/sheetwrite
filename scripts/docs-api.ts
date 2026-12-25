import { existsSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, normalize } from "node:path";

import type { Node, SourceFile } from "typescript/ast";
import {
  isCallSignatureDeclaration,
  isClassDeclaration,
  isConstructorDeclaration,
  isConstructSignatureDeclaration,
  isFunctionDeclaration,
  isFunctionTypeNode,
  isIndexSignatureDeclaration,
  isInterfaceDeclaration,
  isTypeAliasDeclaration,
  isTypeLiteralNode,
  isUnionTypeNode,
} from "typescript/ast/is";
import type { API, Project } from "typescript/async";
import { createFileSystemLayer } from "typescript/fs";

import type { ApiHead } from "../docs/src/lib/api-head.js";
import { apiAnchor as anchor, apiPageSlugs } from "../docs/src/lib/api-page-slugs.js";
import { glyphMarkup, type GlyphName } from "../docs/src/lib/glyphs.js";
import { MOVED_PAGES, type MovedPage } from "../docs/src/lib/moved-pages.js";
import { repositorySourceUrl } from "../docs/src/lib/repository.js";
import { SEARCH_TITLE_LIMIT } from "../docs/src/lib/seo.js";
import { formatDeclaration, formatTypeExpression } from "../docs/src/lib/sheetwrite-code-names.js";
import {
  API_ENTRY_GUIDES,
  API_COMMON_FIELDS,
  API_ENTRY_PURPOSES,
  API_IMPORT_CHOICES,
  API_MEMBER_TASKS,
  API_PACKAGES,
  type ApiEntryGuide,
  type ApiMemberTask,
  type ApiNameRef,
} from "./docs-api-guide.js";
import {
  type NamedType,
  readTypeCases,
  readTypeField,
  readTypeMeaning,
  readTypeWords,
  renderTypeTable,
  sentenceUntil,
  type TypeCase,
  type TypeField,
  type TypeMeaning,
  type TypeRow,
  type TypeTableContext,
  type TypeWord,
  wordsHtml,
} from "./docs-api-types.js";
import { contentPathForRoute } from "./docs-content-checks.js";
import { entryLabel, entrySlug } from "./docs-paths.js";
import {
  frontmatter,
  type MarkdownDocument,
  MIGRATION_ROUTES,
  PACKAGE_DIRECTORIES,
  posix,
  REQUIRED_SEARCH_TARGETS,
  repositoryRoot,
} from "./docs-shared.js";
import { html, readableId } from "./evidence-format.js";
import { headingAnchors } from "./markdown-anchors.js";
import type { ApiEntryPoint, ApiExport, ApiPackage, PublicApiManifest } from "./public-api.js";
import { withTypeScriptApi } from "./typescript-api.js";

function package_source_path(package_name: string, source: string): string {
  const separator = source.indexOf("#");
  const file = separator === -1 ? source : source.slice(0, separator);
  const fragment = separator === -1 ? undefined : source.slice(separator + 1);
  const package_directory = PACKAGE_DIRECTORIES[package_name];
  if (package_directory === undefined) return source;
  const normalized = posix(normalize(join(package_directory, file)));
  return fragment === undefined ? normalized : `${normalized}#${fragment}`;
}

/** Build output: files the build writes, which the repository does not hold. */
const BUILD_OUTPUT = /^packages\/[^/]+\/(?:dist|pkg|pkg-history)\//;

/**
 * The repository file for a declaration that resolved to build output. A
 * re-export from another workspace package resolves to that package's
 * `dist/*.d.ts`; its source is the same path under `src/`, at the line that
 * declares `name`. Files that only the build writes, such as wasm-bindgen's
 * `pkg/*.d.ts`, have no repository copy and stay as they are.
 */
function repository_source_path(source: string, name: string): string {
  const file = source.split("#")[0] ?? source;
  const built = /^(packages\/[^/]+)\/dist\/(.+)\.d\.[cm]?ts$/.exec(file);
  if (built === null) return source;
  const source_file = [".ts", ".tsx"]
    .map((extension) => `${built[1]}/src/${built[2]}${extension}`)
    .find((candidate) => existsSync(join(repositoryRoot, candidate)));
  if (source_file === undefined) return source;
  const declaration = new RegExp(
    `^export\\s+(?:declare\\s+)?(?:abstract\\s+)?(?:interface|type|class|function|const|let|enum)\\s+${name}\\b`,
  );
  const line = readFileSync(join(repositoryRoot, source_file), "utf8")
    .split("\n")
    .findIndex((text) => declaration.test(text));
  return line < 0 ? source_file : `${source_file}#L${line + 1}`;
}

interface DeclarationMember {
  name: string;
  signature: string;
  /** The member as a row; a constructor or an index signature has none. */
  field?: TypeField;
}

interface DeclarationShape {
  formatted: string;
  members: DeclarationMember[];
  variants: string[];
  /** The variants as rows, when each is an object with a name of its own. */
  cases?: readonly TypeCase[];
  /** A function's arguments as rows, and what it gives back. */
  call?: { parameters: TypeField[]; returns: TypeWord[] };
  /** What an alias stands for. */
  meaning?: TypeMeaning;
}

/**
 * Exports shown as one card with no member list. `InitOutput` is the raw module
 * output wasm-bindgen generates for the loader: its members are ABI glue with no
 * doc source, not API to call.
 */
const OPAQUE_EXPORTS: ReadonlySet<string> = new Set(["InitOutput"]);

/** The members an export's reference page lists. */
function rendered_members(item: Pick<ApiExport, "name" | "signature">): DeclarationMember[] {
  return OPAQUE_EXPORTS.has(item.name) ? [] : declaration_shape(parseableDeclaration(item)).members;
}

/**
 * wasm-bindgen gives every class it generates a `free()` method with no doc
 * source, so the reference describes it the same way on each of them.
 */
const WASM_BINDGEN_FREE =
  "Releases the object's WASM memory now instead of at garbage collection; the object can't be used afterwards.";

/** An export's member doc comments, with wasm-bindgen's `free()` described for generated classes. */
function rendered_member_docs(item: ApiExport): ApiExport["memberDocs"] {
  const generated =
    item.kind === "class" &&
    /^pkg[^/]*\//.test(item.source) &&
    !item.memberDocs.some((member) => member.name === "free" && member.documentation.trim() !== "");
  return generated
    ? [...item.memberDocs, { name: "free", documentation: WASM_BINDGEN_FREE }]
    : item.memberDocs;
}

interface DocumentationLinkCandidate {
  readonly packageName: string;
  readonly entry: ApiEntryPoint;
  readonly route: string;
  readonly item: ApiExport;
}

type DocumentationLinkRoutes = ReadonlyMap<string, readonly DocumentationLinkCandidate[]>;

export function documentationLinkRoutes(manifest: PublicApiManifest): DocumentationLinkRoutes {
  const routes = new Map<string, DocumentationLinkCandidate[]>();
  for (const pkg of manifest.packages) {
    for (const entry of pkg.entryPoints) {
      for (const item of entry.exports) {
        const candidates = routes.get(item.name) ?? [];
        candidates.push({
          packageName: pkg.name,
          entry,
          route: symbol_route(pkg, entry, item),
          item,
        });
        routes.set(item.name, candidates);
      }
    }
  }
  return routes;
}

function unique_documentation_candidate(
  routes: DocumentationLinkRoutes,
  package_name: string,
  target: string,
): DocumentationLinkCandidate | undefined {
  const candidates = routes.get(target) ?? [];
  const package_candidates = candidates.filter(
    (candidate) => candidate.packageName === package_name,
  );
  if (package_candidates.length === 1) return package_candidates[0];
  if (candidates.length === 1) return candidates[0];
  // A symbol another package exports from several entry points links to its page at the package root.
  const roots = candidates.filter((candidate) => candidate.entry.subpath === ".");
  return roots.length === 1 ? roots[0] : undefined;
}

/**
 * The same symbol is re-exported from several entry points, so a reference resolves to
 * the page's own entry first, then its package, then an unambiguous match anywhere.
 */
function closest_candidate<
  T extends { readonly packageName: string; readonly entry: ApiEntryPoint },
>(candidates: readonly T[], package_name: string, entry: ApiEntryPoint): T | undefined {
  const local = candidates.filter(
    (candidate) => candidate.packageName === package_name && candidate.entry === entry,
  );
  const same_package = candidates.filter((candidate) => candidate.packageName === package_name);
  return [local, same_package, candidates].find((group) => group.length === 1)?.[0];
}

function has_rendered_member(item: ApiExport, member_name: string): boolean {
  return rendered_members(item).some((member) => member.name === member_name);
}

function documentation_link_route(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  target: string,
  routes: DocumentationLinkRoutes,
): string | undefined {
  if (/^(?:https?:\/\/|\/docs\/)/.test(target)) return target;
  const target_parts = target.split(".");
  if (target_parts.length > 2) return undefined;
  const [owner_name, member_name] = target_parts;
  if (member_name !== undefined) {
    const local_owner = entry.exports.find((candidate) => candidate.name === owner_name);
    const owner =
      local_owner === undefined
        ? unique_documentation_candidate(routes, pkg.name, owner_name ?? "")
        : {
            packageName: pkg.name,
            entry,
            route: symbol_route(pkg, entry, local_owner),
            item: local_owner,
          };
    return owner === undefined || !has_rendered_member(owner.item, member_name)
      ? undefined
      : `${owner.route}#${anchor(owner_name ?? "")}-${anchor(member_name)}`;
  }
  const local = entry.exports.find((candidate) => candidate.name === target);
  if (local !== undefined) return symbol_route(pkg, entry, local);
  if (has_rendered_member(item, target)) {
    return `${symbol_route(pkg, entry, item)}#${anchor(item.name)}-${anchor(target)}`;
  }
  return unique_documentation_candidate(routes, pkg.name, target)?.route;
}

export function unresolvedDocumentationLinks(manifest: PublicApiManifest): string[] {
  const routes = documentationLinkRoutes(manifest);
  const issues: string[] = [];
  for (const pkg of manifest.packages) {
    for (const entry of pkg.entryPoints) {
      for (const item of entry.exports) {
        const documentation = [
          item.documentation,
          ...item.memberDocs.map((member) => member.documentation),
        ];
        for (const source of documentation) {
          for (const match of source.matchAll(/\{@link\s+([^\s|}]+)/g)) {
            const target = match[1] ?? "";
            if (documentation_link_route(pkg, entry, item, target, routes) === undefined) {
              issues.push(
                `${pkg.name} ${entry.subpath} ${item.name} has unresolved documentation link ${target}`,
              );
            }
          }
        }
      }
    }
  }
  return issues;
}

/** A doc comment split into its body and the tags the reference renders. */
interface DocumentationParts {
  readonly body: string;
  readonly examples: readonly string[];
  /** `@see` targets as Markdown list items. */
  readonly related: readonly string[];
  /** `@param` descriptions by parameter name. */
  readonly parameters: ReadonlyMap<string, string>;
  readonly returns?: string;
  /** `@throws` texts: the error, then when it is thrown. */
  readonly throws: readonly string[];
}

/** The tags a doc comment is split on; everything else stays in the body. */
const DOCUMENTATION_TAG = /(?:^|\n)@(example|see|param|returns?|throws)\b\s*/;

function documentation_parts(
  documentation: string,
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes,
): DocumentationParts {
  const sections = documentation.split(new RegExp(DOCUMENTATION_TAG, "g"));
  const examples: string[] = [];
  const related: string[] = [];
  const parameters = new Map<string, string>();
  const throws: string[] = [];
  let returns: string | undefined;
  for (let index = 1; index < sections.length; index += 2) {
    const tag = sections[index];
    const value = sections[index + 1]?.trim() ?? "";
    if (tag === "example") {
      examples.push(value.replace(/^```(ts|tsx)(?:\s+compile)?\s*$/gm, "```$1 compile"));
    } else if (tag === "see") {
      const link = /^\{@link\s+([^\s|}]+)(?:\s*\|\s*([^}]+))?\}$/.exec(value);
      const target = link?.[1] ?? value;
      const label = link?.[2]?.trim() || target;
      const route = documentation_link_route(pkg, entry, item, target, routes);
      related.push(route === undefined ? `- ${value}` : `- [${label}](${route})`);
    } else if (tag === "param") {
      const parameter = /^([\w$.]+)\s*(?:-\s*)?([\s\S]*)$/.exec(value);
      if (parameter?.[1] !== undefined) {
        parameters.set(parameter[1], (parameter[2] ?? "").replace(/\s+/g, " ").trim());
      }
    } else if (tag === "throws") {
      throws.push(value.replace(/\s+/g, " ").trim());
    } else {
      returns = value.replace(/\s+/g, " ").trim();
    }
  }
  return { body: sections[0]?.trim() ?? "", examples, related, parameters, returns, throws };
}

/**
 * JSDoc body, examples and related links. `heading_level` places the Examples
 * and See also headings one level below whatever holds the text: 2 for a
 * symbol page's opening summary (under the page title), 4 for a member's
 * documentation (under its group heading in Members), so heading levels never
 * skip.
 */
function documentation_sections(
  documentation: string,
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes,
  heading_level: 2 | 3 | 4,
): string {
  const heading = "#".repeat(heading_level);
  const { body, examples, related } = documentation_parts(documentation, pkg, entry, item, routes);
  const blocks = [body];
  if (examples.length > 0) blocks.push(`${heading} Examples`, ...examples);
  if (related.length > 0) blocks.push(`${heading} See also`, related.join("\n"));
  return blocks.join("\n\n");
}

/** Replaces `{@link …}` with a Markdown link to the target's page, or inline code. */
function resolve_documentation_links(
  markdown: string,
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes,
): string {
  return markdown.replace(
    /\{@link\s+([^\s|}]+)(?:\s*\|\s*([^}]+))?\}/g,
    (_match, target: string, label: string | undefined) => {
      const text = label?.trim() || target;
      const route = documentation_link_route(pkg, entry, item, target, routes);
      return route === undefined ? `\`${text}\`` : `[\`${text}\`](${route})`;
    },
  );
}

function documentation_markdown(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes = new Map(),
  source = item.documentation,
  heading_level: 2 | 3 | 4 = 3,
): string {
  const documentation =
    source.trim() || "Source summary unavailable; docs:check rejects this omission.";
  return resolve_documentation_links(
    documentation_sections(documentation, pkg, entry, item, routes, heading_level),
    pkg,
    entry,
    item,
    routes,
  );
}

function member_documentation_html(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  documentation: string,
  routes: DocumentationLinkRoutes,
): string {
  return html(documentation)
    .replace(/`([^`]+)`/g, "<code>$1</code>")
    .replace(
      /\{@link\s+([^\s|}]+)(?:\s*\|\s*([^}]+))?\}/g,
      (_match, target: string, label: string | undefined) => {
        const text = label?.trim() || target;
        const route = documentation_link_route(pkg, entry, item, target, routes);
        return route === undefined
          ? `<code>${text}</code>`
          : `<a href="${route}"><code>${text}</code></a>`;
      },
    );
}

/**
 * A member's `@returns` and `@throws` as labelled lines; its arguments are rows.
 */
function member_tags_html(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  parts: DocumentationParts,
  routes: DocumentationLinkRoutes,
): string | undefined {
  const describe = (text: string): string =>
    member_documentation_html(pkg, entry, item, text, routes);
  const rows = [
    ...(parts.returns === undefined
      ? []
      : [`<div><dt>Returns</dt><dd>${describe(parts.returns)}</dd></div>`]),
    ...parts.throws.map((text) => `<div><dt>Throws</dt><dd>${describe(text)}</dd></div>`),
  ];
  return rows.length === 0 ? undefined : `<dl class="api-card__tags">${rows.join("")}</dl>`;
}

/**
 * The first sentence of a doc comment as one line. Inline code keeps its
 * backticks when the summary is rendered as HTML (member rows); search and
 * social descriptions are plain text.
 */
function compact_summary(markdown: string, keep_inline_code = false): string {
  const text = markdown
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/[*_~]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  const shown = (part: string): string => (keep_inline_code ? part : part.replaceAll("`", ""));
  // At least a few words, so an abbreviation at the start is no sentence.
  const sentence = sentenceUntil(text, /(?<=^.{24,240})[.!?](?=\s|$)/g);
  if (sentence !== undefined) return shown(sentence);
  const plain = shown(text);
  if (plain.length <= 220) return plain;
  const clipped = plain.slice(0, 217);
  return `${clipped.slice(0, clipped.lastIndexOf(" "))}…`;
}

/** Search results show about this many characters of a description. */
const SEARCH_DESCRIPTION_MAX = 160;

/**
 * The search and social description of one API symbol page: the symbol, its
 * kind and its package, then the JSDoc summary. The lead keeps a type that
 * two packages re-export from sharing one description. A long result is
 * clipped on a word; a short one stays short, as its JSDoc is.
 */
function symbol_description(
  name: string,
  kind: string,
  package_label: string,
  summary: string,
): string {
  const text = `${name} ${kind} in ${package_label}: ${summary}`;
  if (text.length <= SEARCH_DESCRIPTION_MAX) return text;

  const clipped = text.slice(0, SEARCH_DESCRIPTION_MAX - 1);
  return `${clipped.slice(0, clipped.lastIndexOf(" ")).replace(/[,;:]$/, "")}…`;
}

const KIND_LABELS: Readonly<Record<string, string>> = {
  class: "Classes",
  enum: "Enums",
  function: "Functions",
  interface: "Interfaces",
  type: "Types",
  variable: "Variables",
};

const DECLARATION_KEYWORD =
  /^(?:declare|export|abstract|interface|type|class|enum|function|const|let|var|namespace)\b/;

/** References listed per group before the remainder is summarized. */
const REFERENCE_DISPLAY_LIMIT = 12;

/** Bare call-signature or type strings from the checker are not statements; wrap them so the TS parser and printer cannot mangle them. */
export function parseableDeclaration(item: Pick<ApiExport, "name" | "signature">): string {
  const signature = item.signature.trim();
  if (DECLARATION_KEYWORD.test(signature)) return signature;
  if (signature.startsWith("<") || signature.startsWith("(")) {
    return `declare function ${item.name}${signature};`;
  }
  return `declare const ${item.name}: ${signature};`;
}

/**
 * Declaration shapes keyed by signature text. The TypeScript 7 API only parses files that
 * belong to a project, so shapes are parsed in batches by {@link prepareDeclarationShapes}
 * and then read synchronously by the link resolution and page renderers.
 */
const declaration_shapes = new Map<string, DeclarationShape>();

/**
 * Parse declarations with the TypeScript 7 API: each signature becomes a file of the
 * snapshot in a scratch inferred project, printed by the API's printer and read back as
 * `typescript/ast` nodes.
 */
export async function prepareDeclarationShapes(signatures: Iterable<string>): Promise<void> {
  const pending = [...new Set(signatures)].filter(
    (signature) => !declaration_shapes.has(signature),
  );
  if (pending.length === 0) return;

  // Outside the repository, so no tsconfig claims the files.
  const directory = join(tmpdir(), "sheetwrite-declarations");
  const declarations = pending.map((signature, index) => ({
    signature,
    path: join(directory, `declaration-${index}.d.ts`),
  }));
  await withTypeScriptApi("docs declaration shapes", tmpdir(), async (api) => {
    const snapshot = await api.createSnapshot({
      fileSystem: createFileSystemLayer(
        declarations.map((declaration) => [declaration.path, declaration.signature]),
      ),
      openFiles: declarations.map((declaration) => declaration.path),
    });
    try {
      let project: Project | undefined;
      for (const declaration of declarations) {
        project ??= await snapshot.getDefaultProjectForFile(declaration.path);
        if (project === undefined) {
          throw new Error("TypeScript 7 could not open the scratch declaration project");
        }
        declaration_shapes.set(
          declaration.signature,
          await read_declaration_shape(api, project, declaration.path, declaration.signature),
        );
      }
    } finally {
      await snapshot.dispose();
    }
  });
}

async function read_declaration_shape(
  api: API,
  project: Project,
  path: string,
  signature: string,
): Promise<DeclarationShape> {
  const source_file = await project.program.getSourceFile(path);
  const declaration = source_file?.statements[0];

  if (source_file === undefined || declaration === undefined) {
    return { formatted: signature, members: [], variants: [] };
  }

  const member_nodes: readonly Node[] =
    isInterfaceDeclaration(declaration) || isClassDeclaration(declaration)
      ? declaration.members
      : isTypeAliasDeclaration(declaration) && isTypeLiteralNode(declaration.type)
        ? declaration.type.members
        : [];

  return {
    formatted: await api.printer.printNode(declaration),
    members: member_nodes.map((member, index) => ({
      name: declaration_member_name(member, index, source_file),
      signature: member.getText(source_file).replace(/\s+/g, " ").trim(),
      field: readTypeField(member, source_file),
    })),
    cases:
      isTypeAliasDeclaration(declaration) && isUnionTypeNode(declaration.type)
        ? readTypeCases(declaration.type.types, source_file)
        : undefined,
    call:
      isFunctionDeclaration(declaration) && declaration.type !== undefined
        ? {
            parameters: declaration.parameters.flatMap(
              (parameter) => readTypeField(parameter, source_file) ?? [],
            ),
            returns: readTypeWords(declaration.type, source_file),
          }
        : undefined,
    meaning:
      isTypeAliasDeclaration(declaration) &&
      (isUnionTypeNode(declaration.type) || isFunctionTypeNode(declaration.type))
        ? readTypeMeaning(declaration.type, source_file)
        : undefined,
    variants:
      isTypeAliasDeclaration(declaration) && isUnionTypeNode(declaration.type)
        ? declaration.type.types.map((variant) =>
            variant.getText(source_file).replace(/\s+/g, " ").trim(),
          )
        : [],
  };
}

function declaration_member_name(member: Node, index: number, source_file: SourceFile): string {
  const named = member as Node & { name?: Node };
  if (named.name !== undefined) {
    return named.name.getText(source_file).replace(/^["']|["']$/g, "");
  }
  if (isConstructorDeclaration(member)) return "constructor";
  if (isCallSignatureDeclaration(member)) return "call";
  if (isConstructSignatureDeclaration(member)) return "new";
  if (isIndexSignatureDeclaration(member)) return "index";
  return `member-${index + 1}`;
}

function declaration_shape(signature: string): DeclarationShape {
  return declaration_shapes.get(signature) ?? { formatted: signature, members: [], variants: [] };
}

/**
 * Split `text` on `separator` where it is not nested in brackets and not inside a
 * string literal. Member signatures are one-liners, so a single scan is enough.
 */
function split_top_level(text: string, separator: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let quote: string | undefined;
  let start = 0;
  for (let index = 0; index < text.length; index += 1) {
    const character = text[index] ?? "";
    if (quote !== undefined) {
      if (character === quote && text[index - 1] !== "\\") quote = undefined;
      continue;
    }
    if (character === '"' || character === "'") {
      quote = character;
    } else if (character === "(" || character === "[" || character === "{") {
      depth += 1;
    } else if (character === ")" || character === "]" || character === "}") {
      depth -= 1;
    } else if (character === separator && depth === 0) {
      parts.push(text.slice(start, index));
      start = index + 1;
    }
  }
  parts.push(text.slice(start));
  return parts;
}

interface MemberTypeParts {
  /** Everything up to and including the member's top-level colon. */
  readonly prefix: string;
  /** The declared type, without the statement terminator. */
  readonly type: string;
  readonly terminated: boolean;
}

/**
 * The declared type of a member row. Only a colon outside brackets and string
 * literals separates the member prefix from its type.
 */
function member_type_parts(signature: string): MemberTypeParts | undefined {
  const parts = split_top_level(signature, ":");
  if (parts.length < 2) return undefined;
  const rest = parts.slice(1).join(":").trim();
  const terminated = rest.endsWith(";");
  return {
    prefix: `${parts[0] ?? ""}:`,
    type: terminated ? rest.slice(0, -1).trim() : rest,
    terminated,
  };
}

/** Order- and duplicate-insensitive identity of a string-literal union. */
function literal_union_key(literals: readonly string[]): string {
  return [...new Set(literals)].sort().join("\u0000");
}

function string_literal_union_variants(type: string): string[] | undefined {
  const variants = split_top_level(type, "|").map((variant) => variant.trim());
  if (variants.length < 2) return undefined;
  if (!variants.every((variant) => /^"(?:[^"\\]|\\.)*"$/.test(variant))) return undefined;
  return variants.map((variant) => variant.slice(1, -1));
}

interface UnionAlias {
  readonly name: string;
  readonly route: string;
}

/**
 * The checker expands an aliased union at every use site, so `code: SheetwriteErrorCode`
 * prints as its literals. This index maps that expansion back to the alias that names
 * it: an alias qualifies when its declaration is a string-literal union, or the
 * `(typeof SOME_EXPORTED_ARRAY)[number]` form whose array holds the same literals.
 */
async function union_alias_index(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  routes: DocumentationLinkRoutes,
): Promise<Map<string, UnionAlias>> {
  const candidates = [...routes.values()].flat().filter(({ item }) => item.kind === "type");
  if (candidates.length === 0) return new Map();
  await prepareDeclarationShapes(candidates.map(({ item }) => parseableDeclaration(item)));
  const by_literal_set = new Map<
    string,
    Array<UnionAlias & { entry: ApiEntryPoint; packageName: string }>
  >();
  for (const candidate of candidates) {
    const shape = declaration_shape(parseableDeclaration(candidate.item));
    let literals: string[] | undefined;
    if (shape.variants.length > 0) {
      literals = string_literal_union_variants(shape.variants.join(" | "));
    } else {
      const indirect = /^\(typeof\s+([A-Za-z0-9_$]+)\)\[\s*number\s*\]$/.exec(
        candidate.item.signature
          .replace(/^[^=]*=/, "")
          .replace(/;\s*$/, "")
          .trim(),
      );
      const source =
        indirect === null
          ? undefined
          : closest_candidate(
              routes.get(indirect[1] ?? "") ?? [],
              candidate.packageName,
              candidate.entry,
            );
      literals =
        source === undefined
          ? undefined
          : (source.item.signature.match(/"((?:[^"\\]|\\.)*)"/g) ?? []).map((value) =>
              value.slice(1, -1),
            );
    }
    if (literals === undefined || literals.length < 2) continue;
    const key = literal_union_key(literals);
    const resolved = by_literal_set.get(key) ?? [];
    resolved.push({
      name: candidate.item.name,
      route: candidate.route,
      entry: candidate.entry,
      packageName: candidate.packageName,
    });
    by_literal_set.set(key, resolved);
  }
  const aliases = new Map<string, UnionAlias>();
  for (const [key, resolved] of by_literal_set) {
    const chosen = closest_candidate(resolved, pkg.name, entry);
    if (chosen !== undefined) aliases.set(key, { name: chosen.name, route: chosen.route });
  }
  return aliases;
}

interface SymbolReference {
  readonly packageName: string;
  readonly name: string;
  readonly route: string;
}

/**
 * The reverse index behind "Referenced by", built once per generation: the
 * documented exports whose declaration names a symbol. It comes from the API
 * manifest, so the section never claims a reference the repository cannot show.
 */
export interface ConsumerIndex {
  readonly references: ReadonlyMap<string, readonly SymbolReference[]>;
}

const EMPTY_CONSUMER_INDEX: ConsumerIndex = { references: new Map() };

export function consumerIndex(manifest: PublicApiManifest): ConsumerIndex {
  const references = new Map<string, SymbolReference[]>();
  for (const pkg of manifest.packages) {
    for (const entry of pkg.entryPoints) {
      for (const item of entry.exports) {
        const named = new Set<string>();
        for (const match of item.signature.matchAll(/[A-Za-z_$][A-Za-z0-9_$]*/g)) {
          const name = match[0] ?? "";
          if (name === item.name || named.has(name)) continue;
          named.add(name);
          references.set(name, [
            ...(references.get(name) ?? []),
            { packageName: pkg.name, name: item.name, route: symbol_route(pkg, entry, item) },
          ]);
        }
      }
    }
  }
  return { references };
}

/**
 * "Referenced by": the public exports whose declarations name the symbol. The
 * section is left out when there are none. Every page of a package would list
 * the same dependent packages, so they are not shown.
 */
function render_referenced_by(pkg: ApiPackage, item: ApiExport, consumers: ConsumerIndex): string {
  const references = (consumers.references.get(item.name) ?? []).filter(
    (reference) => !(reference.packageName === pkg.name && reference.name === item.name),
  );
  if (references.length === 0) return "";
  const body = [
    "## Referenced by",
    "",
    '<div class="api-consumers" data-pagefind-ignore>',
    `<p class="api-consumers-label">Public exports naming <code>${html(item.name)}</code></p>`,
    "",
    '<ul class="api-consumer-list">',
    ...references
      .slice(0, REFERENCE_DISPLAY_LIMIT)
      .map(
        (reference) =>
          `<li><a href="${reference.route}"><code>${html(reference.name)}</code></a><span class="api-consumer-kind">${html(reference.packageName)}</span></li>`,
      ),
  ];
  if (references.length > REFERENCE_DISPLAY_LIMIT) {
    body.push(
      `<li class="api-consumer-more">and ${references.length - REFERENCE_DISPLAY_LIMIT} more</li>`,
    );
  }
  body.push("</ul>", "</div>", "");
  return body.join("\n");
}

/** One parameter of a function's first call signature. */
interface ParameterField {
  readonly name: string;
  readonly type: string;
  readonly optional: boolean;
}

/** A function's first call signature, as reference fields. */
interface FunctionFields {
  readonly parameters: readonly ParameterField[];
  readonly returns: string;
}

/**
 * Splits `text` on top-level commas: not inside brackets, braces, parentheses,
 * type arguments or string literals. An arrow's `=>` is not a closing bracket.
 */
function split_top_level_commas(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let quote: string | undefined;
  let start = 0;
  for (let index = 0; index < text.length; index += 1) {
    const character = text[index] ?? "";
    if (quote !== undefined) {
      if (character === quote && text[index - 1] !== "\\") quote = undefined;
    } else if (character === '"' || character === "'" || character === "`") {
      quote = character;
    } else if ("([{<".includes(character)) {
      depth += 1;
    } else if (")]}".includes(character) || (character === ">" && text[index - 1] !== "=")) {
      depth -= 1;
    } else if (character === "," && depth === 0) {
      parts.push(text.slice(start, index));
      start = index + 1;
    }
  }
  parts.push(text.slice(start));
  return parts.map((part) => part.trim()).filter((part) => part.length > 0);
}

/** The index of the bracket that closes the one at `open`. */
function closing_index(text: string, open: number): number {
  const pairs: Record<string, string> = { "(": ")", "<": ">" };
  const opener = text[open] ?? "";
  const closer = pairs[opener];
  let depth = 0;
  for (let index = open; index < text.length; index += 1) {
    const character = text[index];
    if (character === opener) depth += 1;
    else if (character === closer && !(closer === ">" && text[index - 1] === "=")) {
      depth -= 1;
      if (depth === 0) return index;
    }
  }
  return -1;
}

/**
 * The parameters and return type of a function's first call signature, given
 * as the manifest records it (`<T>(a: A, b?: B): R`) or as a declaration
 * (`function name(…): R`); undefined when neither shape matches.
 */
export function functionFields(signature: string, name: string): FunctionFields | undefined {
  const declared = signature.indexOf(`function ${name}`);
  let open = declared === -1 ? 0 : declared + `function ${name}`.length;
  if (signature[open] === "<") open = closing_index(signature, open) + 1;
  if (signature[open] !== "(") return undefined;
  const close = closing_index(signature, open);
  if (close === -1) return undefined;
  const parameters = split_top_level_commas(signature.slice(open + 1, close)).map((parameter) => {
    const colon = parameter.indexOf(":");
    const head = (colon === -1 ? parameter : parameter.slice(0, colon)).trim();
    const optional = head.endsWith("?");
    return {
      name: head.replace(/\?$/, ""),
      type: colon === -1 ? "unknown" : parameter.slice(colon + 1).trim(),
      optional,
    };
  });
  const returns =
    /^\s*:\s*([\s\S]*?)\s*;?\s*(?:\n|$)/.exec(signature.slice(close + 1))?.[1] ?? "void";
  return { parameters, returns };
}

/** A name that stands for more values than this says more than the values. */
const MOST_CHOICES = 6;

/** What a row shows of the exported type it names; undefined for a type of the browser or of a parameter. */
function named_type(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  name: string,
  routes: DocumentationLinkRoutes,
): NamedType | undefined {
  const local = entry.exports.find((candidate) => candidate.name === name);
  const target =
    local === undefined
      ? unique_documentation_candidate(routes, pkg.name, name)
      : { item: local, route: symbol_route(pkg, entry, local) };
  if (target === undefined) return undefined;
  const shape = declaration_shape(parseableDeclaration(target.item));
  const fields = shape.members.flatMap((member) => member.field ?? []);
  // Something with functions to call, such as a store, is read on its own page.
  const methods = shape.members.filter((member) => member_group(member) === "Methods").length;
  const is_plain = fields.length === shape.members.length && methods <= fields.length / 2;
  const has_choices =
    shape.variants.length <= MOST_CHOICES &&
    string_literal_union_variants(shape.variants.join(" | ")) !== undefined;
  const docs = new Map(
    rendered_member_docs(target.item).map((member) => [member.name, member.documentation]),
  );
  return {
    route: target.route,
    fields: is_plain ? fields : [],
    meaning: shape.variants.length === 0 || has_choices ? shape.meaning : undefined,
    documentation: (field) => docs.get(field),
    summary: field_type_summary(name, pkg, routes),
  };
}

function type_table_context(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes,
): TypeTableContext {
  const known = new Map<string, NamedType | undefined>();
  return {
    named: (name) => {
      if (!known.has(name)) known.set(name, named_type(pkg, entry, name, routes));
      return known.get(name);
    },
    prose: (text) => member_documentation_html(pkg, entry, item, text, routes),
  };
}

/**
 * Without its own description, a field named by one documented type reads
 * that type's summary.
 */
function field_type_summary(
  type: string,
  pkg: ApiPackage,
  routes: DocumentationLinkRoutes,
): string | undefined {
  if (!/^[A-Z][A-Za-z0-9_]*$/.test(type)) return undefined;
  const target = unique_documentation_candidate(routes, pkg.name, type)?.item.documentation;
  return target === undefined || target.trim() === ""
    ? undefined
    : compact_summary(target.split(/\n@/)[0] ?? "", true);
}

/** `void` and `Promise<void>`: a return value with nothing to describe. */
function returns_nothing(type: string): boolean {
  return /^(?:void|Promise<void>)$/.test(type.replace(/\s+/g, ""));
}

/** A function's arguments as a table, what it returns and what it throws; no Returns for `void`. */
function render_function_fields(
  fields: FunctionFields,
  parts: DocumentationParts,
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes,
): string {
  const call = declaration_shape(parseableDeclaration(item)).call;
  const context = type_table_context(pkg, entry, item, routes);
  const blocks: string[] = [];
  if (call !== undefined && call.parameters.length > 0) {
    const rows = call.parameters.map((field): TypeRow => {
      const name = field.name.replace(/^\.\.\./, "");
      return {
        id: `parameter-${anchor(name)}`,
        field,
        documentation:
          parts.parameters.get(name) ?? field_type_summary(type_of(field), pkg, routes),
      };
    });
    blocks.push(
      table_heading("Parameters"),
      "",
      renderTypeTable("Parameters", [{ rows }], context),
      "",
    );
  }
  if (!returns_nothing(fields.returns)) {
    const text = parts.returns ?? field_type_summary(fields.returns, pkg, routes);
    const words = call === undefined ? html(fields.returns) : wordsHtml(call.returns, context);
    blocks.push(
      "## Returns",
      "",
      `<p class="api-returns"><span class="api-row__type">${words}</span>${text === undefined ? "" : ` ${context.prose(text)}`}</p>`,
      "",
    );
  }
  if (parts.throws.length > 0) {
    blocks.push(
      "## Throws",
      "",
      `<ul class="api-throws">${parts.throws.map((text) => `<li>${context.prose(text)}</li>`).join("")}</ul>`,
      "",
    );
  }
  return blocks.join("\n");
}

/** The declared type of an argument, as TypeScript has it. */
function type_of(field: TypeField): string {
  return field.plain.replace(/^[^:]*:\s*/, "");
}

async function render_declaration(signature: string, expanded: boolean): Promise<string> {
  // Pretty-printed so long unions wrap per variant instead of scrolling; no
  // fence title - the surrounding "Declaration" heading already names it.
  const formatted = await formatDeclaration(signature);
  if (expanded) {
    return [
      '<div class="api-declaration-open" data-pagefind-ignore>',
      "",
      "```ts generated",
      formatted,
      "```",
      "",
      "</div>",
    ].join("\n");
  }
  return [
    '<details class="api-declaration" data-pagefind-ignore>',
    "<summary>View full TypeScript declaration</summary>",
    "",
    "```ts generated",
    formatted,
    "```",
    "",
    "</details>",
  ].join("\n");
}

/** The groups a symbol's members are listed in, in page order. */
const MEMBER_GROUPS = ["Properties", "Methods", "Events"] as const;
type MemberGroup = (typeof MEMBER_GROUPS)[number];

const MEMBER_MODIFIER =
  /^(?:readonly|static|abstract|public|protected|private|declare|get|set|async)\s+/;

/** A member's declaration without its leading modifiers (`readonly`, `static`, …). */
function member_head(signature: string): string {
  let head = signature.trimStart();
  while (MEMBER_MODIFIER.test(head)) head = head.replace(MEMBER_MODIFIER, "");
  return head;
}

/**
 * Callbacks named `on…` are events. Methods are members declared with a call
 * signature, or as a property whose type is a function (`run: () => void`).
 */
function member_group(member: DeclarationMember): MemberGroup {
  if (/^on[A-Z]/.test(member.name)) return "Events";
  const head = member_head(member.signature);
  if (head.startsWith(member.name) && /^\??\s*[<(]/.test(head.slice(member.name.length))) {
    return "Methods";
  }
  const type = member_type_parts(head)?.type ?? "";
  return /^(?:<[^>]*>\s*)?\([^]*\)\s*=>/.test(type) && split_top_level(type, "|").length === 1
    ? "Methods"
    : "Properties";
}

/**
 * The tasks a symbol's members are listed by (docs-api-guide.ts), when every
 * member has one; otherwise its members are listed as properties, methods and
 * events.
 */
function member_tasks(
  item: ApiExport,
  members: readonly DeclarationMember[],
): readonly ApiMemberTask[] | undefined {
  const tasks = API_MEMBER_TASKS[item.name];
  if (tasks === undefined) return undefined;
  const placed = new Set(tasks.flatMap((task) => task.members));
  return members.every((member) => placed.has(member.name)) ? tasks : undefined;
}

/**
 * The heading of a page's main table. The table follows the page's head and
 * needs no title for the eye; links, the outline and a screen reader do.
 * `older` are ids of headings that the table replaced: links to them still lead here.
 */
function table_heading(title: string, older: readonly string[] = []): string {
  const kept = older.map((id) => `<span id="${id}"></span>`).join("");
  return `<h2 class="sw-visually-hidden" id="${anchor(title)}">${kept}${title}</h2>`;
}

/** What a member's comment says beside its text: examples, related links, what it returns and throws. */
function member_extra(
  parts: DocumentationParts,
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes,
): string | undefined {
  const tags = member_tags_html(pkg, entry, item, parts, routes);
  const blocks = [
    ...(tags === undefined ? [] : [tags]),
    ...parts.examples.map((example) =>
      resolve_documentation_links(example, pkg, entry, item, routes),
    ),
    ...(parts.related.length === 0
      ? []
      : [
          '<p class="api-row__what">See also</p>',
          resolve_documentation_links(parts.related.join("\n"), pkg, entry, item, routes),
        ]),
  ];
  return blocks.length === 0 ? undefined : blocks.join("\n\n");
}

/**
 * The Members section: one table, its rows grouped by task where the guide
 * names tasks (docs-api-guide.ts), otherwise into properties, methods and
 * events when there is more than one of these. An index of tasks stands
 * before a long list.
 */
function render_members(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  members: readonly DeclarationMember[],
  routes: DocumentationLinkRoutes,
  aliases: ReadonlyMap<string, UnionAlias>,
): string {
  const search_targets = new Set<string>(
    REQUIRED_SEARCH_TARGETS.filter(
      (target) =>
        target.packageName === pkg.name &&
        target.subpath === entry.subpath &&
        target.owner === item.name,
    ).map(({ term }) => term),
  );
  const member_docs = new Map(
    rendered_member_docs(item).map((member) => [member.name, member.documentation]),
  );
  const context = type_table_context(pkg, entry, item, routes);
  const used_ids = new Set<string>();
  const rows = members.map((member, index) => {
    // Overload rows repeat a member name. The first row keeps the member ID
    // that the index and other pages link to, and the documentation; each
    // later row gets a suffix, so no two elements share an ID.
    const member_id = `${anchor(item.name)}-${anchor(member.name) || index + 1}`;
    const is_first = !used_ids.has(member_id);
    let id = member_id;
    for (let overload = 2; used_ids.has(id); overload += 1) id = `${member_id}-${overload}`;
    used_ids.add(id);
    const documentation = is_first ? member_docs.get(member.name) : undefined;
    const is_search_target = search_targets.has(member.name);
    const row: TypeRow = {
      id,
      field: member_field(member, aliases),
      documentation:
        documentation === undefined
          ? undefined
          : documentation.replaceAll(/\{@link\s+([^\s|}]+)\s*\|\s*([^}]+)\}/g, "{@link $1|$2}"),
      extra:
        documentation === undefined
          ? undefined
          : member_extra(
              documentation_parts(documentation, pkg, entry, item, routes),
              pkg,
              entry,
              item,
              routes,
            ),
      searchAnchor:
        is_first && is_search_target
          ? `<h4 id="${member.name.toLowerCase()}" class="api-search-anchor">${html(member.name)}</h4>`
          : undefined,
      weight: is_search_target ? 10 : 1,
    };
    return { row, name: member.name, group: member_group(member) };
  });

  // A type that is mostly functions, or a class, is something the reader calls.
  const methods = rows.filter((each) => each.group === "Methods").length;
  const is_given = item.kind === "class" || methods > rows.length / 2;
  const tasks = member_tasks(item, members);
  const kinds = MEMBER_GROUPS.filter((title) => rows.some((each) => each.group === title));
  if (tasks !== undefined) {
    const groups = tasks.map((task) => ({
      isGiven: is_given,
      title: task.task,
      id: `members-${anchor(task.task)}`,
      rows: task.members.flatMap((name) =>
        rows.filter((each) => each.name === name).map(({ row }) => row),
      ),
    }));
    return [
      table_heading("Members", kinds.map(anchor)),
      "",
      renderTypeTable(item.name, groups, context),
      "",
    ].join("\n");
  }
  const groups = kinds.map((title) => ({
    title,
    id: anchor(title),
    rows: rows.filter((each) => each.group === title).map(({ row }) => row),
    isGiven: is_given,
  }));
  return [
    table_heading("Members", groups.length === 1 ? kinds.map(anchor) : []),
    "",
    // One kind of member needs no heading of its own.
    renderTypeTable(
      item.name,
      groups.length === 1 ? [{ rows: groups[0]?.rows ?? [], isGiven: is_given }] : groups,
      context,
    ),
    "",
  ].join("\n");
}

/**
 * The cases of a union of objects, such as the operations of a transaction:
 * one row for each, with what it takes.
 */
function render_cases(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  cases: readonly TypeCase[],
  routes: DocumentationLinkRoutes,
): string {
  const docs = new Map(item.memberDocs.map((member) => [member.name, member.documentation]));
  const rows = cases.map(({ name, field }) => ({
    name: name.slice(1, -1),
    row: {
      id: `${anchor(item.name)}-${anchor(name.slice(1, -1))}`,
      field,
      documentation: docs.get(name),
    } satisfies TypeRow,
  }));
  const tasks = API_MEMBER_TASKS[item.name];
  const groups =
    tasks === undefined
      ? [{ rows: rows.map(({ row }) => row) }]
      : tasks.map((task) => ({
          title: task.task,
          id: `cases-${anchor(task.task)}`,
          rows: task.members.flatMap((name) => rows.find((each) => each.name === name)?.row ?? []),
        }));
  return [
    table_heading("Variants"),
    "",
    renderTypeTable(
      item.name,
      groups,
      { ...type_table_context(pkg, entry, item, routes), common: API_COMMON_FIELDS[item.name] },
      "cases",
    ),
    "",
  ].join("\n");
}

/**
 * A member's row. The checker writes a named list of values out at every use;
 * a long one gets its name back. A constructor or an index signature has no
 * parts to read: its row is its signature.
 */
function member_field(
  member: DeclarationMember,
  aliases: ReadonlyMap<string, UnionAlias>,
): TypeField {
  const { field, name, signature } = member;
  if (field === undefined) {
    const plain = signature.replace(/;$/, "");
    return {
      name,
      words: [{ text: plain, role: "type" }],
      groups: [],
      isOptional: true,
      isReadonly: false,
      plain,
    };
  }
  const variants = string_literal_union_variants(member_type_parts(signature)?.type ?? "");
  const alias = variants === undefined ? undefined : aliases.get(literal_union_key(variants));
  return alias === undefined || (variants?.length ?? 0) <= MOST_CHOICES
    ? field
    : { ...field, words: [{ text: alias.name, role: "type" }], groups: [] };
}

/** Page slugs by entry point, worked out once per entry: a slug depends on its neighbours' names. */
const entry_page_slugs = new WeakMap<ApiEntryPoint, ReadonlyMap<string, string>>();

/**
 * Where an export's page lives under the docs content root, without the
 * extension: `api/<entry>/<slug>`. Names that fold to one slug get a kind
 * suffix (api-page-slugs.ts).
 */
export function symbolPagePath(pkg: ApiPackage, entry: ApiEntryPoint, item: ApiExport): string {
  let slugs = entry_page_slugs.get(entry);
  if (slugs === undefined) {
    slugs = apiPageSlugs(entry.exports);
    entry_page_slugs.set(entry, slugs);
  }
  const slug = slugs.get(item.name);
  if (slug === undefined) {
    throw new Error(`${pkg.name} ${entry.subpath} does not export ${item.name}`);
  }
  return `api/${entrySlug(pkg.name, entry.subpath)}/${slug}`;
}

function symbol_route(pkg: ApiPackage, entry: ApiEntryPoint, item: ApiExport): string {
  return `/docs/${symbolPagePath(pkg, entry, item)}/`;
}

/** Cells beside an API page's title, itself and "All of …" included. */
const MOST_NEARBY = 8;

/** The names of our types in a row or a signature, in the order they stand there. */
function named_types(words: readonly TypeWord[]): string[] {
  return words.filter((piece) => piece.role === "type").map((piece) => piece.text);
}

/**
 * The head of a symbol's page. Its neighbours are what the symbol's own
 * comment and declaration name: `@see`, then the types in its signature or
 * its fields. A table in groups shows its groups there instead.
 */
function api_head(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  shape: DeclarationShape,
  lead: string,
  parts: DocumentationParts,
  routes: DocumentationLinkRoutes,
): ApiHead {
  const context = type_table_context(pkg, entry, item, routes);
  const { call } = shape;
  const plain = parseableDeclaration(item)
    .replace(/^(?:export\s+)?(?:declare\s+)?(?:function\s+)?/, "")
    .replace(/\s+/g, " ")
    .replace(/;$/, "");
  const label = entryLabel(pkg, entry);
  const all = { label: `All of ${label}`, href: entry_route(pkg, entry) };
  const tasks = API_MEMBER_TASKS[item.name];
  const is_grouped =
    tasks !== undefined &&
    (shape.cases !== undefined || member_tasks(item, rendered_members(item)) !== undefined);
  const see = [...item.documentation.matchAll(/@see\s+(?:\{@link\s+)?([\w$]+)(?=[\s|}]|$)/g)].map(
    ([, name]) => name ?? "",
  );
  const types =
    call === undefined
      ? shape.members.flatMap((member) => named_types(member.field?.words ?? []))
      : [
          ...call.parameters.flatMap((field) => named_types(field.words)),
          ...named_types(call.returns),
        ];
  const related = [...new Set([...see, ...types])]
    .filter((name) => name !== item.name)
    .flatMap((name) => {
      const route = context.named(name)?.route;
      return route === undefined ? [] : [{ label: name, href: route }];
    });
  const own = { label: item.name, href: symbol_route(pkg, entry, item) };
  return {
    lead: context.prose(lead.replace(/\s+/g, " ").trim()),
    syntax:
      call === undefined
        ? undefined
        : [
            `<span class="tok-function">${html(item.name)}</span>`,
            `(${call.parameters.map((field) => html(field.name)).join(", ")}) → `,
            wordsHtml(call.returns, context),
          ].join(""),
    bar: {
      name: item.name,
      text:
        item.kind === "interface" || item.kind === "class" ? `${item.kind} ${item.name}` : plain,
    },
    find: shape.cases !== undefined && is_grouped ? "operation" : undefined,
    nearby: is_grouped
      ? {
          label: "Groups",
          links: (tasks ?? []).map((task) => ({
            label: task.task,
            href: `#${shape.cases === undefined ? "members" : "cases"}-${anchor(task.task)}`,
            count: task.members.length,
          })),
        }
      : { label: "Related", links: [own, ...related.slice(0, MOST_NEARBY - 2), all] },
  };
}

export async function renderSymbolPage(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  item: ApiExport,
  routes: DocumentationLinkRoutes = new Map(),
  consumers: ConsumerIndex = EMPTY_CONSUMER_INDEX,
): Promise<string> {
  const label = entryLabel(pkg, entry);
  const source = repository_source_path(package_source_path(pkg.name, item.source), item.name);
  const parts = documentation_parts(
    item.documentation.trim() || "Source summary unavailable; docs:check rejects this omission.",
    pkg,
    entry,
    item,
    routes,
  );
  const summary = resolve_documentation_links(parts.body, pkg, entry, item, routes);
  // The head shows the first paragraph; the rest opens the page.
  const [lead = "", ...paragraphs] = parts.body.split(/\n\s*\n/);
  const declaration = parseableDeclaration(item);
  await prepareDeclarationShapes([declaration]);
  const shape = declaration_shape(declaration);
  const title = `${item.name} | ${label}`;
  const description = symbol_description(item.name, item.kind, label, compact_summary(summary));
  const aliases = await union_alias_index(pkg, entry, routes);
  const fields = item.kind === "function" ? functionFields(item.signature, item.name) : undefined;
  // A variants section earns its space only for structured unions; scalar
  // unions read best inline in the (expanded) declaration, where identifiers
  // are highlighted, hoverable, and linked.
  const structured_variants = shape.variants.some((variant) => variant.includes("{"))
    ? shape.variants
    : [];
  // A constant or a plain alias is its declaration, which opens the page. Any
  // other symbol has its rows, and its short form stands under the title: the
  // declaration closes the page, collapsed.
  const is_declaration_primary =
    fields === undefined && shape.members.length === 0 && structured_variants.length === 0;
  const declaration_section = [
    "## Declaration",
    "",
    await render_declaration(
      // `declare` is parser scaffolding, not information a reader needs.
      shape.formatted.replace(/^declare /, ""),
      is_declaration_primary,
    ),
    "",
  ];

  const members = rendered_members(item);
  // What the symbol takes or holds comes first, then how it is used.
  const body = [
    frontmatter(title, description, {
      kind: item.kind,
      // A long symbol and entry point overflow a search result. Without the scope
      // the entry point still tells apart a symbol that two entry points export.
      headTitle:
        title.length > SEARCH_TITLE_LIMIT
          ? `${item.name} | ${label.replace(/^@sheetwrite\//, "")}`
          : undefined,
      api: api_head(pkg, entry, item, shape, lead, parts, routes),
    }).trimEnd(),
    `<!-- api-export:${pkg.name}|${entry.subpath}|${item.name} -->`,
    "",
    resolve_documentation_links(paragraphs.join("\n\n"), pkg, entry, item, routes),
    "",
    ...(is_declaration_primary ? declaration_section : []),
  ];
  if (fields !== undefined) {
    body.push(render_function_fields(fields, parts, pkg, entry, item, routes));
  }
  if (members.length > 0) {
    body.push(render_members(pkg, entry, item, members, routes, aliases), "");
  }
  if (shape.cases !== undefined) {
    body.push(render_cases(pkg, entry, item, shape.cases, routes), "");
  } else if (structured_variants.length > 0) {
    body.push(
      `## Variants <span class="api-count" data-pagefind-ignore>${structured_variants.length}</span>`,
      "",
      '<div class="api-variant-list" data-pagefind-ignore>',
    );
    for (const variant of structured_variants) {
      const formatted = await formatTypeExpression(variant);
      // A union variant is a type, which the type grammar colours on its own.
      body.push(
        '<div class="api-variant">',
        "",
        "```ts-type generated",
        formatted,
        "```",
        "",
        "</div>",
      );
    }
    body.push("</div>", "");
  }

  if (parts.examples.length > 0) {
    body.push(
      "## Examples",
      "",
      ...parts.examples.map((example) =>
        resolve_documentation_links(example, pkg, entry, item, routes),
      ),
      "",
    );
  }
  if (parts.related.length > 0) {
    body.push(
      "## See also",
      "",
      resolve_documentation_links(parts.related.join("\n"), pkg, entry, item, routes),
      "",
    );
  }

  body.push(
    ...(is_declaration_primary ? [] : declaration_section),
    render_referenced_by(pkg, item, consumers),
    "",
    '<dl class="api-metadata" data-pagefind-ignore>',
    source_row(source),
    "</dl>",
  );
  return `${body.join("\n").trimEnd()}\n`;
}

/** The metadata row linking a page's source file in the repository; build output has no link. */
function source_row(source: string): string {
  if (BUILD_OUTPUT.test(source)) {
    return `<div><dt>Source</dt><dd><code>${html(source)}</code> (generated at build time)</dd></div>`;
  }
  return `<div><dt>Source</dt><dd><a href="${html(repositorySourceUrl(source))}"><code>${html(source)}</code></a></dd></div>`;
}

const EXPORT_COUNT_LIST = new Intl.ListFormat("en", { type: "conjunction" });

/** An entry point's exports counted by kind: "11 classes, 70 functions and 32 variables". */
function kind_counts(entry: ApiEntryPoint): string {
  const counts = [...Map.groupBy(entry.exports, (item) => item.kind)]
    .sort(([left], [right]) => left.localeCompare(right))
    .map(([kind, items]) => {
      const plural = (KIND_LABELS[kind] ?? `${kind}s`).toLowerCase();
      return `${items.length} ${items.length === 1 ? kind : plural}`;
    });
  return EXPORT_COUNT_LIST.format(counts);
}

/**
 * An entry page's lead: what the entry point is for, in one plain sentence
 * (docs-api-guide.ts); the counts sit with the full list. Entries apps do not
 * import say what they hold.
 */
function entry_lead(pkg: ApiPackage, entry: ApiEntryPoint, label: string): string {
  const purpose =
    entry.subpath === "." ? API_PACKAGES[pkg.name]?.purpose : API_ENTRY_PURPOSES[label];
  if (purpose !== undefined) return purpose.replaceAll("`", "");
  if (entry.kind === "asset") return `${label} is a CSS or binary asset entry point.`;
  if (entry.exports.length === 0) return `${label} exports no named symbols.`;
  return `The ${entry.exports.length} exports of ${label}, by kind: ${kind_counts(entry)}.`;
}

/** A package's entry point by its import path (`@sheetwrite/core/shell`). */
function find_entry(
  manifest: PublicApiManifest,
  label: string,
): { pkg: ApiPackage; entry: ApiEntryPoint } | undefined {
  for (const pkg of manifest.packages) {
    const entry = pkg.entryPoints.find((candidate) => entryLabel(pkg, candidate) === label);
    if (entry !== undefined) return { pkg, entry };
  }
  return undefined;
}

function entry_route(pkg: ApiPackage, entry: ApiEntryPoint): string {
  return `/docs/api/${entrySlug(pkg.name, entry.subpath)}/`;
}

/** A guide name's link (`createGrid`, `Grid.setChart`), or undefined when the API has no such name. */
function name_ref_link(manifest: PublicApiManifest, ref: ApiNameRef): string | undefined {
  const split = ref.lastIndexOf(":");
  const found = find_entry(manifest, ref.slice(0, split));
  const [name = "", member] = ref.slice(split + 1).split(".", 2);
  const item = found?.entry.exports.find((candidate) => candidate.name === name);
  if (found === undefined || item === undefined) return undefined;
  if (member === undefined) {
    return `<a href="${symbol_route(found.pkg, found.entry, item)}"><code>${html(name)}</code></a>`;
  }
  if (!has_rendered_member(item, member)) return undefined;
  // The member card's id, as render_members gives it.
  const route = `${symbol_route(found.pkg, found.entry, item)}#${anchor(item.name)}-${anchor(member)}`;
  return `<a href="${route}"><code>${html(`${name}.${member}`)}</code></a>`;
}

/** An export of `entry` as a link to its page, or undefined when the entry has no such export. */
function entry_name_link(pkg: ApiPackage, entry: ApiEntryPoint, name: string): string | undefined {
  const item = entry.exports.find((candidate) => candidate.name === name);
  return item === undefined
    ? undefined
    : `<a href="${symbol_route(pkg, entry, item)}"><code>${html(name)}</code></a>`;
}

/** Links joined as a list, leaving out names the API does not have (apiGuideIssues reports them). */
function link_list(links: readonly (string | undefined)[]): string {
  return links.filter((link) => link !== undefined).join(", ");
}

/**
 * Names in the hand-written guide (docs-api-guide.ts) that the API does not
 * have, and packages without a front-page row: generation fails on any.
 */
export function apiGuideIssues(manifest: PublicApiManifest): string[] {
  const issues: string[] = [];
  const package_names = new Set(manifest.packages.map((pkg) => pkg.name));
  for (const name of package_names) {
    if (API_PACKAGES[name] === undefined) issues.push(`${name} has no row in API_PACKAGES`);
  }
  for (const name of Object.keys(API_PACKAGES)) {
    if (!package_names.has(name)) issues.push(`API_PACKAGES names ${name}, which is not published`);
  }
  for (const choice of API_IMPORT_CHOICES) {
    for (const label of choice.entries) {
      if (find_entry(manifest, label) === undefined) {
        issues.push(`API_IMPORT_CHOICES "${choice.job}": no entry point ${label}`);
      }
    }
    for (const ref of [...choice.names, ...(choice.pieces ?? [])]) {
      if (name_ref_link(manifest, ref) === undefined) {
        issues.push(`API_IMPORT_CHOICES "${choice.job}": no public name ${ref}`);
      }
    }
  }
  for (const [label, guide] of Object.entries(API_ENTRY_GUIDES)) {
    const found = find_entry(manifest, label);
    if (found === undefined) {
      issues.push(`API_ENTRY_GUIDES: no entry point ${label}`);
      continue;
    }
    const names = [
      ...guide.start.map(({ name }) => name),
      ...(guide.tasks ?? []).flatMap((task) => task.names),
    ];
    for (const name of names) {
      if (entry_name_link(found.pkg, found.entry, name) === undefined) {
        issues.push(`API_ENTRY_GUIDES: ${label} exports no ${name}`);
      }
    }
  }
  const imported_entries = manifest.packages.flatMap((pkg) =>
    pkg.entryPoints
      .filter(
        (entry) =>
          entry.subpath !== "." && entry.kind !== "asset" && entry.classification === "supported",
      )
      .map((entry) => entryLabel(pkg, entry)),
  );
  for (const label of imported_entries) {
    if (API_ENTRY_PURPOSES[label] === undefined) {
      issues.push(`${label} has no line in API_ENTRY_PURPOSES`);
    }
  }
  for (const label of Object.keys(API_ENTRY_PURPOSES)) {
    if (!imported_entries.includes(label)) {
      issues.push(`API_ENTRY_PURPOSES names ${label}, which is not an entry apps import`);
    }
  }
  const core = find_entry(manifest, "@sheetwrite/core");
  for (const [name, tasks] of Object.entries(API_MEMBER_TASKS)) {
    const item = core?.entry.exports.find((candidate) => candidate.name === name);
    if (item === undefined) {
      issues.push(`API_MEMBER_TASKS: @sheetwrite/core exports no ${name}`);
      continue;
    }
    // A union's cases are listed by task as members are.
    const cases = declaration_shape(parseableDeclaration(item)).cases ?? [];
    const members = new Set([
      ...rendered_members(item).map((member) => member.name),
      ...cases.map(({ name }) => name.slice(1, -1)),
    ]);
    const placed = tasks.flatMap((task) => task.members);
    for (const member of members) {
      if (!placed.includes(member)) issues.push(`API_MEMBER_TASKS: ${name}.${member} has no task`);
    }
    for (const [index, member] of placed.entries()) {
      if (!members.has(member)) issues.push(`API_MEMBER_TASKS: ${name} has no member ${member}`);
      else if (placed.indexOf(member) !== index) {
        issues.push(`API_MEMBER_TASKS: ${name}.${member} is in two tasks`);
      }
    }
  }
  return issues;
}

/**
 * The opening of a guided entry point's page: "Start here" (the few names to
 * open first, each with why) and "By task" (the names for each job, with the
 * guide that explains it). The symbol filter hides both while a query runs,
 * so its matches sit at the top.
 */
function render_entry_guide(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  guide: ApiEntryGuide | undefined,
): string[] {
  if (guide === undefined) return [];
  const start = guide.start.flatMap(({ name, says }) => {
    const item = entry.exports.find((candidate) => candidate.name === name);
    return item === undefined
      ? []
      : [
          `<li><a href="${symbol_route(pkg, entry, item)}"><span class="api-symbol-badge" data-kind="${item.kind}" aria-hidden="true">${item.kind.charAt(0).toUpperCase()}</span><code>${html(name)}</code><span>${html(says)}</span></a></li>`,
        ];
  });
  const task_rows = (guide.tasks ?? []).map(
    (task) =>
      `<tr><th scope="row">${html(task.job)}</th><td><span class="api-names">${task.names
        .map((name) => entry_name_link(pkg, entry, name))
        .filter((link) => link !== undefined)
        .join(
          " ",
        )}</span></td><td><a href="${task.guide.href}">${html(task.guide.label)}</a></td></tr>`,
  );
  const by_task =
    task_rows.length === 0
      ? []
      : [
          "## By task",
          "",
          '<table class="api-choose api-choose--tasks">',
          "<thead><tr><th>Task</th><th>Names</th><th>Guide</th></tr></thead>",
          `<tbody>${task_rows.join("")}</tbody>`,
          "</table>",
          "",
        ];
  return [
    '<div class="api-guide">',
    "",
    "## Start here",
    "",
    `<ul class="api-start">${start.join("")}</ul>`,
    "",
    ...by_task,
    "</div>",
    "",
  ];
}

export function renderEntryPage(
  pkg: ApiPackage,
  entry: ApiEntryPoint,
  routes: DocumentationLinkRoutes = new Map(),
): string {
  const label = entryLabel(pkg, entry);
  // A supported entry point needs no label; the others say what they are for.
  const status =
    entry.classification === "supported"
      ? undefined
      : entry.classification === "internal"
        ? "Internal/transitive entry point; application code normally does not import it directly"
        : entry.classification === "test-only"
          ? "Testing-only public entry point"
          : "CSS or binary asset entry point";
  const body = [
    frontmatter(label, entry_lead(pkg, entry, label), {
      symbols: entry.kind === "asset" ? undefined : entry.exports.length,
    }).trimEnd(),
    ...render_entry_guide(pkg, entry, API_ENTRY_GUIDES[label]),
    ...(entry.kind === "asset" || entry.exports.length === 0
      ? []
      : [
          `## Every export, by kind <span class="api-count" data-pagefind-ignore>${entry.exports.length}</span>`,
          "",
          `${kind_counts(entry)}.`,
          "",
        ]),
    `${status === undefined ? "" : `**${status}.** `}Import this entry point as \`${label}\`.`,
    "",
    ...(entry.source === undefined
      ? []
      : [
          '<dl class="api-metadata" data-pagefind-ignore>',
          source_row(package_source_path(pkg.name, entry.source)),
          "</dl>",
          "",
        ]),
  ];
  if (entry.kind === "asset") {
    body.push(
      "This package export is an asset rather than a TypeScript module. It is tracked here so package drift cannot bypass documentation review.",
      "",
    );
  } else if (entry.exports.length === 0) {
    body.push("This TypeScript entry point intentionally exports no named symbols.", "");
  } else {
    const groups = Map.groupBy(entry.exports, (item) => item.kind);
    for (const [kind, items] of [...groups].sort(([left], [right]) => left.localeCompare(right))) {
      body.push(
        `### ${KIND_LABELS[kind] ?? `${kind}s`} <span class="api-count" data-pagefind-ignore>${items.length}</span>`,
        "",
        '<div class="api-symbol-grid">',
        ...items.map((item) => {
          const summary = compact_summary(documentation_markdown(pkg, entry, item, routes));
          return [
            `<a class="api-symbol-card" href="${symbol_route(pkg, entry, item)}">`,
            `<span class="api-symbol-card__head"><span class="api-symbol-badge" data-kind="${item.kind}" aria-hidden="true">${item.kind.charAt(0).toUpperCase()}</span><code>${html(item.name)}</code></span>`,
            `<span class="api-symbol-card__desc">${html(summary)}</span>`,
            "</a>",
          ].join("");
        }),
        "</div>",
        "",
      );
    }
  }
  return `${body.join("\n").trimEnd()}\n`;
}

/** The reference pages every entry point follows, in the order a reader needs them. */
const API_RULES: readonly {
  readonly title: string;
  readonly href: string;
  readonly says: string;
}[] = [
  {
    title: "API contract",
    href: "/docs/reference/api-contract/",
    says: "what stays stable, what supported, internal and test-only mean, and how names are retired.",
  },
  {
    title: "Document operations",
    href: "/docs/reference/document-operations/",
    says: "every change is an operation in a transaction, applied or rejected whole.",
  },
  {
    title: "Events",
    href: "/docs/reference/events/",
    says: "what the grid reports, and in which order.",
  },
  {
    title: "Errors",
    href: "/docs/reference/errors/",
    says: "each failure has a stable code and a typed error.",
  },
];

/** A package's glyph as static HTML, drawn the way components/Glyph.tsx draws it. */
function glyph_html(name: GlyphName): string {
  const glyph = glyphMarkup(name);
  return glyph.kind === "sheet"
    ? `<span aria-hidden="true" class="sw-glyph" style="${glyph.style}"></span>`
    : `<svg aria-hidden="true" class="sw-glyph"><use href="${glyph.href}"></use></svg>`;
}

export function renderApiIndex(manifest: PublicApiManifest): string {
  const choice_rows = API_IMPORT_CHOICES.map((choice) => {
    const imports = link_list(
      choice.entries.map((label) => {
        const found = find_entry(manifest, label);
        return found === undefined
          ? undefined
          : `<a href="${entry_route(found.pkg, found.entry)}"><code>${html(label)}</code></a>`;
      }),
    );
    const names = link_list(choice.names.map((ref) => name_ref_link(manifest, ref)));
    const pieces =
      choice.pieces === undefined
        ? ""
        : `, or one piece: ${link_list(choice.pieces.map((ref) => name_ref_link(manifest, ref)))}`;
    return `<tr><th scope="row">${html(choice.job)}</th><td>${imports}</td><td>${names}${pieces}</td></tr>`;
  });
  const package_rows = Object.entries(API_PACKAGES).flatMap(([name, guide]) => {
    const pkg = manifest.packages.find((candidate) => candidate.name === name);
    const root = pkg?.entryPoints.find((entry) => entry.subpath === ".");
    if (pkg === undefined || root === undefined) return [];
    // The other code entry points apps import; assets and internal entries are on Package entry points.
    const entries = pkg.entryPoints
      .filter(
        (entry) =>
          entry.subpath !== "." && entry.kind !== "asset" && entry.classification === "supported",
      )
      .map(
        (entry) =>
          `<a href="${entry_route(pkg, entry)}"><code>${html(entry.subpath.slice(1))}</code></a>`,
      );
    const purpose = html(guide.purpose).replace(/`([^`]+)`/g, "<code>$1</code>");
    return [
      [
        '<li class="api-package">',
        `<a class="api-package__name" href="${entry_route(pkg, root)}">${glyph_html(guide.glyph)}<code>${html(name)}</code></a>`,
        `<p class="api-package__purpose">${purpose}</p>`,
        entries.length === 0 ? "" : `<p class="api-package__entries">${entries.join(" ")}</p>`,
        "</li>",
      ].join(""),
    ];
  });
  const every_entry = manifest.packages.flatMap((pkg) => pkg.entryPoints);
  const assets = every_entry.filter((entry) => entry.kind === "asset").length;
  const not_for_apps = every_entry.filter(
    (entry) => entry.kind !== "asset" && entry.classification !== "supported",
  ).length;
  const lines = [
    frontmatter(
      "API reference",
      "Which package and entry point to import for the job at hand, the rules they all follow, and every public name.",
    ).trimEnd(),
    "Start from what you are building. Each row names the entry point to import and the first names to reach for; the packages follow.",
    "",
    "## Which entry do I import?",
    "",
    '<table class="api-choose api-choose--entries">',
    "<thead><tr><th>You want to</th><th>Import</th><th>Start with</th></tr></thead>",
    `<tbody>${choice_rows.join("")}</tbody>`,
    "</table>",
    "",
    "## The rules every entry follows",
    "",
    ...API_RULES.map((rule) => `- [${rule.title}](${rule.href}): ${rule.says}`),
    "",
    "## Every package",
    "",
    `<ul class="api-packages">${package_rows.join("")}</ul>`,
    "",
    "## Stylesheets and other files",
    "",
    `The packages also ship ${assets} stylesheets, icon files and engine files, and ${not_for_apps} entry points that apps do not import. [Package entry points](/docs/reference/package-entry-points/) lists every one.`,
  ];
  return `${lines.join("\n").trimEnd()}\n`;
}

export function renderEntryPointInventory(manifest: PublicApiManifest): string {
  const lines = [
    frontmatter(
      "Package entry-point inventory",
      "Compiler-backed classification of every publishable Sheetwrite package export.",
    ).trimEnd(),
    "> Generated from package `exports` maps by `bun run docs:generate`.",
    "",
    "| Package entry point | Target | Classification | API page |",
    "| --- | --- | --- | --- |",
  ];
  for (const pkg of manifest.packages) {
    for (const entry of pkg.entryPoints) {
      lines.push(
        `| \`${entryLabel(pkg, entry)}\` | \`${entry.target}\` | ${entry.classification} | [Reference](/docs/api/${entrySlug(pkg.name, entry.subpath)}/) |`,
      );
    }
  }
  return `${lines.join("\n")}\n`;
}

export function renderMovedGuides(): string {
  const lines = [
    frontmatter(
      "Moved pages",
      "Where each moved documentation page and each former repository guide lives now.",
    ).trimEnd(),
    "Old addresses keep working: each one opens its new page. A link to a heading of an old page opens the page that holds that heading now.",
    "",
    "## Moved documentation pages",
    "",
    "| Old address | New address |",
    "| --- | --- |",
    ...Object.entries(MOVED_PAGES).map(
      ([old_route, page]) => `| \`${old_route}\` | [${page.to}](${page.to}) |`,
    ),
    "",
    "## Former repository guides",
    "",
    "Each guide that was a file in the repository has a page in the docs site.",
    "",
    '<div class="sw-card-group sw-moved-guides" data-cols="2">',
  ];
  const guides = new Map<string, string[]>();
  for (const [old_path, route] of Object.entries(MIGRATION_ROUTES)) {
    guides.set(route, [...(guides.get(route) ?? []), old_path]);
  }
  for (const [route, old_paths] of guides) {
    const title = readableId(route.split("/").filter(Boolean).at(-1) ?? route);
    lines.push(
      `<a class="sw-doc-card" href="${html(route)}"><span class="sw-card__title">${html(title)}</span><span class="sw-card__body">${old_paths.map((path) => `<code>${html(path)}</code>`).join(" ")}</span></a>`,
    );
  }
  lines.push("</div>");
  return `${lines.join("\n")}\n`;
}

/**
 * Every moved page must forward to a page and heading that exist, and must not
 * also keep its own content (the old address would then never forward).
 */
export function movedPageIssues(
  movedPages: Readonly<Record<string, MovedPage>>,
  documents: readonly MarkdownDocument[],
  movedHeadings: Readonly<Record<string, Readonly<Record<string, string>>>> = {},
): string[] {
  const failures: string[] = [];
  const anchors_of = (route: string): Set<string> | undefined => {
    // The home page is a route of its own, with no Markdown.
    if (route === "/") return new Set();
    const path = contentPathForRoute(route, documents);
    const document = documents.find((item) => item.path === path);
    return document === undefined ? undefined : headingAnchors(document.content);
  };
  const resolves = (link: string): boolean => {
    const [route = "", fragment] = link.split("#", 2);
    if (route === "/") return true;
    const anchors = anchors_of(route);
    if (anchors === undefined) return false;
    return fragment === undefined || anchors.has(fragment);
  };
  for (const [old_route, page] of Object.entries(movedPages)) {
    if (contentPathForRoute(old_route, documents) !== undefined) {
      failures.push(`moved page still has content: ${old_route}`);
    }
    if (!resolves(page.to))
      failures.push(`moved page ${old_route} forwards to a missing page: ${page.to}`);
    for (const [anchor, target] of Object.entries(page.anchors)) {
      if (!resolves(target)) {
        failures.push(`moved page ${old_route}#${anchor} forwards to a missing target: ${target}`);
      }
    }
  }
  // A heading that left a page which kept its address: the heading must be
  // gone from that page, or forwarding would take readers away from it.
  for (const [route, headings] of Object.entries(movedHeadings)) {
    const kept = anchors_of(route);
    if (kept === undefined) {
      failures.push(`moved headings name a missing page: ${route}`);
      continue;
    }
    for (const [anchor, target] of Object.entries(headings)) {
      if (kept.has(anchor)) failures.push(`moved heading is still on its page: ${route}#${anchor}`);
      if (!resolves(target)) {
        failures.push(`moved heading ${route}#${anchor} forwards to a missing target: ${target}`);
      }
    }
  }
  return failures;
}

/** What a package's reference pages show without a description. */
export interface UndocumentedApi {
  readonly packageName: string;
  /** Members of interfaces and classes with no doc comment (`Owner.member`; overloads once). */
  readonly members: readonly string[];
  /**
   * Function parameters with neither an `@param` nor a documented type to fall
   * back on (`fn(name)`). Once a function has one `@param`, every parameter
   * needs its own, because the code hover panel lists only the tagged ones.
   */
  readonly parameters: readonly string[];
  /**
   * Functions whose return value has neither `@returns` nor a documented type;
   * `void` and `Promise<void>` return nothing to describe.
   */
  readonly returns: readonly string[];
}

/**
 * The members, parameters and return values each package's reference shows
 * without a description, by the rules the pages render with.
 * A symbol re-exported from several entry points counts once. Declaration
 * shapes must be prepared ({@link prepareDeclarationShapes}).
 */
export function undocumentedApi(
  manifest: PublicApiManifest,
  routes: DocumentationLinkRoutes = documentationLinkRoutes(manifest),
): UndocumentedApi[] {
  return manifest.packages.map((pkg) => {
    const members = new Set<string>();
    const parameters = new Set<string>();
    const returns = new Set<string>();
    for (const entry of pkg.entryPoints) {
      for (const item of entry.exports) {
        const member_docs = new Set(
          rendered_member_docs(item)
            .filter((member) => member.documentation.trim() !== "")
            .map((member) => member.name),
        );
        for (const member of rendered_members(item)) {
          if (!member_docs.has(member.name)) members.add(`${item.name}.${member.name}`);
        }
        const fields =
          item.kind === "function" ? functionFields(item.signature, item.name) : undefined;
        if (fields === undefined) continue;
        const parts = documentation_parts(item.documentation, pkg, entry, item, routes);
        const tagged = parts.parameters.size > 0;
        for (const parameter of fields.parameters) {
          const name = parameter.name.replace(/^\.\.\./, "");
          const described = tagged
            ? parts.parameters.get(name)
            : field_type_summary(parameter.type, pkg, routes);
          if (described === undefined || described === "") parameters.add(`${item.name}(${name})`);
        }
        if (returns_nothing(fields.returns)) continue;
        const described = parts.returns ?? field_type_summary(fields.returns, pkg, routes);
        if (described === undefined || described === "") returns.add(item.name);
      }
    }
    return {
      packageName: pkg.name,
      members: [...members].sort(),
      parameters: [...parameters].sort(),
      returns: [...returns].sort(),
    };
  });
}
