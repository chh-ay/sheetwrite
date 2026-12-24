// Values whose keys are in one order, to compare them or to write the same file each time.

/** `value` with the keys of each object sorted. */
export function canonicalValue(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(canonicalValue);
  if (value === null || typeof value !== "object") return value;
  const output: Record<string, unknown> = {};
  for (const key of Object.keys(value).sort()) {
    output[key] = canonicalValue(Reflect.get(value, key));
  }
  return output;
}

/** `value` as JSON, the same for each order of its keys. */
export function canonicalJson(value: unknown): string {
  return JSON.stringify(canonicalValue(value));
}
