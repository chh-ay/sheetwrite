// Reading and rewriting WebAssembly binaries section by section: the engine build's size guard
// and its family split both work on the encoded module, without a binaryen round trip.

export const WASM_HEADER = Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0);
export const SECTION_CUSTOM = 0;
export const SECTION_IMPORT = 2;
export const SECTION_EXPORT = 7;
export const SECTION_CODE = 10;
export const SECTION_DATA = 11;
export const KIND_FUNCTION = 0;
export const KIND_TABLE = 1;
const KIND_MEMORY = 2;
export const KIND_GLOBAL = 3;
const KIND_TAG = 4;

const LEB_PAYLOAD_BITS = 7;
const LEB_PAYLOAD_MASK = 0x7f;
const LEB_CONTINUATION = 0x80;
const U32_LEB_MAX_BYTES = 5;
const U32_LEB_FINAL_MAX = 0x0f;
const LIMIT_HAS_MAXIMUM = 1;
const LIMIT_IS_64_BIT = 4;
const text_decoder = new TextDecoder("utf-8", { fatal: true });
const text_encoder = new TextEncoder();

/** A cursor over encoded WebAssembly: bytes, unsigned LEB128 integers and names. */
export class Reader {
  position = 0;

  constructor(readonly bytes: Uint8Array) {}

  get done(): boolean {
    return this.position >= this.bytes.length;
  }

  byte(): number {
    const byte = this.bytes[this.position];
    if (byte === undefined) throw new Error("Truncated WASM section");

    this.position++;
    return byte;
  }

  u32(): number {
    let value = 0;
    for (let i = 0; i < U32_LEB_MAX_BYTES; i++) {
      const byte = this.byte();
      if (i === U32_LEB_MAX_BYTES - 1 && byte > U32_LEB_FINAL_MAX) {
        throw new Error("WASM integer exceeds u32");
      }

      value += (byte & LEB_PAYLOAD_MASK) * 2 ** (i * LEB_PAYLOAD_BITS);
      if ((byte & LEB_CONTINUATION) === 0) return value;
    }
    throw new Error("Unterminated WASM integer");
  }

  take(length: number): Uint8Array {
    const end = this.position + length;
    if (end > this.bytes.length) throw new Error("Truncated WASM section");

    const bytes = this.bytes.subarray(this.position, end);
    this.position = end;
    return bytes;
  }

  string(): string {
    return text_decoder.decode(this.take(this.u32()));
  }
}

/** `value` as unsigned LEB128. */
export function u32Bytes(value: number): number[] {
  const bytes: number[] = [];
  let rest = value;
  do {
    const low = rest & LEB_PAYLOAD_MASK;
    rest = Math.floor(rest / 2 ** LEB_PAYLOAD_BITS);
    bytes.push(rest === 0 ? low : low | LEB_CONTINUATION);
  } while (rest !== 0);
  return bytes;
}

/** `name` as a WebAssembly name: its UTF-8 length, then its bytes. */
export function nameBytes(name: string): number[] {
  const encoded = text_encoder.encode(name);
  return [...u32Bytes(encoded.length), ...encoded];
}

function skip_limits(reader: Reader): void {
  const flags = reader.u32();
  if ((flags & LIMIT_IS_64_BIT) !== 0) {
    throw new Error("Expected wasm32 engine limits, not 64-bit limits");
  }

  reader.u32();
  if ((flags & LIMIT_HAS_MAXIMUM) !== 0) reader.u32();
}

/** Reads one import's descriptor, after its names; returns its kind and encoded bytes. */
export function readImportDescriptor(reader: Reader): { kind: number; bytes: Uint8Array } {
  const start = reader.position;
  const kind = reader.byte();
  switch (kind) {
    case KIND_FUNCTION:
      reader.u32();
      break;
    case KIND_TABLE:
      reader.byte();
      skip_limits(reader);
      break;
    case KIND_MEMORY:
      skip_limits(reader);
      break;
    case KIND_GLOBAL:
      reader.byte();
      reader.byte();
      break;
    case KIND_TAG:
      reader.byte();
      reader.u32();
      break;
    default:
      throw new Error(`Unknown WASM import kind ${kind}`);
  }
  return { kind, bytes: reader.bytes.subarray(start, reader.position) };
}

/** Visits each section: its kind, a reader over its body, and its encoded bytes. */
export function* sections(
  module: Uint8Array,
): Generator<{ kind: number; body: Reader; encoded: Uint8Array }> {
  const reader = new Reader(module);
  const header = reader.take(WASM_HEADER.length);
  if (!header.every((byte, index) => byte === WASM_HEADER[index])) {
    throw new Error("Expected a WebAssembly version 1 module");
  }

  while (!reader.done) {
    const start = reader.position;
    const kind = reader.byte();
    const body = new Reader(reader.take(reader.u32()));
    yield { kind, body, encoded: module.subarray(start, reader.position) };
  }
}

/** The module with `rewrite` applied to the body of each section of kind `kind`. */
export function rewriteSections(
  module: Uint8Array,
  kind: number,
  rewrite: (body: Reader) => Uint8Array,
): Uint8Array {
  const parts: Uint8Array[] = [WASM_HEADER];
  for (const section of sections(module)) {
    if (section.kind !== kind) {
      parts.push(section.encoded);
      continue;
    }

    const body = rewrite(section.body);
    parts.push(Uint8Array.from([kind, ...u32Bytes(body.length)]), body);
  }
  return Buffer.concat(parts);
}

/** By each function export's name, all exports of that function, where there are several. */
export function joinedExports(module: Uint8Array): Map<string, string[]> {
  const by_function = new Map<number, string[]>();
  for (const { kind: section, body } of sections(module)) {
    if (section !== SECTION_EXPORT) continue;
    for (let left = body.u32(); left > 0; left -= 1) {
      const name = body.string();
      const kind = body.byte();
      const index = body.u32();
      if (kind !== KIND_FUNCTION) continue;
      by_function.set(index, [...(by_function.get(index) ?? []), name]);
    }
  }

  const joined = [...by_function.values()].filter((names) => names.length > 1);
  return new Map(joined.flatMap((names) => names.map((name) => [name, names] as const)));
}
