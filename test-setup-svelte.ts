import { realpathSync } from "node:fs";

import { compile } from "svelte/compiler";

const typescript = new Bun.Transpiler({ loader: "ts", target: "browser" });
// Bun may cache the server entries before this preload's resolver runs, so
// compiled components import the client entries by path. Without the client
// `svelte` entry, untrack is a no-op; without the client
// `svelte/internal/init-operations` (Svelte 5.60+), DOM operations never
// initialize and mounting fails with `invalid_bundler_config`.
const svelteRoot = new URL(".", import.meta.resolve("svelte/package.json"));
const svelteClientEntries: Record<string, string> = {
  svelte: realpathSync(new URL("./src/index-client.js", svelteRoot).pathname),
  "svelte/internal/init-operations": realpathSync(
    new URL("./src/internal/init-operations.js", svelteRoot).pathname,
  ),
};
const clientEntryImport = /\b(from|import)\s*(["'])(svelte|svelte\/internal\/init-operations)\2/g;

Bun.plugin({
  name: "svelte-test-compiler",
  setup(build) {
    build.onResolve({ filter: /^svelte(\/internal\/init-operations)?$/ }, ({ path }) => ({
      path: svelteClientEntries[path] ?? path,
    }));
    build.onLoad({ filter: /\.svelte$/ }, async ({ path }) => {
      let source = await Bun.file(path).text();
      source = source.replace(
        // Quoted attribute values may hold `>`, as in `generics="Row extends Record<K, V>"`.
        /<script((?:"[^"]*"|'[^']*'|[^>"'])*?\blang=["']ts["'](?:"[^"]*"|'[^']*'|[^>"'])*)>([\s\S]*?)<\/script>/g,
        (_match, attributes: string, script: string) =>
          `<script${attributes.replace(/\s*lang=["']ts["']/, "")}>${typescript.transformSync(script)}</script>`,
      );
      const result = compile(source, {
        filename: path,
        generate: "client",
        dev: true,
        accessors: true,
      });
      return {
        contents: result.js.code.replace(
          clientEntryImport,
          (_match, keyword: string, _quote: string, specifier: string) =>
            `${keyword} ${JSON.stringify(svelteClientEntries[specifier] ?? specifier)}`,
        ),
        loader: "js",
      };
    });
  },
});
