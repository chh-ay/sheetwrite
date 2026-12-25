/** What kind of problem a {@link Problem} reports; branch on it, not on the message. */
export type ProblemCode =
  | "invalid-character"
  | "text-after-quote"
  | "unclosed-quote"
  | "uneven-row"
  | "long-text"
  | "binary-data"
  | "not-converted"
  | "guessed-delimiter"
  | "guessed-encoding"
  | "rows-left-out"
  | "formula-like-text"
  | "missing-character"
  | "above-cell-limit"
  | "repaired";

/** Something a call noticed that the caller should know about, with its place and what to do. */
export interface Problem {
  /** The kind of problem; branch on it. */
  readonly code: ProblemCode;

  /** `error` stops the call, `warning` may have changed data, `info` is worth a look. */
  readonly severity: "error" | "warning" | "info";

  /** The cell, such as `Orders!C12`; with `count`, the first of them. */
  readonly at?: string;

  /** How many places have the problem, when there is more than one. */
  readonly count?: number;

  /** With `count`, the first of these cells, ten at most; `at` is one of them. */
  readonly places?: readonly string[];

  /** What is wrong, in one sentence. */
  readonly message: string;

  /** What to do about it. */
  readonly hint: string;
}
