/**
 * From a declaration that the type checker found to its page in the API
 * reference. A name alone doesn't say which `value` or `fill` is meant; the
 * file and line of its declaration do.
 */

import { readFileSync } from "node:fs";
import { posix } from "node:path";

import {
  type ApiManifestShape,
  type ApiSymbol,
  apiSymbols,
  type MemberReference,
} from "./api-reference-routes.js";
import type { Declaration } from "./sheetwrite-type-engine.js";

export interface ApiPlace {
  /** `Grid`, or `Grid.on` for a member that has a place of its own on the page. */
  label: string;
  route: string;
  /** The exported name, when the declaration is the export itself. */
  exported?: string;
  member?: MemberReference;
}

const TOP_LEVEL =
  /^(?:export )?(?:default )?(?:declare )?(?:abstract )?(?:class|interface|enum|function|const|let|type) ([\w$]+)/;
const MEMBER_NAME = /^(?:(?:readonly|static|get|set) )*["']?([\w$-]+)/;

/** `core/types/grid` for that module's source and for its built declarations. */
function module_key(path: string): string {
  return path.replace(/^([^/]+)\/(?:src|dist)\//, "$1/").replace(/(?:\.d)?\.tsx?$/, "");
}

function indent_of(line: string): number {
  return line.length - line.trimStart().length;
}

/** The top-level declaration around `line`, and whether `line` is directly inside it. */
function owner_of(
  lines: readonly string[],
  line: number,
): { name: string; at: number; direct: boolean } | undefined {
  const indent = indent_of(lines[line] ?? "");
  let direct = true;
  for (let at = line; at >= 0; at -= 1) {
    const text = lines[at] ?? "";
    const name = TOP_LEVEL.exec(text)?.[1];
    if (name !== undefined) return { name, at, direct };
    const is_comment = /^\s*(?:\/?\*|\/\/|$)/.test(text);
    if (!is_comment && indent_of(text) > 0 && indent_of(text) < indent) direct = false;
  }
  return undefined;
}

export function apiPlaces(
  manifest: ApiManifestShape,
): (declaration: Declaration) => ApiPlace | undefined {
  const symbols = new Map<string, ApiSymbol>();
  for (const symbol of apiSymbols(manifest)) {
    // A package that exports a name of another one gives the path to it: `../core/dist/…`.
    const source = posix.normalize(`${symbol.package}/${symbol.source.replace(/#L\d+$/, "")}`);
    const key = `${module_key(source)}#${symbol.name}`;
    if (!symbols.has(key)) symbols.set(key, symbol);
  }
  const files = new Map<string, string[]>();

  return ({ file, line }) => {
    const path = file?.replaceAll("\\", "/").split("/packages/").at(-1);
    if (file === undefined || path === undefined || path === file) return undefined;
    let lines = files.get(file);
    if (lines === undefined) files.set(file, (lines = readFileSync(file, "utf8").split("\n")));
    const owner = owner_of(lines, line);
    const symbol = owner && symbols.get(`${module_key(path)}#${owner.name}`);
    if (owner === undefined || symbol === undefined) return undefined;
    if (owner.at === line) return { label: owner.name, route: symbol.route, exported: owner.name };
    const name = MEMBER_NAME.exec(lines[line]?.trim() ?? "")?.[1];
    const member = owner.direct && name !== undefined ? symbol.members.get(name) : undefined;
    return member
      ? { label: `${owner.name}.${name}`, route: member.route, member }
      : { label: owner.name, route: symbol.route };
  };
}
