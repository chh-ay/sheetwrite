import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { relative, resolve } from "node:path";

import { ENGINE_FAMILIES_ROLE, engineFamilyAssets } from "../engine-families.mjs";
import { assertIconSheetEmitted } from "../icon-sheet.mjs";
import { attributeEntry, attributionProvenance } from "../module-attribution.mjs";

const repositoryRoot = resolve("../../..");
const nextRoot = resolve(".next");
const packageManifest = JSON.parse(await readFile("package.json", "utf8"));

async function walk(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  return (
    await Promise.all(
      entries.map((entry) =>
        entry.isDirectory()
          ? walk(resolve(directory, entry.name))
          : [resolve(directory, entry.name)],
      ),
    )
  ).flat();
}

const emitted = await walk(nextRoot);
const staticAssets = emitted.filter(
  (path) => path.includes("/.next/static/") && /\.(?:css|js|wasm)$/.test(path),
);
const allWasm = staticAssets.filter((path) => path.endsWith(".wasm"));
const families = await engineFamilyAssets("Next.js", allWasm, (path) => path);
const wasm = allWasm.filter((path) => !families.has(path));
if (wasm.length !== 1)
  throw new Error(`Expected one browser Next.js engine WASM asset, got ${wasm.length}`);
const selected = [...new Set(staticAssets)].sort();
function initialUrls(html) {
  return new Set(
    [...html.matchAll(/(?:src|href)="([^"]+\.(?:css|js|wasm)(?:\?[^"]*)?)"/g)].map((match) =>
      match[1].split("?")[0].replace(/^\/_next\//, ""),
    ),
  );
}

const lifecycleInitialUrls = initialUrls(await readFile(resolve("out/index.html"), "utf8"));
const attributionHtml = await readFile(resolve("out/attribution.html"), "utf8").catch(() =>
  readFile(resolve("out/attribution/index.html"), "utf8"),
);
const attributionInitialUrls = initialUrls(attributionHtml);
const assets = selected.map((path) => {
  const nextRelative = relative(nextRoot, path).replaceAll("\\", "/");
  const kind = path.endsWith(".js") ? "javascript" : path.endsWith(".css") ? "css" : "wasm";
  const roles = [];
  if (families.has(path)) roles.push(ENGINE_FAMILIES_ROLE);
  else if (kind === "wasm" || lifecycleInitialUrls.has(nextRelative)) roles.push("core-initial");
  if (attributionInitialUrls.has(nextRelative)) roles.push("core-attribution-initial");
  if (roles.length === 0) roles.push("next-async");
  return {
    path: relative(repositoryRoot, path).replaceAll("\\", "/"),
    kind,
    owner: roles.length === 1 ? roles[0] : `shared:${roles.join("+")}`,
    roles,
  };
});
if (!assets.some((asset) => asset.kind === "javascript" && asset.roles.includes("core-initial"))) {
  throw new Error("Next.js manifest identified no initial browser JavaScript");
}

// The Sort dialog is a chunk of its own, apart from the side panels and from
// every initial chunk, so it loads only when it opens. Minifiers keep the
// dialog text.
const SORT_DIALOG_MARKER = "My data has headers";
const PANEL_MARKER = "sheetwrite-panel-section";
const sortDialogChunks = [];
for (const path of selected.filter((file) => file.endsWith(".js"))) {
  const code = await readFile(path, "utf8");
  if (code.includes(SORT_DIALOG_MARKER)) sortDialogChunks.push({ path, code });
}
if (sortDialogChunks.length !== 1) {
  throw new Error(`Expected one lazy Next.js Sort dialog chunk, got ${sortDialogChunks.length}`);
}
const [sortDialogChunk] = sortDialogChunks;
const sortDialogUrl = relative(nextRoot, sortDialogChunk.path).replaceAll("\\", "/");
if (lifecycleInitialUrls.has(sortDialogUrl) || attributionInitialUrls.has(sortDialogUrl)) {
  throw new Error(`The Sort dialog is in the initial Next.js chunk ${sortDialogUrl}`);
}
if (sortDialogChunk.code.includes(PANEL_MARKER)) {
  throw new Error("The Sort dialog shares a Next.js chunk with the side panels");
}
// The Queries & Connections panel is a separate lazy chunk in the same way;
// its Add step focus key is a DOM name, so copy changes leave it alone.
const QUERY_PANEL_MARKER = "query-add-step";
const queryPanelChunks = [];
for (const path of selected.filter((file) => file.endsWith(".js"))) {
  if ((await readFile(path, "utf8")).includes(QUERY_PANEL_MARKER)) queryPanelChunks.push(path);
}
if (queryPanelChunks.length !== 1) {
  throw new Error(`Expected one lazy Next.js query panel chunk, got ${queryPanelChunks.length}`);
}
const queryPanelUrl = relative(nextRoot, queryPanelChunks[0]).replaceAll("\\", "/");
if (lifecycleInitialUrls.has(queryPanelUrl) || attributionInitialUrls.has(queryPanelUrl)) {
  throw new Error(`The query panel is in the initial Next.js chunk ${queryPanelUrl}`);
}

// app/charts installs the charts add-on with a static import. The chart drawing
// code, whose legend class survives minifiers, is one lazy chunk, not one of
// the charts page's initial chunks.
const CHART_DRAWING_MARKER = "sheetwrite-chart-legend";
const chartsInitialUrls = initialUrls(
  await readFile(resolve("out/charts.html"), "utf8").catch(() =>
    readFile(resolve("out/charts/index.html"), "utf8"),
  ),
);
const chartDrawingChunks = [];
for (const path of selected.filter((file) => file.endsWith(".js"))) {
  if ((await readFile(path, "utf8")).includes(CHART_DRAWING_MARKER)) chartDrawingChunks.push(path);
}
if (chartDrawingChunks.length !== 1) {
  throw new Error(
    `Expected one lazy Next.js chart drawing chunk, got ${chartDrawingChunks.length}`,
  );
}
const chartDrawingUrl = relative(nextRoot, chartDrawingChunks[0]).replaceAll("\\", "/");
if (chartsInitialUrls.has(chartDrawingUrl)) {
  throw new Error(
    `The chart drawing code is in the charts page's initial chunk ${chartDrawingUrl}`,
  );
}

await assertIconSheetEmitted({
  bundler: "Next.js",
  stylesheets: await Promise.all(
    selected
      .filter((path) => path.endsWith(".css"))
      .map(async (path) => ({ path, text: await readFile(path, "utf8") })),
  ),
  resolveUrl: (url, path) =>
    url.startsWith("/_next/")
      ? resolve(nextRoot, url.slice("/_next/".length))
      : resolve(path, "..", url),
  packagedSheet: resolve("node_modules/@sheetwrite/core/styles/icons.svg"),
});

const attributionAssetFiles = selected
  .map((path) => relative(nextRoot, path).replaceAll("\\", "/"))
  .filter((path) => path.endsWith(".js") && attributionInitialUrls.has(path));
// Next's legacy-browser polyfills load with `noModule` and ship no source map.
// Turbopack names the chunk by hash, so the script tag identifies it.
const polyfillUrls = new Set(
  [...attributionHtml.matchAll(/<script src="\/_next\/([^"]+\.js)"[^>]*\bnoModule\b/g)].map(
    (match) => match[1],
  ),
);
const attribution = [
  await attributeEntry({
    assetFiles: attributionAssetFiles,
    bundler: "next",
    eagerImports: ["@sheetwrite/core#createGrid", "@sheetwrite/core#initSheetwrite"],
    entry: "app/attribution/page.tsx",
    name: "core-first-paint",
    opaqueAssetFiles: attributionAssetFiles.filter((path) => polyfillUrls.has(path)),
    repositoryRoot,
    root: nextRoot,
  }),
];
const evidence = {
  schemaVersion: 2,
  bundler: "next",
  version: packageManifest.dependencies.next,
  assets,
  provenance: attributionProvenance({
    minifier: "next-swc",
    version: packageManifest.dependencies.next,
  }),
  attribution,
};
const evidencePath = resolve(repositoryRoot, "test-results/bundlers/next.json");
await mkdir(resolve(evidencePath, ".."), { recursive: true });
await writeFile(evidencePath, `${JSON.stringify(evidence, null, 2)}\n`);
console.log("Next.js size manifest:", relative(process.cwd(), evidencePath));
