/**
 * The check that a text is base64, for the kept parts of an XLSX source,
 * which can hold many megabytes.
 */

const PADDING = 0x3d;

/** `Uint8Array.prototype.setFromBase64` (ES2026); the ES2024 library this package compiles against lacks it. */
type NativeBase64Writer = (this: Uint8Array, data: string) => { readonly written: number };

/** Characters the runtime's decoder checks per call; a multiple of 4. */
const CHECK_CHARACTERS = 64 * 1024;

/** Receives the bytes of each checked piece; only their count is read. */
let scratch: Uint8Array | undefined;

/**
 * Whether `data`, whose length the caller checked is a multiple of 4, is
 * base64: alphabet characters, then at most two `=`.
 */
export function isBase64Text(data: string): boolean {
  const set_from_base64: NativeBase64Writer | undefined = Reflect.get(
    Uint8Array.prototype,
    "setFromBase64",
  );
  return typeof set_from_base64 === "function"
    ? decodes_whole(data, set_from_base64)
    : has_base64_characters(data);
}

/**
 * The check by the runtime's own decoder, which reads megabytes about fifteen
 * times as fast as the loop: Chromium 140, Firefox 133, Safari 18.2, Node 25
 * and Bun have it. The decoder skips ASCII whitespace, which is not base64
 * here, so each piece must decode to every byte its length stands for:
 * whitespace and early padding leave fewer.
 */
function decodes_whole(data: string, set_from_base64: NativeBase64Writer): boolean {
  scratch ??= new Uint8Array((CHECK_CHARACTERS / 4) * 3);
  const padding = data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0;

  for (let at = 0; at < data.length; at += CHECK_CHARACTERS) {
    const piece = data.slice(at, at + CHECK_CHARACTERS);
    const is_last = at + CHECK_CHARACTERS >= data.length;
    const expected = (piece.length / 4) * 3 - (is_last ? padding : 0);
    try {
      if (set_from_base64.call(scratch, piece).written !== expected) return false;
    } catch (error) {
      // The decoder's answer to a character outside the alphabet.
      if (error instanceof SyntaxError) return false;
      throw error;
    }
  }
  return true;
}

/**
 * The check on hosts without the decoder. A loop over the characters, since
 * a regular expression over 4-character groups recurses per group, and on
 * the megabytes a kept part holds it fails (JavaScriptCore answers false, V8
 * overflows its stack).
 */
function has_base64_characters(data: string): boolean {
  let padding = 0;
  for (let index = 0; index < data.length; index += 1) {
    const code = data.charCodeAt(index);
    if (code === PADDING) {
      padding += 1;
      continue;
    }
    const alphabet =
      (code >= 0x41 && code <= 0x5a) ||
      (code >= 0x61 && code <= 0x7a) ||
      (code >= 0x30 && code <= 0x39) ||
      code === 0x2b ||
      code === 0x2f;
    if (!alphabet || padding > 0) return false;
  }
  return padding <= 2;
}
