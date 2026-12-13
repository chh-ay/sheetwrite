/**
 * Fails the docs build when a prerendered page carries a render error, holds
 * an icon that draws nothing, or shows Markdown backticks as text in a
 * caption or on an API reference page.
 *
 * A component that throws while the server renders a page does not stop the
 * build: Solid serializes the error into the page's hydration data
 * (`_$HY.r[…]=$R[…]=Object.assign(new Error("…"),…)`), the page ships without
 * the part that threw, and its hydration fails in the browser. A blueprint
 * figure whose box holds more text than the kit allows is one such error.
 *
 * Figure captions and diagram notes are strings, not Markdown: their
 * renderers turn the runs between backticks into inline code. A caption
 * whose renderer skips that shows the backticks and plain-text identifiers.
 * API reference pages are generated from doc comments; a comment the
 * generator misreads shows its backticks, or only an empty pair of them.
 *
 * An icon is a `<use>` of a symbol in the site's sprite file. A name the
 * sprite does not have, or an address the build did not write, draws an
 * empty box and reports nothing in the browser.
 *
 *   bun scripts/docs-render-errors.ts <static root>
 */
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";

/** An error object as Seroval writes it into a page's hydration script. */
const SERIALIZED_ERROR = /\$R\[\d+\]=Object\.assign\(new (\w*Error)\("((?:[^"\\]|\\.)*)"/g;

/** The render errors one page's HTML carries, as "Error: message". */
export function renderErrors(html: string): string[] {
  return [...html.matchAll(SERIALIZED_ERROR)].map(
    ([, name, message]) => `${name}: ${JSON.parse(`"${message ?? ""}"`) as string}`,
  );
}

/** A figure caption or a blueprint diagram's note, and what it holds. */
const CAPTION =
  /<figcaption\b[^>]*>([\s\S]*?)<\/figcaption>|<p\b[^>]*\bclass="sw-art-note"[^>]*>([\s\S]*?)<\/p>/g;
const INLINE_CODE = /<code\b[^>]*>[\s\S]*?<\/code>/g;
/** A tag, its quoted attribute values included: a code sample in an attribute may hold `>`. */
const TAG = /<(?:[^>"']|"[^"]*"|'[^']*')*>/g;

/** The text of each caption on a page that shows a backtick outside its inline code. */
export function captionBackticks(html: string): string[] {
  return [...html.matchAll(CAPTION)]
    .map(([, figcaption, note]) => (figcaption ?? note ?? "").replace(INLINE_CODE, "<code>"))
    .filter((caption) => caption.includes("`"))
    .map((caption) => caption.replace(TAG, "").trim());
}

/** Elements whose text is code or never shown: a backtick there is meant. */
const CODE_OR_HIDDEN = /<(pre|code|script|style|template)\b[^>]*>[\s\S]*?<\/\1>/g;
const MAIN = /<main\b[^>]*>([\s\S]*)<\/main>/;

/** Each run of an API reference page's main text that shows a backtick outside code. */
export function apiPageBackticks(html: string): string[] {
  return (MAIN.exec(html)?.[1] ?? "")
    .replace(CODE_OR_HIDDEN, "<code>")
    .split(TAG)
    .map((text) => text.trim())
    .filter((text) => text.includes("`"));
}

/** A `<use>` of an element in another file of the site, or of an element of the page itself. */
const USE_REFERENCE = /<use\b[^>]*\bhref="([^"#]*)#([^"]+)"/g;
const ELEMENT_ID = /\bid="([^"]+)"/g;

/** The ids a page or an SVG file gives its elements. */
export function elementIds(markup: string): Set<string> {
  return new Set([...markup.matchAll(ELEMENT_ID)].map(([, id]) => id ?? ""));
}

/**
 * Each icon on a page that would draw nothing: its `<use>` names a file the
 * site does not have, or an id the file (or, without a file, the page) does
 * not define. `ids_of` answers a site path with the ids its file defines,
 * and `undefined` when the site has no such file.
 */
export function brokenIconReferences(
  html: string,
  ids_of: (path: string) => ReadonlySet<string> | undefined,
): string[] {
  const own_ids = elementIds(html);
  const broken = new Set<string>();
  for (const [, path = "", id = ""] of html.matchAll(USE_REFERENCE)) {
    const ids = path === "" ? own_ids : ids_of(path);
    if (ids === undefined) broken.add(`${path} (no such file)`);
    else if (!ids.has(id)) broken.add(`${path}#${id}`);
  }
  return [...broken];
}

function html_files(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return html_files(path);
    return entry.name.endsWith(".html") ? [path] : [];
  });
}

if (import.meta.main) {
  const root = resolve(process.argv[2] ?? "docs/dist/client");
  const sprite_ids = new Map<string, ReadonlySet<string> | undefined>();
  const ids_of = (path: string): ReadonlySet<string> | undefined => {
    if (!sprite_ids.has(path)) {
      const file = join(root, path);
      sprite_ids.set(path, existsSync(file) ? elementIds(readFileSync(file, "utf8")) : undefined);
    }
    return sprite_ids.get(path);
  };
  const issues = html_files(root).flatMap((file) => {
    const html = readFileSync(file, "utf8");
    const page = relative(root, file);
    return [
      ...renderErrors(html),
      ...brokenIconReferences(html, ids_of).map((icon) => `icon draws nothing: ${icon}`),
      ...captionBackticks(html).map((caption) => `caption shows backticks as text: ${caption}`),
      ...(page.startsWith("docs/api/") ? apiPageBackticks(html) : []).map(
        (text) => `API reference shows backticks as text: ${text}`,
      ),
    ].map((issue) => `${page}: ${issue}`);
  });
  if (issues.length > 0) {
    process.stderr.write(`${issues.join("\n")}\n`);
    throw new Error(
      `${issues.length} render errors, empty icons or unrendered backticks in prerendered pages`,
    );
  }
  process.stdout.write(
    "No prerendered page carries a render error, an empty icon or unrendered backticks\n",
  );
}
