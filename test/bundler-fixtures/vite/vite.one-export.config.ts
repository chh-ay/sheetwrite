import { resolve } from "node:path";

import { defineConfig } from "vite";

// A page that imports one helper, built on its own so that no other page's
// chunks join its graph: it measures what core costs an app that uses little.
export default defineConfig({
  build: {
    outDir: "dist-one-export",
    manifest: true,
    minify: "esbuild",
    rollupOptions: { input: { oneExport: resolve(import.meta.dirname, "one-export.html") } },
  },
});
