import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { posix } from "node:path";
import { gunzipSync } from "node:zlib";

/**
 * A home directory names one developer's machine; committed files must stay
 * portable. `$HOME`, `${HOME}` and `~` count when the path goes on into a
 * personal folder; a tool's hidden folder, such as `~/.cargo`, is the same on
 * every machine.
 */
const HOME_PATH =
  /\/home\/[^/\s"'`]+\/|\/Users\/[^/\s"'`]+\/|[A-Za-z]:\\{1,2}Users\\{1,2}|(?:\$HOME|\$\{HOME\}|(?<![\w.~-])~)\/[^./\s"'`]/u;
/** The benchmark machines' host names. Split so this file does not name them. */
const HOST_NAME = new RegExp(
  `${["zeph", "yrus"].join("")}|${["chh", "ayy"].join("")}(?:-2)?\\.local`,
  "iu",
);
const LOCKFILE =
  /(?:^|\/)(?:bun\.lockb?|package-lock\.json|yarn\.lock|pnpm-lock\.yaml|Cargo\.lock)$/u;
const BINARY_BYTE = 0;
const GZIP_MAGIC = [0x1f, 0x8b] as const;
const WINDOWS_ABSOLUTE = /^[A-Za-z]:[\\/]/u;

/** Regular files only: symlinks and submodule gitlinks resolve to directories. */
const REGULAR_FILE_MODE = /^100(?:644|755) /u;
const SYMLINK_MODE = /^120000 /u;

export type LocalPathKind =
  | "home-directory path"
  | "host name"
  | "symlink outside the repository"
  | "PR screenshot";

/**
 * Whether `path` is a PR's screenshot. Those go on the `pr-assets` branch,
 * which a PR body links to; on develop they would ship in every checkout.
 */
export function isPrScreenshot(path: string): boolean {
  return path.startsWith("pr-assets/");
}

export interface LocalPathHit {
  path: string;
  line: number;
  text: string;
  kind: LocalPathKind;
}

/**
 * Report each line of a text file that names a home directory or the
 * benchmark machine's host. Gzip files are read decompressed: an archived log
 * or receipt is still committed text.
 */
export function findLocalPaths(path: string, contents: Uint8Array): LocalPathHit[] {
  if (contents[0] === GZIP_MAGIC[0] && contents[1] === GZIP_MAGIC[1]) {
    return findLocalPaths(path, gunzipSync(contents));
  }
  if (LOCKFILE.test(path) || contents.includes(BINARY_BYTE)) return [];
  const text = new TextDecoder().decode(contents);
  if (!HOME_PATH.test(text) && !HOST_NAME.test(text)) return [];
  return text.split("\n").flatMap((line, index): LocalPathHit[] => {
    const kind = HOME_PATH.test(line)
      ? "home-directory path"
      : HOST_NAME.test(line)
        ? "host name"
        : undefined;
    return kind === undefined ? [] : [{ path, line: index + 1, text: line.trim(), kind }];
  });
}

/**
 * Whether a tracked symlink at `path` points outside the repository, where
 * no other checkout has its target.
 */
export function symlinkLeavesRepository(path: string, target: string): boolean {
  if (posix.isAbsolute(target) || WINDOWS_ABSOLUTE.test(target)) return true;
  const resolved = posix.normalize(posix.join(posix.dirname(path), target));
  return resolved === ".." || resolved.startsWith("../");
}

/** Every local path, host name, outward symlink and PR screenshot in the files git tracks under `root`. */
export function findRepositoryLeaks(root: string): LocalPathHit[] {
  // `--stage` exposes each entry's file mode and blob.
  const entries = execFileSync("git", ["ls-files", "--stage", "-z"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  })
    .split("\0")
    .filter((entry) => entry.length > 0);
  return entries.flatMap((entry): LocalPathHit[] => {
    const path = entry.slice(entry.indexOf("\t") + 1);
    if (isPrScreenshot(path)) {
      return [{ path, line: 0, text: "push it to the pr-assets branch", kind: "PR screenshot" }];
    }
    if (SYMLINK_MODE.test(entry)) {
      const blob = entry.split(" ")[1] ?? "";
      const target = execFileSync("git", ["cat-file", "blob", blob], {
        cwd: root,
        encoding: "utf8",
      });
      return symlinkLeavesRepository(path, target)
        ? [{ path, line: 0, text: target, kind: "symlink outside the repository" }]
        : [];
    }
    if (!REGULAR_FILE_MODE.test(entry)) return [];
    return findLocalPaths(path, readFileSync(`${root}/${path}`));
  });
}

if (import.meta.main) {
  const root = execFileSync("git", ["rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim();
  const hits = findRepositoryLeaks(root);
  for (const hit of hits) console.error(`${hit.path}:${hit.line}: ${hit.kind}: ${hit.text}`);
  if (hits.length > 0) {
    console.error(
      "Use a repo-relative path, a <placeholder>, a commit SHA or the machine's hardware instead, and link inside the repository.",
    );
    process.exitCode = 1;
  }
}
