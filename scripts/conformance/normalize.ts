import { createHash } from "node:crypto";

export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function isNonemptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/**
 * Canonical JSON used for immutable result and capture fingerprints. `known`
 * holds encodings already made of some of the values inside, such as each case
 * of a corpus, so the corpus's encoding reuses them instead of encoding again.
 */
export function canonicalJson(value: unknown, known?: ReadonlyMap<unknown, string>): string {
  const encoded_before = known?.get(value);
  if (encoded_before !== undefined) return encoded_before;
  if (Array.isArray(value)) return `[${value.map((item) => canonicalJson(item, known)).join(",")}]`;
  if (isObject(value)) {
    return `{${Object.keys(value)
      .sort()
      .map((key) => `${JSON.stringify(key)}:${canonicalJson(value[key], known)}`)
      .join(",")}}`;
  }
  if (typeof value === "number") {
    if (!Number.isFinite(value))
      throw new TypeError("Canonical JSON cannot encode non-finite numbers");
    if (Object.is(value, -0)) return "-0";
  }
  const encoded = JSON.stringify(value);
  if (encoded === undefined) throw new TypeError("Canonical JSON cannot encode undefined");
  return encoded;
}

/** The SHA-256 of `value`'s canonical JSON; a string counts as that JSON already. */
export function sha256(value: unknown): string {
  return createHash("sha256")
    .update(typeof value === "string" ? value : canonicalJson(value))
    .digest("hex");
}

export function sha256Bytes(value: Uint8Array): string {
  return createHash("sha256").update(value).digest("hex");
}
