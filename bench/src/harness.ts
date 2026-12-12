/** Helpers every benchmark harness shares: JSON shape checks, hashing and child processes. */
import { createHash } from "node:crypto";

/** `value` as a plain object; anything else throws, naming `path`. */
export function record(value: unknown, path: string): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    throw new TypeError(`${path} must be an object`);
  }
  return value as Record<string, unknown>;
}

/** `value` as a finite number of at least `minimum`; anything else throws, naming `path`. */
export function finite(value: unknown, path: string, minimum = Number.NEGATIVE_INFINITY): number {
  if (typeof value !== "number" || !Number.isFinite(value) || value < minimum) {
    throw new TypeError(`${path} must be a finite number >= ${minimum}`);
  }
  return value;
}

/** `value` as a boolean; anything else throws, naming `path`. */
export function bool(value: unknown, path: string): boolean {
  if (typeof value !== "boolean") throw new TypeError(`${path} must be a boolean`);
  return value;
}

/** `value` as a non-empty string; anything else throws, naming `path`. */
export function text(value: unknown, path: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new TypeError(`${path} must be a non-empty string`);
  }
  return value;
}

export function sha256(value: string | Uint8Array): string {
  return createHash("sha256").update(value).digest("hex");
}

/** Runs `command` and returns its trimmed stdout; a non-zero exit throws with its stderr. */
export function commandOutput(command: readonly string[], cwd?: string): string {
  const result = Bun.spawnSync([...command], { cwd, stdout: "pipe", stderr: "pipe" });
  if (result.exitCode !== 0) {
    throw new Error(`${command.join(" ")} failed: ${result.stderr.toString().trim()}`);
  }
  return result.stdout.toString().trim();
}
