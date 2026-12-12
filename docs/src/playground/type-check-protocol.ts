/** Messages between the playground and its type-check worker (type-check-worker.ts). */

/** One type error, at its line of the example, from 1. */
export interface TypeDiagnostic {
  readonly line: number;
  readonly message: string;
}

/** Check `code`; the reply carries the same `id`. */
export interface TypeCheckRequest {
  readonly id: number;
  readonly code: string;
}

export type TypeCheckReply =
  | {
      readonly type: "progress";
      readonly receivedBytes: number;
      /** Unknown when the server compresses the file. */
      readonly totalBytes: number | undefined;
    }
  | {
      readonly type: "result";
      readonly id: number;
      readonly diagnostics: readonly TypeDiagnostic[];
    }
  | { readonly type: "failed"; readonly id: number; readonly message: string };
