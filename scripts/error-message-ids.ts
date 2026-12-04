/**
 * Every `errorMessage("<id>", <text>)` call in Sheetwrite's package sources:
 * the stable message ids of its errors and issues, with their English text.
 * The errors reference lists them, and a test checks them.
 */

import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

/** The package sources whose messages carry ids. */
export const MESSAGE_SOURCE_ROOTS = [
  "packages/core/src",
  "packages/xlsx/src",
  "packages/queries/src",
] as const;

/** One `errorMessage` call. */
export interface ErrorMessageSite {
  readonly id: string;
  /** The English text, each interpolation shown as `{expression}`. */
  readonly text: string;
  /** The call's file, relative to the repository, and its line. */
  readonly location: string;
}

const CALL = /\berrorMessage\(\s*/g;
const QUOTES = new Set(['"', "'", "`"]);

function source_files(directory: string): string[] {
  return readdirSync(directory, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".ts") && !path.endsWith(".d.ts"))
    .map((path) => join(directory, path));
}

/** The index just past the `${…}` interpolation whose `{` is at `open`. */
function after_interpolation(source: string, open: number): number {
  let depth = 0;
  for (let index = open; index < source.length; index += 1) {
    const char = source[index] ?? "";
    if (QUOTES.has(char)) {
      index = after_literal(source, index) - 1;
    } else if (char === "{") depth += 1;
    else if (char === "}") {
      depth -= 1;
      if (depth === 0) return index + 1;
    }
  }
  return source.length;
}

/** The index just past the string or template literal that opens at `start`. */
function after_literal(source: string, start: number): number {
  const quote = source[start];
  let index = start + 1;
  while (index < source.length && source[index] !== quote) {
    if (source[index] === "\\") index += 2;
    else if (quote === "`" && source.startsWith("${", index)) {
      index = after_interpolation(source, index + 1);
    } else index += 1;
  }
  return index + 1;
}

/** A literal's text with its interpolations as `{expression}`. */
function literal_text(literal: string): string {
  const body = literal.slice(1, -1);
  if (!literal.startsWith("`")) return body.replaceAll(/\\(.)/g, "$1");
  let text = "";
  let index = 0;
  while (index < body.length) {
    if (body.startsWith("${", index)) {
      const end = after_interpolation(body, index + 1);
      text += `{${body.slice(index + 2, end - 1).trim()}}`;
      index = end;
    } else if (body[index] === "\\") {
      text += body[index + 1] ?? "";
      index += 2;
    } else {
      text += body[index];
      index += 1;
    }
  }
  return text;
}

/**
 * Every `errorMessage` call under the message source roots. A call whose id is
 * not a string literal or whose text is not a string or template literal is
 * listed in `malformed`.
 */
export function collectErrorMessages(repositoryRoot: string): {
  readonly sites: readonly ErrorMessageSite[];
  readonly malformed: readonly string[];
} {
  const sites: ErrorMessageSite[] = [];
  const malformed: string[] = [];
  for (const root of MESSAGE_SOURCE_ROOTS) {
    for (const path of source_files(join(repositoryRoot, root))) {
      const source = readFileSync(path, "utf8");
      for (const match of source.matchAll(CALL)) {
        const start = match.index + match[0].length;
        const line = source.slice(0, match.index).split("\n").length;
        const location = `${relative(repositoryRoot, path)}:${line}`;
        if (
          /^\s*export function errorMessage/.test(
            source.slice(source.lastIndexOf("\n", match.index) + 1),
          )
        ) {
          continue;
        }
        const id_end = source[start] === '"' ? after_literal(source, start) : -1;
        const comma = id_end < 0 ? -1 : source.slice(id_end).search(/\S/) + id_end;
        const text_start =
          comma < 0 || source[comma] !== ","
            ? -1
            : source.slice(comma + 1).search(/\S/) + comma + 1;
        if (id_end < 0 || text_start < 0 || !QUOTES.has(source[text_start] ?? "")) {
          malformed.push(location);
          continue;
        }
        sites.push({
          id: source.slice(start + 1, id_end - 1),
          text: literal_text(source.slice(text_start, after_literal(source, text_start))),
          location,
        });
      }
    }
  }
  return { sites, malformed };
}
