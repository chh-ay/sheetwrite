import type { CsvSource } from "../types/csv.js";

/** Bytes given to the engine at once; it reads them in well under a millisecond. */
const PIECE_BYTES = 64 * 1024;

export interface CsvBytes {
  readonly pieces: AsyncIterable<Uint8Array>;
  readonly totalBytes?: number;
}

/** The bytes of `source` in small pieces; a string as UTF-8. */
export function csvBytes(source: CsvSource, signal?: AbortSignal): CsvBytes {
  if (typeof source === "string") return { pieces: text_pieces(source) };
  if (source instanceof ReadableStream) return { pieces: stream_pieces(source, signal) };
  if (source instanceof Blob) {
    return { pieces: stream_pieces(source.stream(), signal), totalBytes: source.size };
  }
  const bytes = source instanceof Uint8Array ? source : new Uint8Array(source);
  return { pieces: byte_pieces(bytes), totalBytes: bytes.byteLength };
}

async function* text_pieces(text: string): AsyncGenerator<Uint8Array> {
  const encoder = new TextEncoder();
  // UTF-8 takes at most three bytes for a UTF-16 unit.
  const buffer = new Uint8Array(PIECE_BYTES * 3);
  for (let start = 0; start < text.length;) {
    let end = Math.min(text.length, start + PIECE_BYTES);
    const last = text.charCodeAt(end - 1);
    const cuts_a_pair = end < text.length && last >= 0xd800 && last < 0xdc00;
    if (cuts_a_pair) end -= 1;
    const { written } = encoder.encodeInto(text.slice(start, end), buffer);
    yield buffer.subarray(0, written);
    start = end;
  }
}

async function* byte_pieces(bytes: Uint8Array): AsyncGenerator<Uint8Array> {
  for (let start = 0; start < bytes.length; start += PIECE_BYTES) {
    yield bytes.subarray(start, start + PIECE_BYTES);
  }
}

async function* stream_pieces(
  stream: ReadableStream<Uint8Array>,
  signal: AbortSignal | undefined,
): AsyncGenerator<Uint8Array> {
  const reader = stream.getReader();
  const cancel = (): Promise<void> => reader.cancel(signal?.reason).catch(() => {});
  // Ends a read that waits for a slow source.
  signal?.addEventListener("abort", cancel);
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return;
      yield* byte_pieces(value);
    }
  } finally {
    signal?.removeEventListener("abort", cancel);
    // Without effect on a stream read to its end.
    await cancel();
    reader.releaseLock();
  }
}
