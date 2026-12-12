/**
 * Normalizes the crawler-generated sitemap after `vite build`.
 *
 * The TanStack Start crawler records every discovered link verbatim, which
 * leaves entries a sitemap must not contain: fragment URLs
 * (`/docs/api/core/grid/#grid-set-zoom`), query variants of one page, files
 * such as `llms.txt`, slash/non-slash duplicates of the same page, and routes
 * that deliberately carry `noindex` (test fixtures, the MDX proof page, and the
 * 404 page). Canonical URLs on every page use the trailing-slash form, so the
 * sitemap does too.
 *
 * The crawler stamps every URL with the build date. Search engines trust a
 * `<lastmod>` only while it tracks real changes, so each page gets the date of
 * the last commit that changed what it renders instead: its hand-written file,
 * the lines that declare its API symbol, or the data it is generated from. A
 * page whose sources are unknown gets no `<lastmod>` rather than a build date.
 * Two `git log` runs read every date: one lists the files each commit touched,
 * the other the changed lines of the files that declare API symbols.
 */
import { readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, normalize, resolve } from "node:path";

/** Fixture, proof and error pages: `noindex`, and left out of the sitemap. */
export const NOINDEX_ROUTES = [/^\/test\//, /^\/docs\/proof\//, /^\/404\/$/];
/** A last path segment with an extension (`llms.txt`) is a file, not an HTML page. */
const FILE_PATH = /\.[a-z0-9]+$/i;
const repository_root = resolve(import.meta.dir, "..");
/** A hand-written page's "Edit this page" link names the file it renders. */
const EDIT_LINK = /href="https:\/\/github\.com\/chh-ay\/sheetwrite\/edit\/develop\/([^"#?]+)"/;
/** An API page's Source row names the file, and for a symbol the line, that declares it. */
const SOURCE_ROW =
  /<dt>Source<\/dt><dd><a href="https:\/\/github\.com\/chh-ay\/sheetwrite\/blob\/develop\/([^"#?]+)(#L\d+)?"/;
/** Any other repository file a page links, such as a framework page's workbench source. */
const BLOB_LINK = /href="https:\/\/github\.com\/chh-ay\/sheetwrite\/blob\/develop\/([^"#?]+)/g;
/** The pages `scripts/docs.ts` generates from repository data, by route prefix. */
const GENERATED_SOURCES: ReadonlyArray<readonly [string, readonly string[]]> = [
  [
    "/docs/reference/formula-functions/",
    ["test/conformance/formula-contract.inventory.json", "scripts/formula-reference.json"],
  ],
  [
    "/docs/reference/excel-function-coverage/",
    ["test/conformance/formula-contract.inventory.json", "scripts/excel-functions.json"],
  ],
  ["/docs/reference/moved-guides/", ["docs/src/lib/moved-pages.ts"]],
  [
    "/docs/performance/",
    [
      "scripts/docs-performance.ts",
      "bench/results/",
      "scripts/size-history.json",
      "scripts/size-report.json",
    ],
  ],
];
/**
 * Pages that list the API reference: each changes when a page under
 * `/docs/api/` does. An entry page (`/docs/api/core/`) also lists the
 * summaries of the symbol pages under it.
 */
const API_ROOT = "/docs/api/";
const API_LISTINGS = [API_ROOT, "/docs/reference/package-entry-points/"];
/**
 * Site code that frames many pages rather than holding one page's content:
 * a route's or page's import of it does not date the page.
 */
const SHARED_SITE_CODE =
  /^docs\/src\/(?:lib|islands|generated|styles)\/|^docs\/src\/showcases\/layout\/|^docs\/src\/components\/(?:SiteTopbar|Icon)\.|\.css$/;
/** A local import in a module or MDX page: relative, or through the `@docs` alias. */
const LOCAL_IMPORT =
  /^\s*import\s+(?:[^"';]*?\s+from\s+)?["']((?:\.{1,2}|@docs)\/[^"'?]+)(?:\?[^"']*)?["']/gm;
/** A declaration source: `path#L37`, the declaration that starts on line 37. */
const DECLARATION_SOURCE = /^(.+)#L(\d+)$/;
/** `--format` of both `git log` runs: a NUL, then the commit date (YYYY-MM-DD). */
const COMMIT_MARK = "\0";
const HUNK_HEADER = /^@@ -\d+(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;
const DIFF_HEADER = "diff --git a/";
const DIFF_HEADER_SEPARATOR = " b/";
/** A top-level line that starts a new statement, not one that closes the current one. */
const STATEMENT_START = /^[^\s})\]]/;
const COMMENT_END = /\*\/\s*$/;
const COMMENT_START = /^\s*\/\*/;
/** A line directly above a declaration that belongs to it: a line comment, decorator or attribute. */
const ATTACHED_LINE = /^\s*(?:\/\/|@|#\[)/;
const OVERLOADED_FUNCTION = /^export\s+(?:declare\s+)?function\s+([\w$]+)/;
/** A page's own module or MDX file, whose direct imports it renders too. */
const PAGE_MODULE = /^docs\/src\/(?:content|routes)\/.+\.(?:tsx|mdx?)$/;

export function normalizeSitemap(xml: string): { xml: string; kept: number; dropped: number } {
  const entries = xml.match(/<url>[\s\S]*?<\/url>/g) ?? [];
  const seen = new Set<string>();
  const kept: string[] = [];
  let dropped = 0;
  for (const entry of entries) {
    const loc = entry.match(/<loc>([^<]+)<\/loc>/)?.[1];
    if (loc === undefined) {
      dropped++;
      continue;
    }
    const url = new URL(loc);
    if (url.hash !== "" || loc.includes("#")) {
      dropped++;
      continue;
    }
    // A query variant's page names the plain URL as canonical, so listing it
    // would contradict the canonical and spend crawl budget on a duplicate.
    if (url.search !== "" || FILE_PATH.test(url.pathname)) {
      dropped++;
      continue;
    }
    if (!url.pathname.endsWith("/")) url.pathname = `${url.pathname}/`;
    if (NOINDEX_ROUTES.some((route) => route.test(url.pathname))) {
      dropped++;
      continue;
    }
    if (seen.has(url.href)) {
      dropped++;
      continue;
    }
    seen.add(url.href);
    kept.push(entry.replace(/<loc>[^<]+<\/loc>/, `<loc>${url.href}</loc>`));
  }
  const header = xml.slice(0, xml.indexOf("<url>"));
  const footer = "</urlset>\n";
  return { xml: `${header}${kept.join("\n")}\n${footer}`, kept: kept.length, dropped };
}

/**
 * What a page renders, as repository sources: a file (`path`), a directory
 * (`path/`) or one declaration (`path#L37`). A hand-written page renders the
 * file its edit link names; an API page the declaration or entry file its
 * Source row names (an API listing or asset page has none); a generated
 * reference page its data; any other page its route module
 * (`/showcases/queries/` is `docs/src/routes/showcases.queries.tsx`) and the
 * repository files it links.
 */
export function pageSources(pathname: string, html: string): string[] {
  const edited = html.match(EDIT_LINK)?.[1];
  if (edited !== undefined) return [decodeURIComponent(edited)];
  if (pathname.startsWith(API_ROOT)) {
    const source = html.match(SOURCE_ROW);
    return source === null ? [] : [`${decodeURIComponent(source[1] ?? "")}${source[2] ?? ""}`];
  }
  const generated = GENERATED_SOURCES.find(([prefix]) => pathname.startsWith(prefix));
  if (generated !== undefined) return [...generated[1]];
  const module = pathname.split("/").filter(Boolean).join(".") || "index";
  const linked = [...html.matchAll(BLOB_LINK)].map((match) => decodeURIComponent(match[1] ?? ""));
  return [
    ...new Set([`docs/src/routes/${module}.tsx`, `docs/src/routes/${module}.index.tsx`, ...linked]),
  ];
}

/** Sets each entry's `<lastmod>` to the date `lastmodOf` returns for its path, or removes it. */
export function setLastmods(
  xml: string,
  lastmodOf: (pathname: string) => string | undefined,
): string {
  return xml.replace(/<url>[\s\S]*?<\/url>/g, (entry) => {
    const loc = entry.match(/<loc>([^<]+)<\/loc>/)?.[1] ?? "";
    const date = lastmodOf(new URL(loc).pathname);
    if (date === undefined) return entry.replace(/\s*<lastmod>[^<]*<\/lastmod>/, "");
    const lastmod = `<lastmod>${date}</lastmod>`;
    return /<lastmod>[^<]*<\/lastmod>/.test(entry)
      ? entry.replace(/<lastmod>[^<]*<\/lastmod>/, lastmod)
      : entry.replace(/<\/loc>/, `</loc>\n    ${lastmod}`);
  });
}

/** Lines (1-based, inclusive) of one declaration in a source file. */
export interface DeclarationLines {
  first: number;
  last: number;
}

/** A declaration an API page renders: its file and its lines at HEAD. */
export interface Declaration extends DeclarationLines {
  path: string;
}

/**
 * The lines of the declaration that starts on `line`: with the doc comment,
 * line comments, decorators and attributes directly above it, and the
 * overloads that follow it. It ends before the next line that starts a
 * top-level statement, which formatted TypeScript starts in column 0.
 */
export function declarationLines(text: string, line: number): DeclarationLines {
  const lines = text.split("\n");
  // `first` and `next` are 0-based indexes into `lines`.
  let first = line - 1;
  for (;;) {
    const above = lines[first - 1];
    if (above === undefined) break;
    if (COMMENT_END.test(above)) {
      first--;
      while (first > 0 && !COMMENT_START.test(lines[first] ?? "")) first--;
    } else if (ATTACHED_LINE.test(above)) first--;
    else break;
  }
  const overloaded = lines[line - 1]?.match(OVERLOADED_FUNCTION)?.[1];
  let next = line;
  for (;;) {
    while (next < lines.length && !STATEMENT_START.test(lines[next] ?? "")) next++;
    if (overloaded === undefined || lines[next]?.match(OVERLOADED_FUNCTION)?.[1] !== overloaded)
      break;
    next++;
  }
  let last = next;
  while (last > line && (lines[last - 1] ?? "").trim() === "") last--;
  return { first: first + 1, last };
}

/** The newest commit date of each path in `git log --name-only --format=%x00%cs` output. */
function file_commit_dates(log: string): Map<string, string> {
  const dates = new Map<string, string>();
  for (const commit of log.split(COMMIT_MARK)) {
    const [date = "", ...paths] = commit.split("\n");
    for (const path of paths) if (path !== "" && !dates.has(path)) dates.set(path, date);
  }
  return dates;
}

interface Hunk {
  old_count: number;
  new_start: number;
  new_count: number;
}

/**
 * Where `lines` were before the commit whose `hunks` (of one file, `-U0`)
 * these are, or `undefined` when a hunk changed one of them.
 */
function lines_before(
  hunks: readonly Hunk[],
  lines: DeclarationLines,
): DeclarationLines | undefined {
  let shift = 0;
  for (const hunk of hunks) {
    if (hunk.new_count === 0) {
      // A deletion between the new lines `new_start` and `new_start + 1`.
      if (hunk.new_start >= lines.first && hunk.new_start < lines.last) return undefined;
      if (hunk.new_start < lines.first) shift += hunk.old_count;
      continue;
    }
    const hunk_last = hunk.new_start + hunk.new_count - 1;
    if (hunk.new_start <= lines.last && hunk_last >= lines.first) return undefined;
    if (hunk_last < lines.first) shift += hunk.old_count - hunk.new_count;
  }
  return { first: lines.first + shift, last: lines.last + shift };
}

/**
 * The date of the newest commit that changed a line of each declaration, from
 * `git log -p -U0 --no-renames --format=%x00%cs` output, newest commit first.
 * Walking back through history, each commit's hunks either touch a
 * declaration's lines, which dates it, or move them to where they were before
 * the commit. The commit that added the file dates the declarations left.
 */
export function declarationDates(
  log: string,
  declarations: readonly Declaration[],
): Map<Declaration, string> {
  const dates = new Map<Declaration, string>();
  const tracked = new Map<string, Array<{ declaration: Declaration; lines: DeclarationLines }>>();
  for (const declaration of declarations) {
    const entries = tracked.get(declaration.path) ?? [];
    entries.push({ declaration, lines: declaration });
    tracked.set(declaration.path, entries);
  }
  let date = "";
  let path = "";
  let is_added = false;
  let hunks: Hunk[] = [];
  const settle_file = (): void => {
    const entries = tracked.get(path);
    if (entries === undefined) return;
    const remaining = entries.flatMap((entry) => {
      const before = is_added ? undefined : lines_before(hunks, entry.lines);
      if (before !== undefined) return [{ declaration: entry.declaration, lines: before }];
      dates.set(entry.declaration, date);
      return [];
    });
    if (remaining.length > 0) tracked.set(path, remaining);
    else tracked.delete(path);
  };
  for (const line of log.split("\n")) {
    if (line.startsWith(COMMIT_MARK) || line.startsWith(DIFF_HEADER)) {
      if (path !== "") settle_file();
      path = "";
      hunks = [];
      is_added = false;
      if (line.startsWith(COMMIT_MARK)) {
        date = line.slice(COMMIT_MARK.length);
      } else {
        // "diff --git a/<path> b/<path>": without renames both paths are the same.
        const path_length = (line.length - DIFF_HEADER.length - DIFF_HEADER_SEPARATOR.length) / 2;
        path = line.slice(DIFF_HEADER.length, DIFF_HEADER.length + path_length);
      }
    } else if (line.startsWith("new file mode")) {
      is_added = true;
    } else {
      const hunk = HUNK_HEADER.exec(line);
      if (hunk !== null) {
        hunks.push({
          old_count: Number(hunk[1] ?? "1"),
          new_start: Number(hunk[2]),
          new_count: Number(hunk[3] ?? "1"),
        });
      }
    }
  }
  if (path !== "") settle_file();
  return dates;
}

function git(args: readonly string[]): string {
  const result = Bun.spawnSync(["git", ...args], { cwd: repository_root });
  if (!result.success) throw new Error(`git ${args.join(" ")} failed: ${result.stderr.toString()}`);
  return result.stdout.toString();
}

function is_file(path: string): boolean {
  return statSync(join(repository_root, path), { throwIfNoEntry: false })?.isFile() === true;
}

/** The local modules a page module or MDX file imports, except shared site code. */
function local_imports(path: string): string[] {
  const text = readFileSync(join(repository_root, path), "utf8");
  const imports: string[] = [];
  for (const match of text.matchAll(LOCAL_IMPORT)) {
    const specifier = match[1] ?? "";
    const base = normalize(
      specifier.startsWith("@docs/")
        ? join("docs/src", specifier.slice("@docs/".length))
        : join(dirname(path), specifier),
    );
    const stem = base.replace(/\.js$/, "");
    const module = [
      base,
      `${stem}.ts`,
      `${stem}.tsx`,
      `${stem}/index.ts`,
      `${stem}/index.tsx`,
    ].find(is_file);
    if (module !== undefined && !SHARED_SITE_CODE.test(module)) imports.push(module);
  }
  return imports;
}

function newest(dates: ReadonlyArray<string | undefined>): string | undefined {
  let newest_date: string | undefined;
  for (const date of dates) {
    if (date !== undefined && (newest_date === undefined || date > newest_date)) newest_date = date;
  }
  return newest_date;
}

/**
 * Each page's lastmod: the newest commit date of its sources, or `undefined`
 * when none of them has one. An API listing page takes the newest date of the
 * pages it lists.
 */
function page_lastmods(
  client_directory: string,
  pathnames: readonly string[],
): Map<string, string | undefined> {
  const page_sources = new Map(
    pathnames.map((pathname) => {
      const html = readFileSync(join(client_directory, pathname, "index.html"), "utf8");
      const sources = pageSources(pathname, html).flatMap((source) =>
        PAGE_MODULE.test(source) && is_file(source) ? [source, ...local_imports(source)] : [source],
      );
      return [pathname, sources];
    }),
  );
  const texts = new Map<string, string>();
  const declarations = new Map<string, Declaration>();
  for (const source of new Set([...page_sources.values()].flat())) {
    const match = DECLARATION_SOURCE.exec(source);
    const path = match?.[1];
    if (match === null || path === undefined || !is_file(path)) continue;
    const text = texts.get(path) ?? readFileSync(join(repository_root, path), "utf8");
    texts.set(path, text);
    declarations.set(source, { path, ...declarationLines(text, Number(match[2])) });
  }
  const file_dates = file_commit_dates(
    git(["log", "--no-renames", "--name-only", "--format=%x00%cs"]),
  );
  const declaring_files = [...texts.keys()];
  const declaration_dates =
    declaring_files.length === 0
      ? new Map<Declaration, string>()
      : declarationDates(
          git([
            "log",
            "--no-renames",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "-p",
            "-U0",
            "--format=%x00%cs",
            "--",
            ...declaring_files,
          ]),
          [...declarations.values()],
        );
  const source_date = (source: string): string | undefined => {
    const declaration = declarations.get(source);
    if (declaration !== undefined) return declaration_dates.get(declaration);
    if (source.endsWith("/")) {
      return newest(
        [...file_dates].filter(([path]) => path.startsWith(source)).map(([, date]) => date),
      );
    }
    return is_file(source) ? file_dates.get(source) : undefined;
  };
  const own_dates = new Map(
    [...page_sources].map(([pathname, sources]) => [pathname, newest(sources.map(source_date))]),
  );
  return new Map(
    pathnames.map((pathname) => {
      const listed = API_LISTINGS.includes(pathname)
        ? pathnames.filter((other) => other.startsWith(API_ROOT))
        : pathname.startsWith(API_ROOT)
          ? pathnames.filter((other) => other.startsWith(pathname))
          : [pathname];
      return [pathname, newest([pathname, ...listed].map((page) => own_dates.get(page)))];
    }),
  );
}

if (import.meta.main) {
  const [client_directory] = process.argv.slice(2);
  if (client_directory === undefined) {
    throw new Error("usage: bun scripts/normalize-sitemap.ts <built client directory>");
  }
  const path = resolve(client_directory, "sitemap.xml");
  const { xml, kept, dropped } = normalizeSitemap(readFileSync(path, "utf8"));
  if (kept === 0) throw new Error("sitemap normalization produced zero URLs");
  const pathnames = [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map(
    (match) => new URL(match[1] ?? "").pathname,
  );
  const lastmods = page_lastmods(client_directory, pathnames);
  writeFileSync(
    path,
    setLastmods(xml, (pathname) => lastmods.get(pathname)),
  );
  console.log(`sitemap normalized: ${kept} urls kept, ${dropped} dropped`);
}
