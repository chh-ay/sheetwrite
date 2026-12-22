/**
 * A byte stream over `chunks` that pulls one chunk per read, so no chunk is
 * produced before a reader asks for it. A failure or a cancel closes the
 * iterator; `normalizeError` maps the error the stream reports.
 */
export function readableBytes(
  chunks: Iterable<Uint8Array> | AsyncIterable<Uint8Array>,
  normalizeError: (error: unknown) => unknown = (error) => error,
): ReadableStream<Uint8Array> {
  const iterator =
    Symbol.asyncIterator in chunks ? chunks[Symbol.asyncIterator]() : chunks[Symbol.iterator]();
  return new ReadableStream<Uint8Array>(
    {
      async pull(controller) {
        try {
          const next = await iterator.next();
          if (next.done) controller.close();
          else controller.enqueue(next.value);
        } catch (error) {
          try {
            await iterator.return?.();
          } finally {
            controller.error(normalizeError(error));
          }
        }
      },
      async cancel() {
        await iterator.return?.();
      },
    },
    { highWaterMark: 0 },
  );
}
