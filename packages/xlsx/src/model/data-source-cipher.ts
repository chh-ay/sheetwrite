/*
 * The encrypted text of a data model's data source ([MS-XLDM] 2.6.2): its
 * connection string and impersonation password, encrypted with the model's
 * own key. This is file-format code, not security: the key ships in the same
 * file, in CryptKey.bin, "in its original form" ([MS-XLDM] 2.1.2.4).
 *
 * CryptKey.bin (2.1.2.4.1) is a 48-byte header, a SIMPLEBLOB key BLOB
 * (2.1.2.4.1.1.2) and a trailer. The BLOB is a PUBLICKEYSTRUC (CALG_3DES), the
 * exchange algorithm, then the session key as an exponent-of-one RSA
 * "encryption" (2.1.2.4.2): a PKCS #1 type 2 block, little-endian, so the
 * 24-byte Triple DES key is its first 24 bytes, reversed.
 *
 * The encrypted text, as Excel 16.0.20625 writes it (the specification does
 * not give it): Base64 of a 4-byte IV length (8), a 4-byte kind, the IV, then
 * the UTF-16LE text with a NUL terminator, PKCS #5 padded and encrypted with
 * Triple DES (EDE) in CBC mode. Excel breaks the Base64 into 76-character
 * lines, each followed by a space and a line feed, and brackets a connection
 * string with `[EncryptedDataStart]` and `[EncryptedDataEnd]`.
 */

/** What an encrypted text holds; Excel writes its kind into the header. */
export type DataSourceTextKind = "connectionString" | "password";

const KIND_WORDS: Readonly<Record<DataSourceTextKind, number>> = {
  connectionString: 0x0800_0002,
  password: 0,
};
const IV_BYTES = 8;
const HEADER_BYTES = 8;
const BLOCK_BYTES = 8;
const KEY_BYTES = 24;
/** 2.1.2.4.1.1.1: the header's size; the key BLOB starts after it. */
const CRYPT_KEY_HEADER_BYTES = 48;
/** The PUBLICKEYSTRUC and the exchange algorithm's ALG_ID before the key block. */
const KEY_BLOB_PREFIX_BYTES = 12;
const CALG_3DES = 0x6603;
const SIMPLEBLOB = 1;
const LINE_CHARACTERS = 76;
const START = "[EncryptedDataStart]";
const END = "[EncryptedDataEnd]";

/**
 * The Triple DES key of a model's CryptKey.bin, or undefined for a file that
 * isn't a CALG_3DES SIMPLEBLOB with its key in the clear.
 */
export function cryptKeyBytes(file: Uint8Array): Uint8Array | undefined {
  const blob = CRYPT_KEY_HEADER_BYTES;
  const view = new DataView(file.buffer, file.byteOffset, file.byteLength);
  if (file.length < blob + KEY_BLOB_PREFIX_BYTES + KEY_BYTES + 1) return undefined;
  if (file[blob] !== SIMPLEBLOB || view.getUint32(blob + 4, true) !== CALG_3DES) return undefined;
  const block = file.subarray(blob + KEY_BLOB_PREFIX_BYTES);
  // The byte after the key is the zero that ends the padding.
  if (block[KEY_BYTES] !== 0) return undefined;
  return block.slice(0, KEY_BYTES).reverse();
}

function base64(bytes: Uint8Array): string {
  let text = "";
  for (const byte of bytes) text += String.fromCharCode(byte);
  return btoa(text);
}

/** Excel's encrypted text of `text`, with `iv` as its initialization vector. */
export function encryptDataSourceText(
  text: string,
  kind: DataSourceTextKind,
  key: Uint8Array,
  iv: Uint8Array,
): string {
  const length = (text.length + 1) * 2;
  const padding = BLOCK_BYTES - (length % BLOCK_BYTES);
  const plain = new Uint8Array(length + padding).fill(padding, length);
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    plain[index * 2] = code & 0xff;
    plain[index * 2 + 1] = code >>> 8;
  }
  const cipher = tripleDesCbc(plain, key, iv, true);
  const bytes = new Uint8Array(HEADER_BYTES + IV_BYTES + cipher.length);
  const view = new DataView(bytes.buffer);
  view.setUint32(0, IV_BYTES, true);
  view.setUint32(4, KIND_WORDS[kind], true);
  bytes.set(iv, HEADER_BYTES);
  bytes.set(cipher, HEADER_BYTES + IV_BYTES);
  const encoded = base64(bytes);
  let lines = "";
  for (let start = 0; start < encoded.length; start += LINE_CHARACTERS) {
    lines += `${encoded.slice(start, start + LINE_CHARACTERS)} \n`;
  }
  return kind === "connectionString" ? `${START}${lines}${END}` : lines;
}

/** The text of an encrypted text Excel wrote, or undefined when `key` doesn't open it. */
export function decryptDataSourceText(encrypted: string, key: Uint8Array): string | undefined {
  const body = encrypted.replace(START, "").replace(END, "").replace(/\s+/gu, "");
  let binary: string;
  try {
    binary = atob(body);
  } catch {
    return undefined;
  }
  const bytes = Uint8Array.from(binary, (character) => character.charCodeAt(0));
  const cipher = bytes.subarray(HEADER_BYTES + IV_BYTES);
  const view = new DataView(bytes.buffer);
  if (bytes.length < HEADER_BYTES + IV_BYTES || view.getUint32(0, true) !== IV_BYTES)
    return undefined;
  if (cipher.length === 0 || cipher.length % BLOCK_BYTES !== 0) return undefined;
  const plain = tripleDesCbc(
    cipher,
    key,
    bytes.subarray(HEADER_BYTES, HEADER_BYTES + IV_BYTES),
    false,
  );
  const padding = plain[plain.length - 1] ?? 0;
  if (padding < 1 || padding > BLOCK_BYTES) return undefined;
  const length = plain.length - padding;
  if (length < 2 || length % 2 !== 0 || plain[length - 1] !== 0 || plain[length - 2] !== 0) {
    return undefined;
  }
  let text = "";
  for (let index = 0; index < length - 2; index += 2) {
    text += String.fromCharCode((plain[index] ?? 0) | ((plain[index + 1] ?? 0) << 8));
  }
  return text;
}

/*
 * DES (FIPS 46-3) on 32-bit halves. The tables are the standard's, with
 * positions counted from 1 at the most significant bit.
 */

const INITIAL_PERMUTATION = [
  58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62, 54, 46, 38, 30, 22, 14, 6, 64,
  56, 48, 40, 32, 24, 16, 8, 57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61, 53,
  45, 37, 29, 21, 13, 5, 63, 55, 47, 39, 31, 23, 15, 7,
];
const FINAL_PERMUTATION = [
  40, 8, 48, 16, 56, 24, 64, 32, 39, 7, 47, 15, 55, 23, 63, 31, 38, 6, 46, 14, 54, 22, 62, 30, 37,
  5, 45, 13, 53, 21, 61, 29, 36, 4, 44, 12, 52, 20, 60, 28, 35, 3, 43, 11, 51, 19, 59, 27, 34, 2,
  42, 10, 50, 18, 58, 26, 33, 1, 41, 9, 49, 17, 57, 25,
];
const EXPANSION = [
  32, 1, 2, 3, 4, 5, 4, 5, 6, 7, 8, 9, 8, 9, 10, 11, 12, 13, 12, 13, 14, 15, 16, 17, 16, 17, 18, 19,
  20, 21, 20, 21, 22, 23, 24, 25, 24, 25, 26, 27, 28, 29, 28, 29, 30, 31, 32, 1,
];
const ROUND_PERMUTATION = [
  16, 7, 20, 21, 29, 12, 28, 17, 1, 15, 23, 26, 5, 18, 31, 10, 2, 8, 24, 14, 32, 27, 3, 9, 19, 13,
  30, 6, 22, 11, 4, 25,
];
const KEY_CHOICE_1 = [
  57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 27, 19, 11, 3, 60,
  52, 44, 36, 63, 55, 47, 39, 31, 23, 15, 7, 62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21,
  13, 5, 28, 20, 12, 4,
];
const KEY_CHOICE_2 = [
  14, 17, 11, 24, 1, 5, 3, 28, 15, 6, 21, 10, 23, 19, 12, 4, 26, 8, 16, 7, 27, 20, 13, 2, 41, 52,
  31, 37, 47, 55, 30, 40, 51, 45, 33, 48, 44, 49, 39, 56, 34, 53, 46, 42, 50, 36, 29, 32,
];
const KEY_SHIFTS = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const SUBSTITUTIONS = [
  [
    14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11,
    9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9, 1, 7, 5,
    11, 3, 14, 10, 0, 6, 13,
  ],
  [
    15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1, 10,
    6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15, 4, 2,
    11, 6, 7, 12, 0, 5, 14, 9,
  ],
  [
    10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12,
    11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6, 9, 8, 7, 4,
    15, 14, 3, 11, 5, 2, 12,
  ],
  [
    7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1,
    10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 1, 13, 8, 9,
    4, 5, 11, 12, 7, 2, 14,
  ],
  [
    2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10,
    3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14, 2, 13, 6,
    15, 0, 9, 10, 4, 5, 3,
  ],
  [
    12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14,
    0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5, 15, 10,
    11, 14, 1, 7, 6, 0, 8, 13,
  ],
  [
    4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12,
    2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4, 10, 7, 9,
    5, 0, 15, 14, 2, 3, 12,
  ],
  [
    13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11,
    0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10, 8, 13,
    15, 12, 9, 0, 3, 5, 6, 11,
  ],
];

/** The bit at 1-based `position` of `bits`, a big-endian bit string of `width` bits. */
function bit_at(bits: bigint, width: number, position: number): bigint {
  return (bits >> BigInt(width - position)) & 1n;
}

/** `bits` (of `width` bits) rearranged by `table`. */
function permuted(bits: bigint, width: number, table: readonly number[]): bigint {
  let result = 0n;
  for (const position of table) result = (result << 1n) | bit_at(bits, width, position);
  return result;
}

/** The 16 round keys of an 8-byte DES key, 48 bits each. */
function round_keys(key: Uint8Array): bigint[] {
  let bits = 0n;
  for (const byte of key) bits = (bits << 8n) | BigInt(byte);
  const chosen = permuted(bits, 64, KEY_CHOICE_1);
  let left = chosen >> 28n;
  let right = chosen & 0xfff_ffffn;
  const rotate = (half: bigint, by: number) =>
    ((half << BigInt(by)) | (half >> BigInt(28 - by))) & 0xfff_ffffn;
  return KEY_SHIFTS.map((shift) => {
    left = rotate(left, shift);
    right = rotate(right, shift);
    return permuted((left << 28n) | right, 56, KEY_CHOICE_2);
  });
}

/** The cipher function f of one round on the 32-bit right half. */
function round_function(right: bigint, key: bigint): bigint {
  const mixed = permuted(right, 32, EXPANSION) ^ key;
  let substituted = 0n;
  for (const [box, table] of SUBSTITUTIONS.entries()) {
    const six = Number((mixed >> BigInt(42 - box * 6)) & 0x3fn);
    const row = ((six & 0x20) >> 4) | (six & 1);
    const column = (six >> 1) & 0xf;
    substituted = (substituted << 4n) | BigInt(table[row * 16 + column] ?? 0);
  }
  return permuted(substituted, 32, ROUND_PERMUTATION);
}

/** One DES block through `keys`, in order for encryption, reversed for decryption. */
function des_block(block: bigint, keys: readonly bigint[]): bigint {
  const initial = permuted(block, 64, INITIAL_PERMUTATION);
  let left = initial >> 32n;
  let right = initial & 0xffff_ffffn;
  for (const key of keys) {
    const next = left ^ round_function(right, key);
    left = right;
    right = next;
  }
  return permuted((right << 32n) | left, 64, FINAL_PERMUTATION);
}

/** Triple DES (EDE, three keys) in CBC mode over whole blocks of `data`. */
export function tripleDesCbc(
  data: Uint8Array,
  key: Uint8Array,
  iv: Uint8Array,
  encrypt: boolean,
): Uint8Array {
  const [first, second, third] = [0, 8, 16].map((start) =>
    round_keys(key.subarray(start, start + 8)),
  );
  const forward = (keys: bigint[] | undefined) => keys ?? [];
  const backward = (keys: bigint[] | undefined) => [...(keys ?? [])].reverse();
  const read = (bytes: Uint8Array, at: number) => {
    let value = 0n;
    for (let index = 0; index < BLOCK_BYTES; index += 1) {
      value = (value << 8n) | BigInt(bytes[at + index] ?? 0);
    }
    return value;
  };
  const output = new Uint8Array(data.length);
  let chain = read(iv, 0);
  for (let at = 0; at < data.length; at += BLOCK_BYTES) {
    const block = read(data, at);
    const result = encrypt
      ? des_block(
          des_block(des_block(block ^ chain, forward(first)), backward(second)),
          forward(third),
        )
      : des_block(des_block(des_block(block, backward(third)), forward(second)), backward(first)) ^
        chain;
    chain = encrypt ? result : block;
    for (let index = 0; index < BLOCK_BYTES; index += 1) {
      output[at + index] = Number((result >> BigInt(56 - index * 8)) & 0xffn);
    }
  }
  return output;
}
