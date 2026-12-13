import { mkdir, readFile, readdir, rename, rm, writeFile } from "node:fs/promises";
import { dirname, join, relative } from "node:path";

import type { ApiExport, ApiIssue, PublicApiManifest } from "./public-api.js";

export function validateManifest(value: unknown): ApiIssue[] {
  const malformed = (message: string): ApiIssue[] => [
    { code: "malformed-report", message: `Malformed public API report: ${message}` },
  ];
  if (value === null || typeof value !== "object") return malformed("root is not an object");
  const report = value as Partial<PublicApiManifest>;
  if (report.formatVersion !== 2) return malformed("formatVersion is not 2");
  if (!Array.isArray(report.packages) || report.packages.length === 0) {
    return malformed("packages is missing or empty");
  }
  for (const pkg of report.packages) {
    if (typeof pkg?.name !== "string" || pkg.name.length === 0)
      return malformed("package name missing");
    if (!Array.isArray(pkg.entryPoints) || pkg.entryPoints.length === 0) {
      return malformed(`${pkg.name} entryPoints is missing or empty`);
    }
    for (const entry of pkg.entryPoints) {
      if (typeof entry.subpath !== "string" || !Array.isArray(entry.exports)) {
        return malformed(`${pkg.name} contains a partial entry point`);
      }
      if (
        entry.classification !== "supported" &&
        entry.classification !== "internal" &&
        entry.classification !== "asset" &&
        entry.classification !== "test-only"
      ) {
        return malformed(`${pkg.name} ${entry.subpath} has no valid classification`);
      }
      const names = new Set<string>();
      for (const api_export of entry.exports) {
        if (
          typeof api_export?.name !== "string" ||
          typeof api_export.kind !== "string" ||
          typeof api_export.signature !== "string" ||
          !Array.isArray(api_export.owners) ||
          typeof api_export.source !== "string" ||
          !Array.isArray(api_export.jsDocTags) ||
          typeof api_export.documentation !== "string" ||
          !Array.isArray(api_export.memberDocs) ||
          api_export.memberDocs.some(
            (member) =>
              typeof member?.name !== "string" || typeof member.documentation !== "string",
          )
        ) {
          return malformed(`${pkg.name} ${entry.subpath} contains a partial export`);
        }
        if (names.has(api_export.name))
          return malformed(`${pkg.name} ${entry.subpath} repeats ${api_export.name}`);
        names.add(api_export.name);
      }
    }
  }
  return [];
}
/**
 * The reviewed public surface: every export of every TypeScript entry point,
 * keyed `package#entryPoint#name`, with its kind and declaration text.
 *
 * Each entry point is one file, `scripts/public-api/<package>/<entry>.txt`
 * (`index` for the root entry). The file holds one block per export, sorted by
 * name and separated by blank lines: `<kind> <name>`, then the declaration,
 * indented, with each member, element and top-level union arm on its own
 * line. Pull requests that change different exports, or different members of
 * one declaration, change lines with unchanged lines between them, so git
 * merges them.
 */
export interface PublicApiBaseline {
  exports: Record<string, string>;
}

const PUBLIC_API_BASELINE_DIRECTORY = "scripts/public-api";
const BASELINE_FILE_EXTENSION = ".txt";
const ROOT_ENTRY_FILE = "index";
const PACKAGE_SCOPE = "@sheetwrite/";
const BASELINE_COMMAND = "bun run api:baseline";
const DECLARATION_INDENT = "  ";
const BLOCK_HEADER = /^(\S+) (\S+)$/;
const DECLARATION_LINE = /^ {2,}\S(?:.*\S)?$/;

function invalid_baseline(reason: string): TypeError {
  return new TypeError(`Invalid public API baseline artifact: ${reason}`);
}

/** The baseline key of one export: `package#entryPoint#name`. */
function public_api_export_key(package_name: string, entry_point: string, name: string): string {
  return `${package_name}#${entry_point}#${name}`;
}

/** The baseline file of one entry point, relative to the baseline directory. */
function baseline_file(package_name: string, entry_point: string): string {
  const entry = entry_point === "." ? ROOT_ENTRY_FILE : entry_point.slice("./".length);
  if (
    !package_name.startsWith(PACKAGE_SCOPE) ||
    package_name.length === PACKAGE_SCOPE.length ||
    (entry_point !== "." && (!entry_point.startsWith("./") || entry === ROOT_ENTRY_FILE))
  ) {
    throw invalid_baseline(`${package_name} ${entry_point} has no baseline file name`);
  }
  return `${package_name.slice(PACKAGE_SCOPE.length)}/${entry}${BASELINE_FILE_EXTENSION}`;
}

function baseline_path(key: string): string {
  const [package_name = "", entry_point = ""] = key.split("#");
  return `${PUBLIC_API_BASELINE_DIRECTORY}/${baseline_file(package_name, entry_point)}`;
}

/** The package and entry point a baseline file lists, from its relative path. */
function entry_of_baseline_file(file: string): [string, string] {
  const [package_directory = "", ...entry] = file
    .slice(0, -BASELINE_FILE_EXTENSION.length)
    .split("/");
  const entry_path = entry.join("/");
  return [
    `${PACKAGE_SCOPE}${package_directory}`,
    entry_path === ROOT_ENTRY_FILE ? "." : `./${entry_path}`,
  ];
}

/**
 * Splits a one-line declaration so that each member of `{ }`, each element of
 * `[ ]`, each top-level union arm and each string literal arm of a member's
 * union starts its own line, indented by depth. Only a single space becomes a
 * line break, so the declaration is the first line joined to the other lines,
 * trimmed, with spaces: two declarations never render alike, and the stored
 * text is as strict as the declaration.
 */
function declaration_lines(signature: string): string[] {
  if (/[\n\r]|\s\s|^\s|\s$/.test(signature)) {
    throw invalid_baseline(`declaration is not one normalized line: ${signature.slice(0, 80)}`);
  }
  const lines: string[] = [];
  const open: string[] = [];
  let quote: string | undefined;
  let line_start = 0;
  let line_depth = 0;
  let depth = 0;
  for (let index = 0; index < signature.length; index++) {
    const char = signature[index];
    if (quote !== undefined) {
      if (char === "\\") index++;
      else if (char === quote) quote = undefined;
      continue;
    }
    switch (char) {
      case '"':
      case "'":
      case "`":
        quote = char;
        break;
      case "{":
      case "[":
        depth++;
        open.push(char);
        break;
      case "(":
      case "<":
        open.push(char);
        break;
      case "}":
      case "]":
        depth--;
        open.pop();
        break;
      case ")":
        open.pop();
        break;
      case ">":
        if (signature[index - 1] !== "=") open.pop();
        break;
      case " ": {
        const before = signature[index - 1];
        const after = signature[index + 1];
        const inner = open.at(-1);
        const union_arm =
          after === "|" &&
          signature[index + 2] === " " &&
          (open.length === 0 || (inner === "{" && signature[index + 3] === '"'));
        if (
          before === "{" ||
          after === "}" ||
          ((before === ";" || before === ",") && (inner === "{" || inner === "[")) ||
          union_arm
        ) {
          lines.push(DECLARATION_INDENT.repeat(line_depth) + signature.slice(line_start, index));
          line_start = index + 1;
          line_depth = union_arm ? depth + 1 : after === "}" || after === "]" ? depth - 1 : depth;
        }
        break;
      }
    }
  }
  lines.push(DECLARATION_INDENT.repeat(line_depth) + signature.slice(line_start));
  return lines;
}

/** One export's block: `<kind> <name>`, then its declaration lines, indented. */
function declaration_block(api_export: Pick<ApiExport, "name" | "kind" | "signature">): string {
  return [
    `${api_export.kind} ${api_export.name}`,
    ...declaration_lines(api_export.signature).map((line) => `${DECLARATION_INDENT}${line}`),
  ].join("\n");
}

/** Reads one entry point's blocks into `exports`, rejecting a file not in the written form. */
function read_baseline_file(file: string, text: string, exports: Record<string, string>): void {
  const [package_name, entry_point] = entry_of_baseline_file(file);
  if (!text.endsWith("\n")) throw invalid_baseline(`${file} does not end with a newline`);
  let previous: string | undefined;
  for (const block of text.slice(0, -1).split("\n\n")) {
    const [header = "", ...lines] = block.split("\n");
    const name = BLOCK_HEADER.exec(header)?.[2];
    if (
      name === undefined ||
      lines.length === 0 ||
      !lines.every((line) => DECLARATION_LINE.test(line))
    ) {
      throw invalid_baseline(
        `${file} holds a block that is not \`<kind> <name>\` and an indented declaration; run \`${BASELINE_COMMAND}\``,
      );
    }
    if (previous !== undefined && previous >= name) {
      throw invalid_baseline(`${file} does not list its exports once each, sorted by name`);
    }
    previous = name;
    exports[public_api_export_key(package_name, entry_point, name)] = block;
  }
}

/** Reads every baseline file and rejects a file that is not in the written form. */
export async function readPublicApiBaseline(repositoryRoot: string): Promise<PublicApiBaseline> {
  const directory = join(repositoryRoot, PUBLIC_API_BASELINE_DIRECTORY);
  const files = (await readdir(directory, { recursive: true, withFileTypes: true }))
    .filter((entry) => entry.isFile())
    .map((entry) => relative(directory, join(entry.parentPath, entry.name)))
    .sort();
  const exports: Record<string, string> = {};
  for (const file of files) {
    if (!file.endsWith(BASELINE_FILE_EXTENSION)) {
      throw invalid_baseline(`${file} is not a ${BASELINE_FILE_EXTENSION} baseline file`);
    }
    read_baseline_file(file, await readFile(join(directory, file), "utf8"), exports);
  }
  return { exports };
}

/** The baseline that accepts the manifest's exports and declarations as they are. */
export function baselineFromManifest(manifest: PublicApiManifest): PublicApiBaseline {
  const exports: Record<string, string> = {};
  for (const pkg of manifest.packages) {
    for (const entry of pkg.entryPoints) {
      if (entry.kind !== "typescript") continue;
      for (const api_export of entry.exports) {
        exports[public_api_export_key(pkg.name, entry.subpath, api_export.name)] =
          declaration_block(api_export);
      }
    }
  }
  return { exports };
}

/** Rewrites the baseline directory: one file per entry point, nothing else. */
export async function writePublicApiBaseline(
  repositoryRoot: string,
  manifest: PublicApiManifest,
): Promise<PublicApiBaseline> {
  const baseline = baselineFromManifest(manifest);
  const texts = new Map<string, string>();
  for (const key of Object.keys(baseline.exports).sort()) {
    const [package_name = "", entry_point = ""] = key.split("#");
    const file = baseline_file(package_name, entry_point);
    const text = texts.get(file);
    const block = `${baseline.exports[key]}\n`;
    texts.set(file, text === undefined ? block : `${text}\n${block}`);
  }
  const directory = join(repositoryRoot, PUBLIC_API_BASELINE_DIRECTORY);
  const staging = `${directory}.tmp`;
  await rm(staging, { recursive: true, force: true });
  for (const [file, text] of texts) {
    const path = join(staging, file);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, text);
  }
  await rm(directory, { recursive: true, force: true });
  await rename(staging, directory);
  return baseline;
}

function baseline_issue(code: ApiIssue["code"], key: string, problem: string): ApiIssue {
  const [package_name = "", entry_point = "", symbol = ""] = key.split("#");
  return {
    code,
    message: `${package_name} ${entry_point} ${symbol} ${problem}; review it, then run \`${BASELINE_COMMAND}\``,
    package: package_name,
    entryPoint: entry_point,
    symbol,
  };
}

/**
 * Compares the built API with the reviewed baseline: an export the baseline
 * does not list, a listed export the packages no longer have, and an export
 * whose kind or declaration changed are all issues until the baseline is
 * updated in the same change.
 */
export function checkPublicApiBaseline(
  manifest: PublicApiManifest,
  baseline: PublicApiBaseline,
): ApiIssue[] {
  const built = baselineFromManifest(manifest).exports;
  const issues: ApiIssue[] = [];
  for (const [key, block] of Object.entries(built)) {
    const reviewed = baseline.exports[key];
    if (reviewed === undefined) {
      issues.push(
        baseline_issue(
          "unlisted-export",
          key,
          `is exported but ${baseline_path(key)} does not list it`,
        ),
      );
    } else if (reviewed !== block) {
      issues.push(
        baseline_issue(
          "changed-signature",
          key,
          `changed its declaration from the one ${baseline_path(key)} lists`,
        ),
      );
    }
  }
  for (const key of Object.keys(baseline.exports)) {
    if (built[key] === undefined) {
      issues.push(
        baseline_issue(
          "removed-export",
          key,
          `is listed in ${baseline_path(key)} but no longer exported`,
        ),
      );
    }
  }
  return issues;
}
