import { describe, expect, it } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";

import { SHEETWRITE_ERROR_MESSAGES, type SheetwriteMessageId } from "../src/error-messages.js";
import * as error_tables from "../src/error-messages/index.js";
import { ERROR_REFERENCE_URL, errorMessage } from "../src/error-text.js";
import { isSheetwriteError, SheetwriteError } from "../src/errors.js";

const REPOSITORY_ROOT = join(import.meta.dir, "../../..");
const PACKAGE_SOURCES = ["packages/core/src", "packages/xlsx/src", "packages/queries/src"];
/** `new` of one of Sheetwrite's error classes, such as `PersistenceError`; not `Error` itself. */
const ERROR_CONSTRUCTION = /\bnew\s+((?:[A-Z][A-Za-z]*)?[A-Z][a-z]+Error)\s*\(/g;
const PLAIN_ERROR_CLASSES = new Set([
  "TypeError",
  "RangeError",
  "SyntaxError",
  "EvalError",
  "AggregateError",
]);
const QUOTES = new Set(['"', "'", "`"]);
const OPENING = new Set(["(", "[", "{"]);
const CLOSING = new Set([")", "]", "}"]);
const PLACEHOLDER = /\{(\w+)\}/g;

function source_files(directory: string): string[] {
  return readdirSync(directory, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".ts") && !path.endsWith(".d.ts"))
    .map((path) => join(directory, path));
}

/** The index just past the string or template literal that opens at `start`. */
function after_literal(source: string, start: number): number {
  const quote = source[start];
  let index = start + 1;
  while (index < source.length && source[index] !== quote) {
    if (source[index] === "\\") index += 2;
    else if (quote === "`" && source.startsWith("${", index))
      index = after_group(source, index + 1);
    else index += 1;
  }
  return index + 1;
}

/** The index just past the bracketed group that opens at `start`. */
function after_group(source: string, start: number): number {
  let depth = 0;
  let index = start;
  while (index < source.length) {
    const char = source[index] ?? "";
    if (QUOTES.has(char)) {
      index = after_literal(source, index);
      continue;
    }
    if (OPENING.has(char)) depth += 1;
    else if (CLOSING.has(char)) {
      depth -= 1;
      if (depth === 0) return index + 1;
    }
    index += 1;
  }
  return index;
}

/**
 * A one-word string literal: a code, an operation or a limit key, such as
 * `"invalid-argument"` or `"maxSheets"`. Message text has spaces.
 */
const CODE_LITERAL = /^["'][A-Za-z0-9-]*["']$/;

/**
 * Whether a top-level argument of the call that opens at `open` is message
 * text: a template literal, or a string literal that is not a code.
 */
function passes_text(source: string, open: number): boolean {
  const close = after_group(source, open) - 1;
  let depth = 0;
  let argument_start = open + 1;
  for (let index = open + 1; index <= close; index += 1) {
    const char = source[index] ?? "";
    if (QUOTES.has(char)) {
      const end = after_literal(source, index);
      const starts_argument = depth === 0 && source.slice(argument_start, index).trim() === "";
      if (starts_argument && !CODE_LITERAL.test(source.slice(index, end))) return true;
      index = end - 1;
    } else if (OPENING.has(char)) depth += 1;
    else if (CLOSING.has(char)) depth -= 1;
    else if (char === "," && depth === 0) argument_start = index + 1;
  }
  return false;
}

/** `new XError(…)` calls in Sheetwrite's sources that pass a message as text. */
function text_message_sites(): string[] {
  const sites: string[] = [];
  for (const root of PACKAGE_SOURCES) {
    for (const path of source_files(join(REPOSITORY_ROOT, root))) {
      const source = readFileSync(path, "utf8");
      for (const match of source.matchAll(ERROR_CONSTRUCTION)) {
        const class_name = match[1] ?? "";
        if (PLAIN_ERROR_CLASSES.has(class_name)) continue;
        if (!passes_text(source, match.index + match[0].length - 1)) continue;
        const line = source.slice(0, match.index).split("\n").length;
        sites.push(`${relative(REPOSITORY_ROOT, path)}:${line} ${class_name}`);
      }
    }
  }
  return sites;
}

describe("error message ids", () => {
  it("are unique across the message tables", () => {
    const tables = Object.values(error_tables);
    const listed = tables.flatMap((table) => Object.keys(table));
    expect(listed.length).toBe(new Set(listed).size);
    expect(Object.keys(SHEETWRITE_ERROR_MESSAGES).sort()).toEqual(listed.sort());
  });

  it("are lowercase words joined by hyphens", () => {
    for (const id of Object.keys(SHEETWRITE_ERROR_MESSAGES)) {
      expect(id).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/);
    }
  });

  it("replace every message text that Sheetwrite's error classes are built with", () => {
    expect(text_message_sites()).toEqual([]);
  });
});

describe("errorMessage", () => {
  it("fills an installed text's parameters", () => {
    const message = errorMessage("addon-listed-twice", { addon: "pivots" });
    expect(message).toEqual({
      id: "addon-listed-twice",
      text: 'Sheetwrite: add-on "pivots" is listed more than once.',
    });
  });

  it("gives the id, its parameters and the reference link when no text is installed", () => {
    const id = "not-an-installed-id" as SheetwriteMessageId;
    expect(errorMessage(id, { addon: "pivots" }).text).toBe(
      `Sheetwrite error not-an-installed-id {"addon":"pivots"}: ${ERROR_REFERENCE_URL}#not-an-installed-id`,
    );
    expect(errorMessage(id).text).toBe(
      `Sheetwrite error not-an-installed-id: ${ERROR_REFERENCE_URL}#not-an-installed-id`,
    );
  });

  it("names every parameter its text uses", () => {
    for (const [id, text] of Object.entries(SHEETWRITE_ERROR_MESSAGES)) {
      const names = [...text.matchAll(PLACEHOLDER)].map((match) => match[1]);
      const params = Object.fromEntries(names.map((name) => [name, "x"]));
      expect(errorMessage(id as SheetwriteMessageId, params).text).not.toMatch(PLACEHOLDER);
    }
  });
});

describe("SheetwriteError message ids", () => {
  it("keeps the id of a message Sheetwrite wrote, and none for host text", () => {
    const written = new SheetwriteError(
      "invalid-argument",
      "initialize",
      errorMessage("addon-listed-twice", { addon: "pivots" }),
    );
    expect(written.messageId).toBe("addon-listed-twice");
    expect(written.message).toBe('Sheetwrite: add-on "pivots" is listed more than once.');
    expect(written.toJSON()).toMatchObject({ messageId: "addon-listed-twice" });
    expect(isSheetwriteError(JSON.parse(JSON.stringify(written)))).toBe(true);

    const hosted = new SheetwriteError("not-found", "persistence", "Unknown document");
    expect(hosted.messageId).toBeUndefined();
    expect(hosted.toJSON()).not.toHaveProperty("messageId");
  });

  it("rejects an envelope whose message id is not text", () => {
    expect(
      isSheetwriteError({
        name: "SheetwriteError",
        message: "m",
        code: "not-found",
        operation: "store",
        messageId: 7,
      }),
    ).toBe(false);
  });
});
