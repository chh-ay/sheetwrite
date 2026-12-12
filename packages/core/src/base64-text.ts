/**
 * The check that a text is base64, for the kept parts of an XLSX source,
 * which can hold many megabytes.
 */

const PADDING = 0x3d;

/**
 * Whether `data`, whose length the caller checked is a multiple of 4, is
 * base64: alphabet characters, then at most two `=`. A loop over the
 * characters, since a regular expression over 4-character groups recurses
 * per group, and on the megabytes a kept part holds it fails (JavaScriptCore
 * answers false, V8 overflows its stack).
 */
export function isBase64Text(data: string): boolean {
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
