// Serves the stories: `bun stories/serve.ts`, then open the address that it names.
const PORT = Number(process.env.SHEETWRITE_STORIES_PORT ?? 4290);
const packages = new URL("../../", import.meta.url).pathname;
const engineFiles = `${packages}wasm/`;
const styles = new URL("../src/grid.css", import.meta.url).pathname;
const story = new URL("first-look.html", import.meta.url).pathname;

/** With these, a page on localhost gets the finer clock. */
const ISOLATED = {
  "Cross-Origin-Opener-Policy": "same-origin",
  "Cross-Origin-Embedder-Policy": "require-corp",
  "Cache-Control": "no-store",
};

async function buildStory(): Promise<string> {
  const built = await Bun.build({
    entrypoints: [new URL("first-look.ts", import.meta.url).pathname],
    target: "browser",
    plugins: [
      {
        name: "the engine keeps its own files",
        setup: (build) => {
          build.onResolve({ filter: /^@sheetwrite\/wasm$/ }, () => ({
            path: "/engine/loader-browser.mjs",
            external: true,
          }));
        },
      },
    ],
  });
  const [page] = built.outputs;
  if (!page) throw new Error("The story wasn't built.");
  return page.text();
}

Bun.serve({
  port: PORT,
  async fetch({ url }) {
    const { pathname } = new URL(url);
    if (pathname === "/first-look.js") {
      const headers = { ...ISOLATED, "Content-Type": "text/javascript" };
      return new Response(await buildStory(), { headers });
    }

    const isEngineFile = pathname.startsWith("/engine/") && !pathname.includes("..");
    const path = isEngineFile
      ? engineFiles + pathname.slice("/engine/".length)
      : { "/": story, "/grid.css": styles }[pathname];
    const file = path === undefined ? null : Bun.file(path);
    if (!file || !(await file.exists())) return new Response("Not here", { status: 404 });
    return new Response(file, { headers: ISOLATED });
  },
});
console.log(`http://localhost:${PORT}/`);
