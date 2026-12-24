/** Lets a page download the engine beside its JavaScript instead of after it. */
import { download_script } from "./engine-download-script.js";

/**
 * The text of a script that starts the engine's download as soon as the
 * browser reads it. Put it in a `<script>` in the HTML of each page that
 * starts with a sheet. The Vite plugin of `@sheetwrite/core/vite` does this
 * by itself.
 *
 * If the download fails, or is another version of the engine, Sheetwrite
 * downloads the engine as it does without the script.
 *
 * @example
 * ```tsx
 * import { engineDownloadScript } from "@sheetwrite/core/engine-download";
 *
 * const engine = new URL("@sheetwrite/wasm/engine.wasm", import.meta.url);
 *
 * export default function Page() {
 *   return <script dangerouslySetInnerHTML={{ __html: engineDownloadScript(engine) }} />;
 * }
 * ```
 * @param address - Where the app serves `@sheetwrite/wasm/engine.wasm`, as the
 *   bundler names it.
 * @returns JavaScript without `<`, safe inside a `<script>`.
 * @see /docs/start/first-load/
 */
export function engineDownloadScript(address: string | URL): string {
  return download_script(JSON.stringify(String(address)));
}
