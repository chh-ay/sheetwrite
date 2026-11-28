/**
 * Fails the docs build when a prerendered page carries a render error, or
 * shows Markdown backticks as text in a caption or on an API reference page.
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
 *   bun scripts/docs-render-errors.ts <static root>
 */
import { readdirSync, readFileSync } from "node:fs";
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

function html_files(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return html_files(path);
    return entry.name.endsWith(".html") ? [path] : [];
  });
}

if (import.meta.main) {
  const root = resolve(process.argv[2] ?? "docs/dist/client");
  const issues = html_files(root).flatMap((file) => {
    const html = readFileSync(file, "utf8");
    const page = relative(root, file);
    return [
      ...renderErrors(html),
      ...captionBackticks(html).map((caption) => `caption shows backticks as text: ${caption}`),
      ...(page.startsWith("docs/api/") ? apiPageBackticks(html) : []).map(
        (text) => `API reference shows backticks as text: ${text}`,
      ),
    ].map((issue) => `${page}: ${issue}`);
  });
  if (issues.length > 0) {
    process.stderr.write(`${issues.join("\n")}\n`);
    throw new Error(`${issues.length} render errors or unrendered backticks in prerendered pages`);
  }
  process.stdout.write("No prerendered page carries a render error or unrendered backticks\n");
}
