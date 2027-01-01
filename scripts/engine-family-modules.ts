// Turns wasm-split's input and output into the published modules: families get their own copies
// of the functions they share, each family gets its own shadow stack and the constant data only
// its code uses, and the exports the primary adds for its families get short names.
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import type { FamilyManifest } from "./engine-family-manifest.js";
import {
  KIND_GLOBAL,
  KIND_TABLE,
  nameBytes,
  readImportDescriptor,
  Reader,
  rewriteSections,
  SECTION_CUSTOM,
  SECTION_DATA,
  SECTION_EXPORT,
  SECTION_IMPORT,
  sections,
  u32Bytes,
} from "./wasm-binary.js";

/** Binaryen's features for text round trips: everything except the compact import encoding,
 * which binaryen 133 writes under `--all-features` and engines reject. */
const BINARYEN_FEATURES = ["--all-features", "--disable-compact-imports"];
const SEGMENT_ACTIVE = 0;
const OPCODE_I32_CONST = 0x41;
const OPCODE_END = 0x0b;
const BASE36 = 36;
/** Enough to tell two builds apart: 48 bits. */
const BUILD_MARK_LENGTH = 12;
const DATA_INPUT =
  /^\s*([0-9a-f]+)\s+[0-9a-f]+\s+([0-9a-f]+)\s+\S.*:\(\.(?:rodata|data)\b[^)]*\)$/u;
/**
 * Every number in the code, because an address can stand in a constant or in the offset of a load
 * or store. A number that only looks like an address does no harm: its table stays in the primary.
 */
const CONSTANT = /(?<![\w$.])(-?\d+)(?![\w.])/gu;
const FUNCTION_START = /^ \(func /mu;
const SHARED_STACK_IMPORT = /\(import "[^"]+" "[^"]+" \(global \$__stack_pointer \(mut i32\)\)\)/u;
const STACK_TOP_IMPORT = '(import "env" "stack_top" (global $stack_top i32))';
const STACK_POINTER = " (global $__stack_pointer (mut i32) (global.get $stack_top))";
const FUNCTION_HEADER = /^ \(func \$("(?:[^"\\]|\\.)*"|[^\s()"]+)/u;
const FUNCTION_END = " )";
const CALL = /\((call|return_call) \$("(?:[^"\\]|\\.)*"|[^\s()"]+)/gu;
const NAME_SECTION = "name";
const NAME_SUBSECTION_LOCALS = 2;
const TARGET_FEATURES_SECTION = "target_features";

/** A data object of the linked engine: its address and size in linear memory. */
interface DataObject {
  start: number;
  end: number;
}

/** Bytes a family writes at `offset` when it is instantiated. */
export interface FamilyData {
  offset: number;
  bytes: Uint8Array;
}

interface Segment {
  offset: number;
  /** Where the segment's bytes start in the section body. */
  at: number;
  size: number;
}

/** Runs a binaryen tool with the features every step of the split uses. */
function binaryen(tool: string, args: string[]): void {
  const run = Bun.spawnSync([tool, ...BINARYEN_FEATURES, ...args], {
    stderr: "pipe",
  });
  if (run.exitCode !== 0) throw new Error(`${tool} failed: ${run.stderr.toString()}`);
}

/** Runs `work` in a temporary directory that is removed afterwards. */
function in_temporary<T>(work: (directory: string) => T): T {
  const directory = mkdtempSync(join(tmpdir(), "engine-family-"));
  try {
    return work(directory);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

/** A module's text form. */
function module_text(module: Uint8Array): string {
  return in_temporary((directory) => {
    writeFileSync(join(directory, "in.wasm"), module);
    binaryen("wasm-dis", [join(directory, "in.wasm"), "-o", join(directory, "in.wat")]);
    return readFileSync(join(directory, "in.wat"), "utf8");
  });
}

/** Every `.rodata` and `.data` input section of wasm-ld's map that has its own bounds. The
 * linker's merged sections (`<internal>`) have none, so their objects never move. */
function linked_objects(map: string): DataObject[] {
  const objects: DataObject[] = [];
  for (const line of map.split("\n")) {
    if (line.includes("<internal>")) continue;
    const match = DATA_INPUT.exec(line);
    if (match?.[1] === undefined || match[2] === undefined) continue;
    const start = Number.parseInt(match[1], 16);
    objects.push({ start, end: start + Number.parseInt(match[2], 16) });
  }
  return objects.sort((left, right) => left.start - right.start);
}

function code_constants(text: string): number[] {
  const body = text.slice(text.search(FUNCTION_START));
  return [...body.matchAll(CONSTANT)].map((match) => Number(match[1]) >>> 0);
}

function object_at<T extends DataObject>(objects: T[], address: number): T | undefined {
  let low = 0;
  let high = objects.length - 1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    const object = objects[middle];
    if (object === undefined) return undefined;
    if (address < object.start) high = middle - 1;
    else if (address >= object.end) low = middle + 1;
    else return object;
  }
  return undefined;
}

function data_segments(body: Reader): Segment[] {
  const segments: Segment[] = [];
  const count = body.u32();
  for (let index = 0; index < count; index++) {
    if (body.u32() !== SEGMENT_ACTIVE || body.byte() !== OPCODE_I32_CONST) {
      throw new Error("Expected active data segments at constant offsets");
    }
    const offset = body.u32();
    if (body.byte() !== OPCODE_END) throw new Error("Expected a constant segment offset");
    const size = body.u32();
    segments.push({ offset, at: body.position, size });
    body.take(size);
  }
  return segments;
}

/** The initial memory the primary's data segments write, from their lowest address. */
function data_image(primary: Uint8Array): { start: number; memory: Uint8Array } {
  for (const { kind, body } of sections(primary)) {
    if (kind !== SECTION_DATA) continue;
    const segments = data_segments(body);
    const start = Math.min(...segments.map((segment) => segment.offset));
    const end = Math.max(...segments.map((segment) => segment.offset + segment.size));
    const memory = new Uint8Array(end - start);
    for (const segment of segments) {
      memory.set(
        body.bytes.subarray(segment.at, segment.at + segment.size),
        segment.offset - start,
      );
    }
    return { start, memory };
  }
  throw new Error("The primary has no data section");
}

/**
 * The data objects only one family uses. wasm-split moves functions, not data; an object that
 * the code of exactly one family names (an address inside it), and that no data word
 * points into, can go with that family: the family writes it when it is instantiated, before
 * any of its code runs, and the primary carries zeros there.
 */
export function familyData(
  linkMap: string,
  primary: Uint8Array,
  families: Map<string, Uint8Array>,
): Map<string, FamilyData[]> {
  const objects = linked_objects(linkMap);
  const users = new Map<DataObject, Set<string>>();
  const use = (address: number, user: string): void => {
    const object = object_at(objects, address);
    if (object === undefined) return;
    users.set(object, (users.get(object) ?? new Set()).add(user));
  };

  for (const address of code_constants(module_text(primary))) use(address, "");
  for (const [family, module] of families) {
    for (const address of code_constants(module_text(module))) use(address, family);
  }
  const { start, memory } = data_image(primary);
  const words = new DataView(memory.buffer, memory.byteOffset, memory.byteLength);
  for (let index = 0; index + 4 <= memory.byteLength; index += 4) {
    use(words.getUint32(index, true), "");
  }

  const moved = new Map<string, FamilyData[]>();
  for (const [object, set] of users) {
    const [family] = set;
    if (set.size !== 1 || family === undefined || family === "") continue;
    const bytes = memory.slice(object.start - start, object.end - start);
    moved.set(family, [...(moved.get(family) ?? []), { offset: object.start, bytes }]);
  }
  return moved;
}

/**
 * Fails if the finished module of `user` names an address whose data only another family brings:
 * without that family it would read zeros.
 */
export function assertOwnData(
  user: string,
  module: Uint8Array,
  moved: Map<string, FamilyData[]>,
): void {
  const objects = [...moved]
    .flatMap(([family, data]) =>
      data.map(({ offset, bytes }) => ({ family, start: offset, end: offset + bytes.length })),
    )
    .sort((left, right) => left.start - right.start);

  for (const address of code_constants(module_text(module))) {
    const { family } = object_at(objects, address) ?? {};
    if (family === undefined || family === user) continue;
    throw new Error(
      `The engine module ${user || "primary"} reads the table at ${address}, which only ${family} brings`,
    );
  }
}

/** The primary with zeros where its families now write their data. */
export function withoutFamilyData(
  primary: Uint8Array,
  moved: Map<string, FamilyData[]>,
): Uint8Array {
  const objects = [...moved.values()].flat();
  return rewriteSections(primary, SECTION_DATA, (body) => {
    const bytes = Uint8Array.from(body.bytes);
    for (const segment of data_segments(body)) {
      for (const { offset, bytes: object } of objects) {
        const low = Math.max(offset, segment.offset);
        const high = Math.min(offset + object.length, segment.offset + segment.size);
        if (low < high)
          bytes.fill(0, segment.at + low - segment.offset, segment.at + high - segment.offset);
      }
    }
    return bytes;
  });
}

function data_text(bytes: Uint8Array): string {
  return [...bytes].map((byte) => `\\${byte.toString(16).padStart(2, "0")}`).join("");
}

/** The stack check binaryen's `--stack-check` puts before every write of the stack pointer:
 * a trap when the new value is above the stack's top or below its bottom. */
const STACK_CHECK =
  /^\(if \(i32\.or \(i32\.gt_u \(local\.tee (\$\S+) (.+)\) \(global\.get (\$\S+)\)\) \(i32\.lt_u \(local\.get \1\) \(global\.get (\$\S+)\)\)\) \(then \(unreachable\)\)\)$/u;
/** A function's epilogue: the stack pointer back to the frame it allocated plus the frame's size. */
const FRAME_RESTORE = /^\(i32\.add \(local\.get (\$\S+)\) \(i32\.const \d+\)\)$/u;
const STACK_POINTER_WRITE = "(global.set $__stack_pointer";
/** A prologue's decrement by a constant frame size, alone or saved to a local first. */
const FRAME_ALLOCATION =
  /^(?:\(local\.tee \$\S+ )?\(i32\.sub \(global\.get \$__stack_pointer\) \(i32\.const (\d+)\)\)/u;
/**
 * The largest frame a decrement may allocate with only the bottom checked. The stack's bottom
 * lies above the engine's static data, well past this, so a pointer at or above the bottom
 * minus this frame cannot wrap below zero and pass as a pointer above the top.
 */
const LARGEST_BOTTOM_CHECKED_FRAME = 65_536;

/** An s-expression that `wasm-dis` spread over lines, on one line. */
function joined(lines: readonly string[]): string {
  return lines
    .map((line) => line.trim())
    .join(" ")
    .replaceAll(/\s+\)/gu, ")");
}

/**
 * `text`, the module after `--stack-check`, with only the checks an overflow needs. A function
 * that allocates a frame writes the stack pointer twice: the decrement in its prologue, which
 * can overflow the family's stack, and in its epilogue the frame's own pointer plus its size,
 * which gives back the value the prologue started from. binaryen checks both writes against
 * both ends of the stack; those checks made a pivot build take about 15% more instructions.
 *
 * - A decrement by a constant frame keeps the check against the stack's bottom only: it can't
 *   reach above the top, and a frame of at most {@link LARGEST_BOTTOM_CHECKED_FRAME} can't wrap
 *   below zero either.
 * - An epilogue loses its check, but only where its value is the frame pointer of a checked
 *   decrement earlier in the same function.
 * - Every other write keeps binaryen's check.
 *
 * A binaryen whose check looks different fails the build: every stack pointer write must have
 * a check this reads.
 */
export function withoutRestoreChecks(text: string): string {
  const lines = text.split("\n");
  const written: string[] = [];
  let writes = 0;
  let kept = 0;
  let restored = 0;
  let frames = new Set<string>();
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index] ?? "";
    if (FUNCTION_HEADER.test(line)) frames = new Set();
    if (line.trim() === STACK_POINTER_WRITE) writes++;
    if (line.trim() !== "(if" || lines[index + 1]?.trim() !== "(i32.or") {
      written.push(line);
      continue;
    }
    const indent = line.slice(0, line.indexOf("("));
    const end = lines.indexOf(`${indent})`, index);
    const check = STACK_CHECK.exec(joined(lines.slice(index, end + 1)));
    const [, target, value, , bottom] = check ?? [];
    if (end < 0 || target === undefined || value === undefined || bottom === undefined) {
      written.push(line);
      continue;
    }
    const restore = FRAME_RESTORE.exec(value)?.[1];
    const frame_size = Number(FRAME_ALLOCATION.exec(value)?.[1] ?? Number.POSITIVE_INFINITY);
    if (restore !== undefined && frames.has(restore)) {
      written.push(`${indent}(local.set ${target} ${value})`);
      restored++;
    } else if (frame_size <= LARGEST_BOTTOM_CHECKED_FRAME) {
      for (const [, local] of value.matchAll(/\(local\.tee (\$\S+)/gu)) frames.add(local ?? "");
      frames.add(target);
      // Only for the trial's count; such a build is never kept.
      const is_unchecked = process.env.TRIAL_WITHOUT_STACK_CHECK === "1";
      written.push(
        is_unchecked
          ? `${indent}(local.set ${target} ${value})`
          : `${indent}(if (i32.lt_u (local.tee ${target} ${value}) (global.get ${bottom})) (then (unreachable)))`,
      );
      kept++;
    } else {
      for (const [, local] of value.matchAll(/\(local\.tee (\$\S+)/gu)) frames.add(local ?? "");
      frames.add(target);
      written.push(...lines.slice(index, end + 1));
      kept++;
    }
    index = end;
  }
  if (writes !== kept + restored) {
    throw new Error(
      `${writes} stack pointer writes, ${kept + restored} stack checks: binaryen's check changed`,
    );
  }
  return written.join("\n");
}

/**
 * A family module with a shadow stack of its own, a trap when that stack overflows, and the
 * data objects only it uses. wasm-split shares the stack pointer by exporting it from the
 * primary, and JavaScriptCore keeps a mutable global that is exported or imported behind an
 * indirection, which every prologue of every primary function would pay for. Instead the
 * family's stack starts at `env.stack_top`, which the loader allocates per engine instance.
 */
export function familyModule(family: Uint8Array, data: FamilyData[]): Uint8Array {
  return in_temporary((directory) => {
    const input = join(directory, "in.wasm");
    const checked = join(directory, "checked.wasm");
    const text = join(directory, "in.wat");
    const output = join(directory, "out.wasm");
    writeFileSync(input, family);
    binaryen("wasm-opt", [input, "--stack-check", "-o", checked, "-g"]);
    binaryen("wasm-dis", [checked, "-o", text]);

    const source = withoutRestoreChecks(readFileSync(text, "utf8"));
    if ((source.match(new RegExp(SHARED_STACK_IMPORT, "gu")) ?? []).length !== 1) {
      throw new Error("Expected exactly one shared stack pointer import");
    }
    const imported = source.replace(SHARED_STACK_IMPORT, STACK_TOP_IMPORT);
    if (/\(import "[^"]+" "[^"]+" \(global /u.test(imported.replace(STACK_TOP_IMPORT, ""))) {
      throw new Error("A family imports a primary global other than the stack pointer");
    }
    // The stack check adds its limit setter without a name; the size guard wants every name.
    const setter = /\(export "__set_stack_limits" \(func \$(\w+)\)\)/u.exec(imported)?.[1];
    if (setter === undefined) throw new Error("The stack check exported no limit setter");
    const named = imported.replaceAll(
      new RegExp(`\\$${setter}(?=[\\s)])`, "gu"),
      "$__set_stack_limits",
    );

    // The text format wants every import before any definition.
    const after_imports = named.indexOf("\n", named.lastIndexOf("\n (import ") + 1);
    const segments = data.map(
      ({ offset, bytes }) => ` (data (i32.const ${offset}) "${data_text(bytes)}")`,
    );
    writeFileSync(
      text,
      [
        named.slice(0, after_imports),
        STACK_POINTER,
        ...segments,
        named.slice(after_imports + 1),
      ].join("\n"),
    );
    binaryen("wasm-as", [text, "-o", output, "-g"]);
    return readFileSync(output);
  });
}

/** A function name as the text format writes it, without its quotes. */
function text_name(token: string): string {
  return token.startsWith('"') ? token.slice(1, -1) : token;
}

/** The name of `family`'s copy of `name`. */
function copy_name(name: string, family: string): string {
  return `${name}@${family}`;
}

/**
 * The full engine with its own copy of each function that several families share, for each of
 * them, and the manifest that assigns the copies. Without them a function that no single family
 * owns stays in the primary although only family code calls it: the trigonometry of the math,
 * engineering and statistics families, about 10 KB. The copies replace it, so the primary
 * loses it and each family carries what it calls.
 *
 * A primary function a family's rules copy keeps its body in the primary too, for the primary's
 * own callers; only the family's calls move to its copy.
 */
export function withFamilyCopies(
  full: Uint8Array,
  manifest: FamilyManifest,
): { module: Uint8Array; manifest: FamilyManifest } {
  if (manifest.shared.size === 0 && manifest.copied.size === 0) return { module: full, manifest };

  return in_temporary((directory) => {
    const input = join(directory, "in.wasm");
    const text = join(directory, "in.wat");
    const output = join(directory, "out.wasm");
    writeFileSync(input, full);
    binaryen("wasm-dis", [input, "-o", text]);
    const lines = readFileSync(text, "utf8").split("\n");

    const owner = new Map<string, string>();
    for (const [family, names] of manifest.families) {
      for (const name of names) owner.set(name, family);
    }
    const with_copies = (line: string, family: string): string =>
      line.replaceAll(CALL, (call, operation: string, token: string) => {
        const name = text_name(token);
        if (manifest.copied.get(name)?.includes(family)) {
          return `(${operation} $"${copy_name(name, family)}"`;
        }
        if (!manifest.shared.has(name)) return call;
        if (!manifest.shared.get(name)?.includes(family)) {
          throw new Error(`${family} calls ${name}, which the manifest does not share with it`);
        }
        return `(${operation} $"${copy_name(name, family)}"`;
      });

    const written: string[] = [];
    for (let start = 0; start < lines.length; start++) {
      const header = FUNCTION_HEADER.exec(lines[start] ?? "");
      if (header?.[1] === undefined) {
        written.push(lines[start] ?? "");
        continue;
      }
      const end = lines.indexOf(FUNCTION_END, start);
      if (end < 0) throw new Error(`No end for function ${header[1]}`);
      const body = lines.slice(start, end + 1);
      const name = text_name(header[1]);
      const families = manifest.shared.get(name) ?? manifest.copied.get(name);
      const family = owner.get(name);
      if (manifest.copied.has(name)) written.push(...body);
      if (families !== undefined) {
        for (const copy_family of families) {
          const renamed = ` (func $"${copy_name(name, copy_family)}"${body[0]?.slice(header[0].length)}`;
          written.push(
            ...[renamed, ...body.slice(1)].map((line) => with_copies(line, copy_family)),
          );
        }
      } else if (family === undefined) {
        written.push(...body);
      } else {
        written.push(...body.map((line) => with_copies(line, family)));
      }
      start = end;
    }
    writeFileSync(text, written.join("\n"));
    binaryen("wasm-as", [text, "-o", output, "-g"]);

    const families = new Map<string, string[]>(manifest.families);
    for (const [name, sharing] of [...manifest.shared, ...manifest.copied]) {
      for (const family of sharing) {
        families.set(family, [...(families.get(family) ?? []), copy_name(name, family)]);
      }
    }
    return {
      module: with_target_features(without_local_names(readFileSync(output)), full),
      manifest: { families, shared: new Map(), copied: new Map() },
    };
  });
}

/**
 * The module without the local names in its name section. The text round trip names every
 * local after its index, and a pass that adds a local later prints the new one under a name
 * an earlier local already has.
 */
function without_local_names(module: Uint8Array): Uint8Array {
  return rewriteSections(module, SECTION_CUSTOM, (body) => {
    if (body.string() !== NAME_SECTION) return body.bytes;
    const kept: Uint8Array[] = [Uint8Array.from(nameBytes(NAME_SECTION))];
    while (!body.done) {
      const id = body.byte();
      const payload = body.take(body.u32());
      if (id === NAME_SUBSECTION_LOCALS) continue;
      kept.push(Uint8Array.from([id, ...u32Bytes(payload.length)]), payload);
    }
    return Buffer.concat(kept);
  });
}

/**
 * `module` with the target features section of `original`, which the text round trip drops.
 * wasm-split writes the families with the features that section names; without it, it takes
 * every feature and writes imports in an encoding that engines reject.
 */
function with_target_features(module: Uint8Array, original: Uint8Array): Uint8Array {
  for (const section of sections(original)) {
    if (section.kind === SECTION_CUSTOM && section.body.string() === TARGET_FEATURES_SECTION) {
      return Buffer.concat([module, section.encoded]);
    }
  }
  throw new Error("The engine has no target features section");
}

/**
 * The modules with short names for the exports wasm-split adds to the primary for its families
 * (it names each after the function it exports, about 22 KB), and without the stack pointer
 * export, which families no longer import.
 *
 * The names of its tables carry a mark of this build. Every family imports one, so WebAssembly
 * refuses a family of another build. Without the mark it can fit by chance, and then it calls
 * other functions than it means.
 */
export function shortenSplitNames(
  primary: Uint8Array,
  families: Map<string, Uint8Array>,
  prefix: string,
  importNamespace: string,
): { primary: Uint8Array; families: Map<string, Uint8Array> } {
  const mark = build_mark([primary, ...families.values()]);
  const short = new Map<string, string>();
  const marked = new Set<string>();
  const renamed_primary = rewriteSections(primary, SECTION_EXPORT, (body) => {
    const entries: number[] = [];
    let kept = 0;
    const count = body.u32();
    for (let index = 0; index < count; index++) {
      const name = body.string();
      const kind = body.byte();
      const target = body.u32();
      if (name.startsWith(prefix) && kind === KIND_GLOBAL) continue;
      let renamed = name;
      if (name.startsWith(prefix)) {
        renamed = `${prefix}${short.size.toString(BASE36)}`;
        if (kind === KIND_TABLE) {
          renamed += `-${mark}`;
          marked.add(name);
        }
        short.set(name, renamed);
      }
      entries.push(...nameBytes(renamed), kind, ...u32Bytes(target));
      kept++;
    }
    return Uint8Array.from([...u32Bytes(kept), ...entries]);
  });

  const renamed_families = new Map<string, Uint8Array>();
  for (const [family, module] of families) {
    let is_marked = false;
    const renamed = rewriteSections(module, SECTION_IMPORT, (body) => {
      const count = body.u32();
      const entries: number[] = [...u32Bytes(count)];
      for (let index = 0; index < count; index++) {
        const namespace = body.string();
        const name = body.string();
        const target = namespace === importNamespace ? (short.get(name) ?? name) : name;
        is_marked ||= namespace === importNamespace && marked.has(name);
        entries.push(
          ...nameBytes(namespace),
          ...nameBytes(target),
          ...readImportDescriptor(body).bytes,
        );
      }
      return Uint8Array.from(entries);
    });
    if (!is_marked) throw new Error(`${family} imports no table, so nothing ties it to this build`);
    renamed_families.set(family, renamed);
  }
  return { primary: renamed_primary, families: renamed_families };
}

function build_mark(modules: readonly Uint8Array[]): string {
  const hash = createHash("sha256");
  for (const module of modules) hash.update(module);
  return hash.digest("hex").slice(0, BUILD_MARK_LENGTH);
}
