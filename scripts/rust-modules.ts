/**
 * Which top-level modules of a Rust crate name each other, read from the source. A public module
 * whose parts the whole crate may name (`pub(crate) mod`) is a folder: each part counts for itself.
 *
 * It follows the `mod` declarations from the crate root, so it reads the files the compiler
 * reads, and leaves out `#[cfg(test)]` items. A use is a path from `crate::`, `super::` or
 * `self::`, in a `use` or in code, or an item that the crate root re-exports. A method called
 * on a type without naming the module that defines it leaves no path, so it isn't seen.
 */

/** One place where a top-level module names another. */
export interface ModuleUse {
  from: string;
  to: string;
  /** Path of the file, as the reader was given it. */
  file: string;
  line: number;
  /** The path as written, such as `crate::store::CellStore`. */
  path: string;
}

export interface CrateModules {
  /** The crate's top-level modules and the parts of its folders, tests left out. */
  modules: string[];
  uses: ModuleUse[];
}

interface Token {
  text: string;
  line: number;
}

/** A path in the source, not yet matched with the crate's modules. */
interface PathUse {
  /** The module the path stands in, from the crate root. */
  module: string[];
  /** The path from the crate root. */
  target: string[];
  /** The name a `use` brings in, when it brings in one. */
  name?: string;
  file: string;
  line: number;
  path: string;
}

/** White space, line comments, strings, characters and lifetimes, which name no module. */
const SKIPPED =
  /\s+|\/\/[^\n]*|[bc]?r(#*)"[\s\S]*?"\1|[bc]?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\.[^']*|[^\\'])'|'\w+/uy;
const TOKEN = /::|\w+|[^\s\w]/uy;
// Maps, because the keys looked up are any word of the source: in an object, `constructor`
// would find JavaScript's own.
/** How far a bracket changes the nesting depth. */
const DEPTH_CHANGE: ReadonlyMap<string, number> = new Map([
  ["(", 1],
  ["[", 1],
  ["{", 1],
  [")", -1],
  ["]", -1],
  ["}", -1],
]);
/** Whether the item a keyword starts can end after a block; the others end only at a `;`. */
const ENDS_AFTER_BLOCK: ReadonlyMap<string, boolean> = new Map([
  ["use", false],
  ["const", false],
  ["static", false],
  ["type", false],
  ["let", false],
  ["fn", true],
  ["impl", true],
  ["struct", true],
  ["enum", true],
  ["trait", true],
  ["mod", true],
  ["macro_rules", true],
]);
/** What follows `const` when it starts a function and not a constant. */
const CONST_FUNCTION = /^(?:fn|unsafe|async|extern)$/u;
const PATH_ROOT = /^(?:crate|super|self)$/u;

function block_comment_end(source: string, start: number): number {
  let depth = 0;
  let at = start;
  while (at < source.length) {
    if (source.startsWith("/*", at)) depth += 1;
    else if (source.startsWith("*/", at)) depth -= 1;
    else {
      at += 1;
      continue;
    }
    at += 2;
    if (depth === 0) return at;
  }
  return at;
}

function tokenize(source: string): Token[] {
  const tokens: Token[] = [];
  let at = 0;
  let line = 1;
  while (at < source.length) {
    const start = at;
    SKIPPED.lastIndex = at;
    TOKEN.lastIndex = at;
    if (source.startsWith("/*", at)) {
      at = block_comment_end(source, at);
    } else if (SKIPPED.test(source)) {
      at = SKIPPED.lastIndex;
    } else {
      const text = TOKEN.exec(source)?.[0] ?? "";
      tokens.push({ text, line });
      at += text.length;
    }
    line += source.slice(start, at).split("\n").length - 1;
  }
  return tokens;
}

const THROWING_NAME = /^(?:throw_str|throw_val|unwrap_throw|expect_throw)$/u;

/** How often the source names one of wasm-bindgen's functions that throw from inside Rust. */
export function countJavaScriptThrows(source: string): number {
  return tokenize(source).filter(({ text }) => THROWING_NAME.test(text)).length;
}

/** The index after the bracket that closes the one at `open`. */
function closing_index(tokens: readonly Token[], open: number): number {
  let depth = 0;
  for (let at = open; at < tokens.length; at += 1) {
    depth += DEPTH_CHANGE.get(tokens[at]?.text ?? "") ?? 0;
    if (depth === 0) return at + 1;
  }
  return tokens.length;
}

/** The parts of a comma-separated list, such as the predicates in `any(…)`. */
function comma_parts(tokens: readonly Token[]): Token[][] {
  const parts: Token[][] = [[]];
  let depth = 0;
  for (const token of tokens) {
    depth += DEPTH_CHANGE.get(token.text) ?? 0;
    if (token.text === "," && depth === 0) parts.push([]);
    else parts.at(-1)?.push(token);
  }
  return parts.filter((part) => part.length > 0);
}

/** Whether a `cfg` predicate can hold in a build without tests. */
function holds_without_tests(predicate: readonly Token[]): boolean {
  const [name] = predicate;
  if (name?.text === "test") return false;
  const parts = comma_parts(predicate.slice(2, -1));
  if (name?.text === "all") return parts.every(holds_without_tests);
  if (name?.text === "any") return parts.some(holds_without_tests);
  return true;
}

/** The index after the attribute at `start`, and the index of its first token. */
function attribute_range(tokens: readonly Token[], start: number): { first: number; end: number } {
  const open = tokens[start + 1]?.text === "!" ? start + 2 : start + 1;
  return { first: open + 1, end: closing_index(tokens, open) };
}

/** The index after the item, field, variant or match arm that starts at `start`. */
function item_end(tokens: readonly Token[], start: number): number {
  /** Whether a block can end the item; `undefined` before its keyword, as in a field. */
  let ends_after_block: boolean | undefined;
  let at = start;
  while (at < tokens.length) {
    const text = tokens[at]?.text ?? "";
    if (text === "#") {
      at = attribute_range(tokens, at).end;
      continue;
    }
    const is_const_function = text === "const" && CONST_FUNCTION.test(tokens[at + 1]?.text ?? "");
    if (!is_const_function) ends_after_block ??= ENDS_AFTER_BLOCK.get(text);
    const depth_change = DEPTH_CHANGE.get(text) ?? 0;
    if (depth_change < 0) return at;
    if (text === ";" || (text === "," && ends_after_block === undefined)) return at + 1;
    if (depth_change === 0) {
      at += 1;
      continue;
    }
    at = closing_index(tokens, at);
    if (text === "{" && ends_after_block !== false) return at;
  }
  return at;
}

/** The names that one `use` brings in, with their full paths. */
interface UsedPath {
  segments: string[];
  name: string;
  line: number;
}

/** Reads the `use` tree at `start`, which follows the path `prefix`. */
function use_tree(
  tokens: readonly Token[],
  start: number,
  prefix: readonly string[],
): { paths: UsedPath[]; end: number } {
  const segments = [...prefix];
  const line = tokens[start]?.line ?? 0;
  let at = start;
  for (; ; at += 1) {
    const text = tokens[at]?.text ?? ";";
    if (text === "::") continue;
    if (text === "{") {
      const end = closing_index(tokens, at);
      const paths: UsedPath[] = [];
      let member = at + 1;
      while (member < end - 1) {
        const read = use_tree(tokens, member, segments);
        paths.push(...read.paths);
        member = read.end + 1;
      }
      return { paths, end };
    }
    if (text === "as") {
      const alias = tokens[at + 1]?.text ?? "";
      return { paths: [{ segments, name: alias, line }], end: at + 2 };
    }
    if (text === "," || text === ";" || text === "}") {
      return { paths: [{ segments, name: segments.at(-1) ?? "", line }], end: at };
    }
    segments.push(text);
  }
}

/** The path `segments` from the crate root, or `undefined` when it starts at another crate. */
function from_root(module: readonly string[], segments: readonly string[]): string[] | undefined {
  const [first = "", ...rest] = segments;
  if (first === "crate") return rest;
  if (first === "self") return [...module, ...rest];
  if (first !== "super") return module.length === 0 ? [...segments] : undefined;
  const levels = segments.findIndex((segment) => segment !== "super");
  const depth = levels === -1 ? segments.length : levels;
  return [...module.slice(0, module.length - depth), ...segments.slice(depth)];
}

class CrateReader {
  readonly paths: PathUse[] = [];
  readonly modules: string[] = [];
  /** Such as `sheet::tabs`, for a part of the public module `sheet`. */
  readonly parts = new Set<string>();
  /** The part behind each name that a folder hands out, such as `sheet::Tab`. */
  readonly handed_out = new Map<string, string>();
  private readonly public_modules = new Set<string>();

  constructor(private readonly read: (file: string) => string | undefined) {}

  readFile(file: string, module: string[]): void {
    const source = this.read(file);
    if (source === undefined) throw new Error(`${file}: no such file`);
    const tokens = tokenize(source);
    this.read_items(tokens, 0, tokens.length, { file, module });
  }

  /** The file of the module `path`, whose parent is in `parent_file`. */
  private module_file(parent_file: string, path: readonly string[]): string {
    const name = path.at(-1) ?? "";
    const is_folder_file = /(?:^|\/)(?:lib|main|mod)\.rs$/u.test(parent_file);
    const folder = is_folder_file
      ? parent_file.slice(0, parent_file.lastIndexOf("/"))
      : parent_file.replace(/\.rs$/u, "");
    const candidates = [`${folder}/${name}.rs`, `${folder}/${name}/mod.rs`];
    const found = candidates.find((candidate) => this.read(candidate) !== undefined);
    if (found === undefined) {
      throw new Error(
        `${parent_file}: found no file for \`mod ${name}\` (${candidates.join(", ")})`,
      );
    }
    return found;
  }

  private read_items(
    tokens: readonly Token[],
    start: number,
    end: number,
    place: { file: string; module: string[] },
  ): void {
    let at = start;
    while (at < end) at = this.read_item(tokens, at, place);
  }

  /** Reads what starts at `at` and returns the index after it. */
  private read_item(
    tokens: readonly Token[],
    at: number,
    place: { file: string; module: string[] },
  ): number {
    const text = tokens[at]?.text ?? "";
    const next = tokens[at + 1]?.text ?? "";
    if (text === "#" && (next === "[" || next === "!")) {
      const { first, end } = attribute_range(tokens, at);
      const is_for_tests =
        tokens[first]?.text === "cfg" && !holds_without_tests(tokens.slice(first + 2, end - 2));
      return is_for_tests ? item_end(tokens, end) : end;
    }
    if (text === "mod") return this.read_module(tokens, at, place);
    if (text === "use" && next !== "<") {
      const { paths, end } = use_tree(tokens, at + 1, []);
      for (const { segments, name, line } of paths) this.add_path(place, segments, line, name);
      return end;
    }
    if (next === "::" && PATH_ROOT.test(text)) return this.read_path(tokens, at, place);
    return at + 1;
  }

  private read_module(
    tokens: readonly Token[],
    at: number,
    place: { file: string; module: string[] },
  ): number {
    const name = tokens[at + 1]?.text ?? "";
    const body = tokens[at + 2]?.text;
    if (body !== ";" && body !== "{") return at + 1;
    const module = [...place.module, name];
    if (place.module.length === 0) this.modules.push(name);
    const before = tokens[at - 1]?.text;
    if (place.module.length === 0 && before === "pub") this.public_modules.add(name);
    const is_for_crate = before === ")" && tokens[at - 2]?.text === "crate";
    if (is_for_crate && module.length === 2 && this.public_modules.has(module[0] ?? ""))
      this.parts.add(module.join("::"));
    if (body === ";") {
      this.readFile(this.module_file(place.file, module), module);
      return at + 3;
    }
    const end = closing_index(tokens, at + 2);
    this.read_items(tokens, at + 3, end - 1, { file: place.file, module });
    return end;
  }

  private read_path(
    tokens: readonly Token[],
    start: number,
    place: { file: string; module: string[] },
  ): number {
    const segments: string[] = [tokens[start]?.text ?? ""];
    let at = start + 1;
    while (tokens[at]?.text === "::" && /^\w+$/u.test(tokens[at + 1]?.text ?? "")) {
      segments.push(tokens[at + 1]?.text ?? "");
      at += 2;
    }
    // `pub(in crate::store)` says who may use an item, and uses nothing.
    const is_visibility = tokens[start - 1]?.text === "in" && tokens[start - 2]?.text === "(";
    if (!is_visibility) this.add_path(place, segments, tokens[start]?.line ?? 0);
    return at;
  }

  private add_path(
    { file, module }: { file: string; module: string[] },
    segments: string[],
    line: number,
    name?: string,
  ): void {
    const target = from_root(module, segments);
    if (target === undefined) {
      const part = `${module[0]}::${segments[0]}`;
      if (module.length === 1 && name !== undefined && this.parts.has(part))
        this.handed_out.set(`${module[0]}::${name}`, part);
      return;
    }
    this.paths.push({ module, target, name, file, line, path: segments.join("::") });
  }
}

/** Reads the crate whose root is `rootFile`; `read` returns a file's text, or `undefined`. */
export function readCrateModules(
  rootFile: string,
  read: (file: string) => string | undefined,
): CrateModules {
  const reader = new CrateReader(read);
  reader.readFile(rootFile, []);
  const modules = new Set(reader.modules);
  const unit_of = ([first = "", second]: readonly string[]): string => {
    const path = `${first}::${second}`;
    return reader.parts.has(path) ? path : (reader.handed_out.get(path) ?? first);
  };
  const reexports = new Map(
    reader.paths
      .filter(({ module, name }) => module.length === 0 && name !== undefined)
      .map(({ name, target }) => [name ?? "", target[0] ?? ""]),
  );

  const uses: ModuleUse[] = [];
  for (const { module, target, file, line, path } of reader.paths) {
    if (module.length === 0) continue;
    const from = unit_of(module);
    if (target.length === 0 || target[0] === "*") {
      throw new Error(
        `${file}:${line}: \`${path}\` takes everything the crate root names; name what it uses`,
      );
    }
    const [first = ""] = target;
    const to = modules.has(first) ? unit_of(target) : reexports.get(first);
    if (to !== undefined && to !== from && (modules.has(to) || reader.parts.has(to)))
      uses.push({ from, to, file, line, path });
  }
  return { modules: [...modules, ...reader.parts], uses };
}
