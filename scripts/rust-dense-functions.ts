/** A function this long shows its steps: a blank line stands between them (CONTRIBUTING.md). */
const DENSE_FUNCTION_LINES = 25;

const FUNCTION_START =
  /^(\s*)(?:pub(?:\([\w: ]+\))? )?(?:default )?(?:const )?(?:async )?(?:unsafe )?(?:extern "\w+" )?fn (\w+)/;

export interface DenseFunction {
  readonly name: string;
  /** The line of its `fn`, from 1. */
  readonly line: number;
  readonly length: number;
}

function indent_of(line: string): number {
  return line.length - line.trimStart().length;
}

/**
 * Whether the body is one expression without a statement inside, such as a
 * table or a `match` that names a value per arm: it has no steps to separate.
 */
function is_one_expression(body: readonly string[], body_indent: number): boolean {
  const outer = body.filter((line) => indent_of(line) === body_indent);
  const is_one = outer[0] === body[0] && (outer.length === 1 || outer[1] === body.at(-1));
  if (!is_one || outer.length > 2) return false;
  // The arms of a `match` are its steps; a closure's body has steps of its own.
  return /^\s*match /.test(outer[0] ?? "") || !body.slice(0, -1).some((line) => line.endsWith(";"));
}

/** The functions in rustfmt's layout of `text` that are long and have no blank line. */
export function denseFunctions(text: string): DenseFunction[] {
  const lines = text.split("\n");
  const found: DenseFunction[] = [];

  for (const [start, line] of lines.entries()) {
    const match = FUNCTION_START.exec(line);
    if (match === null) continue;

    // rustfmt puts the closing brace under the `fn`; a declaration without a body ends in `;`.
    const [, indent = "", name = ""] = match;
    const end = lines.findIndex(
      (each, index) => index >= start && indent_of(each) === indent.length && /[;}]$/.test(each),
    );
    if (lines[end] !== `${indent}}`) continue;

    const length = end - start + 1;
    const whole = lines.slice(start, end);
    if (length < DENSE_FUNCTION_LINES || whole.some((each) => each.trim() === "")) continue;

    const signature_end = whole.findIndex((each) => each.endsWith("{"));
    const body = whole.slice(signature_end + 1);
    if (is_one_expression(body, indent.length + 4)) continue;
    found.push({ name, line: start + 1, length });
  }
  return found;
}
