/**
 * Base64 of bytes and back. The runtime's own `Uint8Array` methods (ES2026)
 * do the work where they exist: Chromium 140, Firefox 133, Safari 18.2, Node 25
 * and Bun. The older hosts this package runs on, which have ES2024 and no
 * more, go through a binary string.
 */

/** `Uint8Array.prototype.toBase64`; the ES2024 library this package compiles against lacks it. */
type NativeBase64Encoder = (this: Uint8Array) => string;

/** `Uint8Array.fromBase64`; the ES2024 library this package compiles against lacks it. */
type NativeBase64Decoder = (data: string) => Uint8Array<ArrayBuffer>;

/** Bytes per `String.fromCharCode` call; it stays below JavaScript argument count limits. */
const BINARY_STRING_CHUNK = 8192;

/** Base64 text of `bytes`, with padding. */
export function bytesToBase64(bytes: Uint8Array): string {
  const to_base64: NativeBase64Encoder | undefined = Reflect.get(Uint8Array.prototype, "toBase64");
  if (typeof to_base64 === "function") return to_base64.call(bytes);

  let binary = "";
  for (let at = 0; at < bytes.length; at += BINARY_STRING_CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(at, at + BINARY_STRING_CHUNK));
  }
  return btoa(binary);
}

/**
 * The bytes `text` is the base64 of. Like `atob`, it skips ASCII whitespace
 * and accepts text without padding, and it throws when `text` is not base64:
 * the runtime's decoder a `SyntaxError`, `atob` a `DOMException`.
 */
export function base64ToBytes(text: string): Uint8Array<ArrayBuffer> {
  const from_base64: NativeBase64Decoder | undefined = Reflect.get(Uint8Array, "fromBase64");
  if (typeof from_base64 === "function") return from_base64.call(Uint8Array, text);

  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index++) bytes[index] = binary.charCodeAt(index);
  return bytes;
}
