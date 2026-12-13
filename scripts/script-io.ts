import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname } from "node:path";

interface ProcessOutput {
  stdout: string;
  stderr: string;
  exitCode: number;
}

/**
 * Run `command`, drain both pipes while it runs, and return its stdout.
 * A nonzero exit throws the caller's `failure` text. Without `env` the child
 * gets this process's environment.
 */
export async function captureProcess(
  command: readonly string[],
  options: {
    cwd?: string;
    env?: Record<string, string | undefined>;
    stdin?: "ignore";
    failure: (output: ProcessOutput) => string;
  },
): Promise<string> {
  const child = Bun.spawn([...command], {
    cwd: options.cwd,
    env: options.env,
    stdin: options.stdin,
    stdout: "pipe",
    stderr: "pipe",
  });
  const [stdout, stderr, exit_code] = await Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
    child.exited,
  ]);

  if (exit_code !== 0) throw new Error(options.failure({ stdout, stderr, exitCode: exit_code }));
  return stdout;
}

/** Run `command` with this process's output streams; a nonzero exit throws. */
export async function runInherited(
  command: readonly string[],
  options: { cwd?: string; env?: Record<string, string | undefined> } = {},
): Promise<void> {
  const child = Bun.spawn([...command], {
    ...options,
    stdin: "ignore",
    stdout: "inherit",
    stderr: "inherit",
  });
  const exit_code = await child.exited;
  if (exit_code !== 0) throw new Error(`${command.join(" ")} failed with exit code ${exit_code}`);
}

export async function readJson<T>(path: string): Promise<T> {
  return JSON.parse(await readFile(path, "utf8")) as T;
}

/** Writes `content` unless `path` already holds it, so watchers and build caches stay quiet. */
export async function writeIfChanged(path: string, content: string): Promise<void> {
  const current = await readFile(path, "utf8").catch(() => undefined);
  if (current === content) return;
  await mkdir(dirname(path), { recursive: true });
  await writeFile(path, content);
}
