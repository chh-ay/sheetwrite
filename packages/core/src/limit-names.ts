/** Limits that a release removed, each with the one that replaces it. */
const REPLACED_LIMITS: Readonly<Record<string, string>> = {
  maxDenseCells: "maxFilledCells",
  maxLocalPagedCells: "maxFilledCells",
  maxLogicalCellsPerSheet: "maxFilledCells",
};

/** A limit that an app sets but that does not exist. */
interface UnknownLimit {
  readonly name: string;
  /** What to set instead. */
  readonly hint: string;
}

/**
 * The first name in `overrides` that is not in `known`. Leaving it out without
 * a word would open a document without the protection that the app asked for.
 */
export function unknownLimit(
  overrides: object,
  known: readonly string[],
): UnknownLimit | undefined {
  const name = Object.keys(overrides).find((key) => !known.includes(key));
  if (name === undefined) return undefined;

  const replacement = Object.hasOwn(REPLACED_LIMITS, name) ? REPLACED_LIMITS[name] : undefined;
  return {
    name,
    hint:
      replacement === undefined
        ? `The limits are ${known.join(", ")}`
        : `Set ${replacement} instead`,
  };
}
