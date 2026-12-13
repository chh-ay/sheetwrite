/**
 * The check that a text is base64, for the kept parts of an XLSX source,
 * which can hold many megabytes.
 */

/** Base64 writes each group of 3 bytes as 4 characters. */
const GROUP_CHARACTERS = 4;
const GROUP_BYTES = 3;

/** Characters the decoder checks per call: whole groups, so that a piece ends where a group ends. */
const PIECE_CHARACTERS = 16_384 * GROUP_CHARACTERS;

/**
 * Whether `data`, whose length the caller checked is a multiple of 4, is
 * base64: alphabet characters, then at most two `=`.
 *
 * The runtime's decoder does the check, a piece at a time into a buffer whose
 * content is never read. The decoder skips ASCII whitespace, which is not
 * base64 here, so each piece must decode to every byte its length stands
 * for: whitespace and early padding leave fewer.
 */
export function isBase64Text(data: string): boolean {
  const longest_piece = Math.min(data.length, PIECE_CHARACTERS);
  const decoded_piece = new Uint8Array((longest_piece / GROUP_CHARACTERS) * GROUP_BYTES);
  const padding_characters = data.endsWith("==") ? 2 : data.endsWith("=") ? 1 : 0;

  for (let start = 0; start < data.length; start += PIECE_CHARACTERS) {
    const piece = data.slice(start, start + PIECE_CHARACTERS);
    const is_last_piece = start + PIECE_CHARACTERS >= data.length;
    const expected_bytes =
      (piece.length / GROUP_CHARACTERS) * GROUP_BYTES - (is_last_piece ? padding_characters : 0);
    try {
      if (decoded_piece.setFromBase64(piece).written !== expected_bytes) return false;
    } catch (error) {
      // The decoder's answer to a character outside the alphabet or misplaced padding.
      if (error instanceof SyntaxError) return false;
      throw error;
    }
  }
  return true;
}
