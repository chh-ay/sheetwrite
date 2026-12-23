import { describe, expect, it } from "bun:test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

import { SITE_URL } from "../docs/src/lib/seo.js";
import { rowText } from "./docs-api-types.js";
import {
  documentationLinkRoutes,
  functionFields,
  movedPageIssues,
  parseableDeclaration,
  prepareDeclarationShapes,
  renderEntryPage,
  renderSymbolPage,
  undocumentedApi,
} from "./docs-api.js";
import {
  parseFences,
  signatureExcerptIssues,
  trackerReferenceIssues,
  unhighlightedFenceIssues,
  unresolvedSiteLinks,
} from "./docs-content-checks.js";
import {
  landingBenchPayload,
  landingDownloads,
  PERFORMANCE_PAGES,
  runCompletionSummary,
  splitPerformancePages,
} from "./docs-performance.js";
import { adapterContractIssues } from "./docs.js";
import { headingAnchors } from "./markdown-anchors.js";
import { extractFigureAssets, perfFigure } from "./perf-figures.js";
import type { ApiEntryPoint, ApiExport, ApiPackage, PublicApiManifest } from "./public-api.js";
import { PUBLISHABLE_PACKAGE_ORDER } from "./workspace-tooling.js";

function api_export(
  name: string,
  kind: string,
  signature: string,
  documentation = `${name} summary.`,
  member_docs: ApiExport["memberDocs"] = [],
): ApiExport {
  return {
    name,
    kind,
    signature,
    owners: ["src/index.ts"],
    source: "src/index.ts#L1",
    jsDocTags: [],
    documentation,
    memberDocs: member_docs,
  };
}

function entry_point(subpath: string, exports: ApiExport[]): ApiEntryPoint {
  return {
    subpath,
    target: "./dist/index.d.ts",
    source: "src/index.ts",
    kind: "typescript",
    classification: "supported",
    exports,
  };
}

function export_named(entry: ApiEntryPoint, name: string): ApiExport {
  const found = entry.exports.find((item) => item.name === name);
  if (found === undefined) throw new Error(`fixture has no export ${name}`);
  return found;
}

function section(page: string, pattern: RegExp): string {
  return pattern.exec(page)?.[0] ?? "";
}

const core_entry = entry_point(".", [
  api_export(
    "Grid",
    "interface",
    'interface Grid { applyTransaction(tx: unknown): unknown; rendererKind(): "canvas" | "worker"; parse(x: string): number; parse(x: number): number; }',
    "Imperative grid handle.",
    [
      {
        name: "applyTransaction",
        documentation: "Applies a committed transaction to the {@link Grid}. Bypasses history.",
      },
    ],
  ),
  api_export("CommitReason", "type", 'type CommitReason = "api" | "edit-enter";'),
  api_export(
    "ChangeEvent",
    "interface",
    "interface ChangeEvent { commitReason: CommitReason; }",
    "Committed transaction event.",
    [
      {
        name: "commitReason",
        documentation: "What produced this commit — see {@link CommitReason}.",
      },
    ],
  ),
]);
const core_package: ApiPackage = {
  name: "@sheetwrite/core",
  entryPoints: [core_entry],
};

describe("API reference pages", () => {
  it("links symbols and gives every member and overload row a unique anchor", async () => {
    const symbol_page = await renderSymbolPage(
      core_package,
      core_entry,
      export_named(core_entry, "Grid"),
    );
    expect(renderEntryPage(core_package, core_entry)).toContain('href="/docs/api/core/grid/"');

    const anchors = [...symbol_page.matchAll(/\sid="([^"]+)"/gu)].map((match) => match[1]);
    expect(new Set(anchors).size).toBe(anchors.length);
    expect(anchors).toEqual(expect.arrayContaining(["applytransaction", "rendererkind"]));
    const members = [
      ...symbol_page.matchAll(/<tr class="api-row api-member"[^>]* id="([^"]+)"/gu),
    ].map((match) => match[1]);
    expect(members.filter((id) => id?.startsWith("grid-parse"))).toHaveLength(2);
    expect(members).toContain("grid-parse");
    expect(symbol_page).toContain("Bypasses history.");
    expect(symbol_page).toContain('<a href="/docs/api/core/grid/"><code>Grid</code></a>');
    // An argument is a row inside its member's row.
    expect(symbol_page).toMatch(
      /<tr class="api-row"[^>]* id="grid-apply-transaction\.tx"[^>]* data-in="grid-apply-transaction" data-closed/,
    );
    // The headings that the table replaced: links to them still lead to it.
    expect(anchors).toEqual(expect.arrayContaining(["members", "methods"]));
    const change_event_page = await renderSymbolPage(
      core_package,
      core_entry,
      export_named(core_entry, "ChangeEvent"),
    );
    expect(change_event_page).toContain(
      '<a href="/docs/api/core/commit-reason/"><code>CommitReason</code></a>',
    );
  });

  it("renders examples and related links on symbols and member rows", async () => {
    const grid: ApiExport = {
      ...export_named(core_entry, "Grid"),
      documentation: [
        "Imperative grid handle.",
        "@example",
        "```tsx",
        "const view = <div />;",
        "```",
        "@see {@link CommitReason | Commit reasons}",
        "@see https://example.com/guide",
      ].join("\n"),
      memberDocs: [
        {
          name: "applyTransaction",
          documentation: [
            "Apply one transaction.",
            "@example",
            "```ts",
            "grid.applyTransaction({ patches: [] });",
            "```",
            "@see {@link Grid.rendererKind | Renderer}",
          ].join("\n"),
        },
      ],
    };
    const entry = entry_point(".", [grid, ...core_entry.exports.slice(1)]);
    const pkg = { ...core_package, entryPoints: [entry] };
    const routes = documentationLinkRoutes({
      formatVersion: 2,
      packages: [pkg],
    });

    const page = await renderSymbolPage(pkg, entry, grid, routes);
    expect(page).toContain("```tsx compile\nconst view = <div />;\n```");
    expect(page).toContain("[Commit reasons](/docs/api/core/commit-reason/)");
    expect(page).toContain("[https://example.com/guide](https://example.com/guide)");
    // Symbol sections sit under the page title (H2).
    expect(page.slice(0, page.indexOf("## Members"))).not.toMatch(/^### /m);
    // What the symbol holds comes before how it is used.
    expect(page.indexOf("## Members")).toBeLessThan(page.indexOf("\n## Examples\n"));
    const member = section(
      page,
      /<tr class="api-row-rest" data-in="grid-apply-transaction"[\s\S]*?<\/tr>/,
    );
    // Its own paragraph, or Markdown would show the fence as text.
    expect(member).toMatch(
      /\n\n```ts compile\ngrid\.applyTransaction\(\{ patches: \[\] \}\);\n```\n\n/,
    );
    expect(member).toContain("[Renderer](/docs/api/core/grid/#grid-renderer-kind)");
    expect(page).not.toMatch(/@(?:example|see)\b/);
  });

  it("lists members, parameters and return values the reference shows without a description", async () => {
    const shape = api_export(
      "CountShape",
      "interface",
      "interface CountShape {\n  documented: number;\n  bare: string;\n  call(x: number): void;\n  call(x: string): void;\n}",
      "CountShape summary.",
      [{ name: "documented", documentation: "Has docs." }],
    );
    const make = api_export(
      "makeThing",
      "function",
      "(shape: CountShape, size: number, label?: string): number",
      "Makes a thing.\n@param size - How big.",
    );
    const run = api_export("runThing", "function", "(): Promise<void>", "Runs a thing.");
    const entry = entry_point(".", [shape, make, run]);
    // A re-export from a second entry point counts once.
    const adapter = entry_point("./adapter", [make]);
    const manifest: PublicApiManifest = {
      formatVersion: 2,
      packages: [{ name: "@sheetwrite/core", entryPoints: [entry, adapter] }],
    };
    await prepareDeclarationShapes([shape, make, run].map((item) => parseableDeclaration(item)));
    expect(undocumentedApi(manifest)).toEqual([
      // `call` once for both overloads; `shape` has a documented type, but
      // `makeThing` tags `size`, so the hover panel would leave `shape` out;
      // `runThing` returns nothing to describe.
      {
        packageName: "@sheetwrite/core",
        members: ["CountShape.bare", "CountShape.call"],
        parameters: ["makeThing(label)", "makeThing(shape)"],
        returns: ["makeThing"],
      },
    ]);
    const run_page = await renderSymbolPage(manifest.packages[0]!, entry, run);
    expect(run_page).not.toContain("## Returns");
  });

  it("shows @throws on function pages, and arguments, returns and throws inside a member's row", async () => {
    const resolve = api_export(
      "resolveLimits",
      "function",
      "(overrides?: object): object",
      "Merge limits.\n@param overrides Limits to change.\n@returns A frozen copy.\n@throws SheetwriteError with code `invalid-limits` when a value is negative.",
    );
    const backend = api_export(
      "Backend",
      "interface",
      "interface Backend {\n  write(workbook: object): Promise<Uint8Array>;\n}",
      "A backend.",
      [
        {
          name: "write",
          documentation:
            "Write a workbook.\n@param workbook The workbook.\n@returns The file's bytes.\n@throws `TypeError` when it is closed.",
        },
      ],
    );
    const entry = entry_point(".", [resolve, backend]);
    const pkg: ApiPackage = { name: "@sheetwrite/core", entryPoints: [entry] };
    const page = await renderSymbolPage(pkg, entry, resolve);
    expect(section(page, /## Throws[\s\S]*?<\/ul>/)).toContain(
      "SheetwriteError with code <code>invalid-limits</code> when a value is negative.",
    );
    expect(section(page, /## Returns[\s\S]*?## Throws/)).not.toContain("SheetwriteError");
    const table = section(
      await renderSymbolPage(pkg, entry, backend),
      /<table aria-label="Backend"[\s\S]*?<\/table>/,
    );
    expect(table).toContain('<td class="api-row__about">Write a workbook.</td>');
    const argument = section(
      table,
      /<tr class="api-row"[^>]* id="backend-write\.workbook"[\s\S]*?<\/tr>/,
    );
    expect(argument).toContain('<td class="api-row__about">The workbook.</td>');
    expect(table).toContain("<dt>Returns</dt><dd>The file's bytes.</dd>");
    expect(table).toContain("<dt>Throws</dt><dd><code>TypeError</code> when it is closed.</dd>");
    expect(table).not.toContain("@param");
  });

  /** More than a closed row holds. */
  const LONG_TEXT = `It ${"never ".repeat(40)}leaves the page.`;

  it("a row says its default, shows short names in full and opens the fields of the type it names", async () => {
    const limits = api_export(
      "Limits",
      "interface",
      "interface Limits { most?: number; }",
      "Limits summary.",
      [{ name: "most", documentation: "At most this many edits.\n@default `10,000`" }],
    );
    const mode = api_export("Mode", "type", 'type Mode = "open" | "shut";');
    const options = api_export(
      "Options",
      "interface",
      "interface Options { host: HTMLElement; mode?: Mode; limits?: Partial<Limits>; }",
      "Options summary.",
      [
        {
          name: "mode",
          documentation: `What a click does. ${LONG_TEXT}\n@default off`,
        },
      ],
    );
    const entry = entry_point(".", [limits, mode, options]);
    const pkg: ApiPackage = { name: "@sheetwrite/core", entryPoints: [entry] };
    await prepareDeclarationShapes(
      [limits, mode, options].map((item) => parseableDeclaration(item)),
    );
    const page = await renderSymbolPage(pkg, entry, options);
    const row = (id: string): string =>
      section(page, new RegExp(`<tr class="api-row[^>]* id="${id}"[\\s\\S]*?</tr>`));

    expect(row("options-host")).toContain('<span class="tok-say">required</span>');
    // The browser's own type has nothing to open.
    expect(row("options-host")).not.toContain("data-opens");
    expect(row("options-mode")).toContain("open");
    expect(row("options-mode")).not.toContain("Mode</a>");
    expect(row("options-mode")).toContain('<span class="tok-say">off</span>');
    expect(row("options-mode")).toContain('<td class="api-row__about">What a click does.</td>');
    expect(page).toContain(`<p>${LONG_TEXT}</p>`);
    expect(row("options-limits")).toContain('href="/docs/api/core/limits/"');
    expect(row("options-limits\\.most")).toContain('<code class="tok-number">10,000</code>');
  });

  it("a field and a field inside another never share an id", async () => {
    const delta = api_export(
      "Delta",
      "interface",
      "interface Delta { transaction: { id: string }; transactionId: string; }",
      "Delta summary.",
    );
    const entry = entry_point(".", [delta]);
    await prepareDeclarationShapes([parseableDeclaration(delta)]);
    const page = await renderSymbolPage(
      { name: "@sheetwrite/core", entryPoints: [entry] },
      entry,
      delta,
    );
    const ids = [...page.matchAll(/\sid="([^"]+)"/gu)].map((match) => match[1]);
    expect(ids.filter((id) => /transaction/.test(id ?? "")).toSorted()).toEqual([
      "delta-transaction",
      "delta-transaction-id",
      "delta-transaction.id",
    ]);
    // `transactionId` keeps the address it had.
    expect(page).toMatch(/id="delta-transaction-id"[^>]* data-member="transactionId"/);
  });

  it("a row's first sentence never ends inside code", () => {
    expect(rowText("Text `k` is `ends[k - 4] ?? (k + 1)`. Read it once.\n@default `0`")).toEqual({
      about: "Text `k` is `ends[k - 4] ?? (k + 1)`.",
      more: "Read it once.",
      standard: "`0`",
    });
  });

  it.each([
    ["Case-sensitive match (default false).", "`false`", "Case-sensitive match."],
    ["Extra rows on each edge. Defaults to 6; use 0 for none.", "`6`", "Extra rows on each edge."],
    [
      "The cell of its corner; default: the active cell.",
      "the active cell",
      "The cell of its corner.",
    ],
    [
      "Distance from the left edge, in CSS pixels; default 0.",
      "`0`",
      "Distance from the left edge, in CSS pixels.",
    ],
    ["A checkbox column (off by default), with a box.", "off", "A checkbox column, with a box."],
    [
      'Across each row (`"rows"`, the default).',
      '`"rows"`',
      'Across each row (`"rows"`, the default).',
    ],
    ["Opens a target. `open` (default) opens a tab.", "`open`", "Opens a target."],
    [
      "Restrict to a sheet (defaults to the active sheet).",
      "the active sheet",
      "Restrict to a sheet.",
    ],
  ])("a default that the comment names goes into its column: %s", (comment, standard, about) => {
    const text = rowText(comment);
    expect(text.standard).toBe(standard);
    expect(text.about).toBe(about);
  });

  it("a union of named objects is a table of its cases, each with its comment and what it takes", async () => {
    const change = api_export(
      "Change",
      "type",
      'type Change = { op: "add"; at: number; count?: number } | { op: "clear" };',
      "A change.",
      [{ name: '"add"', documentation: "Insert rows." }],
    );
    const entry = entry_point(".", [change]);
    const pkg: ApiPackage = { name: "@sheetwrite/core", entryPoints: [entry] };
    const page = await renderSymbolPage(pkg, entry, change);
    const add = section(
      page,
      /<tr class="api-row api-row--case[^>]* id="change-add"[\s\S]*?<\/tr>/,
    );
    expect(add).toContain(">at</span>");
    expect(add).toContain(">[count]</span>");
    expect(add).toContain('<td class="api-row__about">Insert rows.</td>');
    expect(
      section(page, /<tr class="api-row"[^>]* id="change-add\.count"[\s\S]*?<\/tr>/),
    ).toContain("Can be left out.");
    // A case that takes nothing has nothing to open.
    expect(section(page, /<tr class="api-row[^>]* id="change-clear"[^>]*>/)).not.toContain(
      "data-opens",
    );
  });

  it("leaves wasm-bindgen glue off the count: InitOutput's members, and free() on generated classes", async () => {
    const output = api_export(
      "InitOutput",
      "interface",
      "interface InitOutput {\n  readonly memory: WebAssembly.Memory;\n  readonly cellstore_new: () => number;\n}",
    );
    const generated = {
      ...api_export("CellOut", "class", "class CellOut {\n  free(): void;\n}"),
      source: "pkg/sheetwrite_wasm.d.ts#L7",
    };
    const entry = entry_point(".", [output, generated]);
    const pkg: ApiPackage = { name: "@sheetwrite/wasm", entryPoints: [entry] };
    const page = await renderSymbolPage(pkg, entry, output);
    expect(page).not.toContain("## Members");
    // The declaration still shows the whole type.
    expect(page).toContain("cellstore_new");
    const generated_page = await renderSymbolPage(pkg, entry, generated);
    expect(generated_page).toContain("Releases the object's WASM memory");
    // wasm-bindgen writes the source file at build time; the repository has no copy.
    expect(generated_page).toContain(
      "<div><dt>Source</dt><dd><code>packages/wasm/pkg/sheetwrite_wasm.d.ts#L7</code> (generated at build time)</dd></div>",
    );
    expect(generated_page).not.toContain("blob/develop/packages/wasm/pkg/");
    expect(undocumentedApi({ formatVersion: 2, packages: [pkg] })).toEqual([
      {
        packageName: "@sheetwrite/wasm",
        members: [],
        parameters: [],
        returns: [],
      },
    ]);
  });

  it("reads parameters and the return type from a recorded signature", () => {
    expect(
      functionFields(
        "<T>(map: Map<string, T>, pick?: (value: T, key: string) => boolean, ...rest: T[]): Promise<T[]>",
        "pickAll",
      ),
    ).toEqual({
      parameters: [
        { name: "map", type: "Map<string, T>", optional: false },
        {
          name: "pick",
          type: "(value: T, key: string) => boolean",
          optional: true,
        },
        { name: "...rest", type: "T[]", optional: false },
      ],
      returns: "Promise<T[]>",
    });
  });

  it("links Source to a file in the repository, never to build output", async () => {
    const chart_anchor: ApiExport = {
      ...api_export("ChartAnchor", "interface", "interface ChartAnchor { row: number; }"),
      // A re-export resolves to the declaration file of the package it comes from.
      source: "../core/dist/types/chart.d.ts#L7",
    };
    const charts_entry = entry_point(".", [chart_anchor]);
    const charts_page = await renderSymbolPage(
      { name: "@sheetwrite/charts", entryPoints: [charts_entry] },
      charts_entry,
      chart_anchor,
    );
    // The link names the line that declares the symbol in the repository source.
    const chart_source = await readFile(
      resolve(import.meta.dir, "../packages/core/src/types/chart.ts"),
      "utf8",
    );
    const line =
      chart_source
        .split("\n")
        .findIndex((text) => text.startsWith("export interface ChartAnchor")) + 1;
    expect(line).toBeGreaterThan(0);
    expect(charts_page).toContain(
      `<a href="https://github.com/chh-ay/sheetwrite/blob/develop/packages/core/src/types/chart.ts#L${line}"><code>packages/core/src/types/chart.ts#L${line}</code></a>`,
    );
  });
});

describe("documentation content", () => {
  it("reads fences the way the site's Markdown parser does", () => {
    const content = [
      "````md compile",
      "```ts",
      "inner",
      "```",
      "````",
      "",
      "~~~ts compile",
      "const value: number = 'text';",
      "~~~",
      "",
      "Inline ```code``` is not a fence.",
    ].join("\n");

    expect(parseFences(content)).toEqual([
      { language: "md", meta: "compile", code: "```ts\ninner\n```", line: 1 },
      {
        language: "ts",
        meta: "compile",
        code: "const value: number = 'text';",
        line: 7,
      },
    ]);
    expect([...headingAnchors("## Example\n\n## Example\n\n## Example\n")]).toEqual([
      "example",
      "example-1",
      "example-2",
    ]);
    expect([
      ...headingAnchors('<table><tr id="fn-sum"><td>SUM</td></tr><tr id="fn-abs"></tr></table>'),
    ]).toEqual(["fn-sum", "fn-abs"]);
    // An MDX step's or change's title is its heading.
    expect([
      ...headingAnchors(
        '<Step title="Run your type check">\n\n<Change title={"Links open by default"} area="api">',
      ),
    ]).toEqual(["run-your-type-check", "links-open-by-default"]);
  });

  it("keeps published package README links valid outside the monorepo", async () => {
    const root = resolve(import.meta.dir, "..");
    const allowed = [`${SITE_URL}/`, "https://github.com/chh-ay/sheetwrite/"];
    for (const name of PUBLISHABLE_PACKAGE_ORDER) {
      const directory = name.slice("@sheetwrite/".length);
      const readme = await readFile(resolve(root, "packages", directory, "README.md"), "utf8");
      for (const [, link] of readme.matchAll(/\[[^\]]+\]\(([^)]+)\)/g)) {
        // The link is in the compared value, so a failure names it.
        expect({
          link,
          allowed: allowed.some((prefix) => link?.startsWith(prefix)),
        }).toEqual({
          link,
          allowed: true,
        });
      }
    }
  });

  it("rejects moved pages, moved headings and site links that resolve nowhere", () => {
    const content_root = resolve(import.meta.dir, "../docs/src/content/docs");
    const documents = [
      {
        path: `${content_root}/features/grid/search.md`,
        content: "## Replace\n\nText.\n",
      },
      { path: `${content_root}/guides/kept.md`, content: "Kept.\n" },
    ];
    const moved = {
      "/docs/guides/old/": {
        to: "/docs/features/grid/search/",
        anchors: { replace: "/docs/features/grid/search/#replace" },
      },
    };
    expect(movedPageIssues(moved, documents)).toEqual([]);

    const kept_content = {
      "/docs/guides/kept/": {
        to: "/docs/features/grid/search/",
        anchors: { gone: "/docs/features/grid/search/#gone" },
      },
    };
    expect(movedPageIssues(kept_content, documents)).toEqual([
      "moved page still has content: /docs/guides/kept/",
      "moved page /docs/guides/kept/#gone forwards to a missing target: /docs/features/grid/search/#gone",
    ]);
    const headings = {
      "/docs/features/grid/search/": {
        replace: "/docs/guides/kept/",
        gone: "/docs/guides/kept/#missing",
      },
    };
    expect(movedPageIssues({}, documents, headings)).toEqual([
      "moved heading is still on its page: /docs/features/grid/search/#replace",
      "moved heading /docs/features/grid/search/#gone forwards to a missing target: /docs/guides/kept/#missing",
    ]);

    const links = [
      "/docs/guides/old/",
      "/docs/missing/",
      "/docs/features/grid/search/#nope",
      "/docs/features/grid/search/#replace",
    ].map((link) => ({ source: "README.md", link }));
    expect(unresolvedSiteLinks(links, documents, moved)).toEqual([
      "README.md links moved page /docs/guides/old/; link /docs/features/grid/search/ instead",
      "README.md links missing page /docs/missing/",
      "README.md links missing anchor /docs/features/grid/search/#nope",
    ]);
  });

  it("rejects pull request and issue references in docs pages", () => {
    const document = (name: string, content: string) => ({
      path: resolve(import.meta.dir, "../docs/src/content/docs", name),
      content,
    });
    const documents = [
      document(
        "a.md",
        [
          "Sorting changed ([#393](https://github.com/chh-ay/sheetwrite/pull/393)).",
          "PR #186 measured memory.",
          "See [the issues](https://github.com/chh-ay/sheetwrite/issues/12) and (#624).",
          "Default limits (decision recorded in #228).",
        ].join("\n"),
      ),
      document(
        "b.md",
        "Sorting changed. See [the guide](#sorting), [step 1](#10-steps), `#REF!`, color #123456 and &#91;1&#93;.",
      ),
    ];
    expect(trackerReferenceIssues(documents)).toEqual([
      "docs/src/content/docs/a.md:1 cites the tracker ([#393]); describe the change instead",
      "docs/src/content/docs/a.md:1 cites the tracker (github.com/chh-ay/sheetwrite/pull); describe the change instead",
      "docs/src/content/docs/a.md:2 cites the tracker (PR #186); describe the change instead",
      "docs/src/content/docs/a.md:3 cites the tracker (github.com/chh-ay/sheetwrite/issues); describe the change instead",
      "docs/src/content/docs/a.md:3 cites the tracker ((#624)); describe the change instead",
      "docs/src/content/docs/a.md:4 cites the tracker (#228); describe the change instead",
    ]);
  });

  it("rejects code fences that the site renders without highlighting", () => {
    const content = [
      "```ts compile",
      "const ok = 1;",
      "```",
      "",
      "```",
      "no language",
      "```",
      "",
      '```text partial="0.6 code"',
      'import "@sheetwrite/xlsx/register";',
      "```",
      "",
      "```rust",
      "fn main() {}",
      "```",
    ].join("\n");
    const path = resolve(import.meta.dir, "../docs/src/content/docs/a.md");

    expect(
      unhighlightedFenceIssues([{ path, content }]).map((issue) => issue.split(";")[0]),
    ).toEqual([
      "docs/src/content/docs/a.md:5 code fence with no language renders unhighlighted",
      "docs/src/content/docs/a.md:9 code fence with language text renders unhighlighted",
      "docs/src/content/docs/a.md:13 code fence with language rust renders unhighlighted",
    ]);
  });

  it("checks a signatures fence against every member of the exported interface", () => {
    const manifest: PublicApiManifest = {
      formatVersion: 2,
      packages: [
        {
          name: "@sheetwrite/core",
          entryPoints: [
            entry_point(".", [
              api_export(
                "Grid",
                "interface",
                "export interface Grid { sortBy( col: number, ascending?: boolean, ): ApplyTransactionResult; undo(): void; refresh(): void; }",
              ),
            ]),
          ],
        },
      ],
    };
    const content = [
      '```ts signatures="@sheetwrite/core#Grid"',
      "interface Grid {",
      "  // History",
      "  undo(): void;",
      "  sortBy(col: number, ascending?: boolean): void;",
      "}",
      "```",
    ].join("\n");
    const path = resolve(import.meta.dir, "../docs/src/content/docs/a.md");

    expect(signatureExcerptIssues([{ path, content }], manifest)).toEqual([
      "docs/src/content/docs/a.md:1 Grid has no member `sortBy(col: number, ascending?: boolean): void;`",
      "docs/src/content/docs/a.md:1 Grid excerpt misses `sortBy(col: number, ascending?: boolean): ApplyTransactionResult;`",
      "docs/src/content/docs/a.md:1 Grid excerpt misses `refresh(): void;`",
    ]);
  });
});

describe("landing benchmark data", () => {
  const bench_result = (
    engine: string,
    scenario_id: string,
    round: number,
    rows: number,
    median_ms: number,
    status = "success",
  ) => ({
    engine,
    scenarioId: scenario_id,
    round,
    rows,
    status,
    medianMs: median_ms,
    p95Ms: median_ms * 1.1,
    madMs: 0.01,
    memory: {
      beforeBytes: 1_000_000,
      afterBytes: 2_000_000,
      deltaBytes: 1_000_000,
    },
    validation: [],
  });
  const bench_evidence = (results: ReturnType<typeof bench_result>[], scenarios = ["a", "b"]) => ({
    protocolVersion: 1,
    metadata: {
      commit: "c".repeat(40),
      dirty: false,
      timestamp: "2026-07-17T00:00:00.000Z",
      bunVersion: "1",
      nodeVersion: "1",
      browserVersion: "149",
      os: "linux",
      arch: "x64",
      cpu: "test",
      engineVersions: { sheetwrite: "0.4.0", handsontable: "18.1.2" },
      rounds: 2,
      launchAttempts: [],
    },
    config: {
      engines: ["sheetwrite", "handsontable"],
      rows: [1_000, 1_000_000],
      scenarios,
    },
    results,
  });
  const payload_of = (evidence: ReturnType<typeof bench_evidence>) =>
    JSON.parse(landingBenchPayload({ evidence, source: "x" }));

  it("never double-counts failed runs in the completion summary", () => {
    const results = [
      ...Array.from({ length: 5 }, () => ({ status: "success" })),
      { status: "failed" },
      { status: "failed" },
    ];
    // results[] already contains the failures; adding failedKeys on top
    // published 1120/1140 for a 1120-cell matrix.
    expect(runCompletionSummary(results)).toEqual({
      successes: 5,
      total: 7,
      failures: 2,
    });
    expect(runCompletionSummary([])).toEqual({
      successes: 0,
      total: 0,
      failures: 0,
    });
  });

  it("omits partial-round pairs and never publishes non-finite landing values", () => {
    const results = [
      // scenario a at 1k: Handsontable completes only 1 of 2 rounds.
      bench_result("sheetwrite", "a", 1, 1_000, 1),
      bench_result("sheetwrite", "a", 2, 1_000, 1),
      bench_result("handsontable", "a", 1, 1_000, 10),
      bench_result("handsontable", "a", 2, 1_000, 10, "failed"),
      // scenario b at 1k: full-round pair with a 5x gap.
      bench_result("sheetwrite", "b", 1, 1_000, 1),
      bench_result("sheetwrite", "b", 2, 1_000, 1),
      bench_result("handsontable", "b", 1, 1_000, 5),
      bench_result("handsontable", "b", 2, 1_000, 5),
      // 1M: Sheetwrite full rounds, no Handsontable at all.
      bench_result("sheetwrite", "a", 1, 1_000_000, 2),
      bench_result("sheetwrite", "a", 2, 1_000_000, 2),
      bench_result("sheetwrite", "b", 1, 1_000_000, 2),
      bench_result("sheetwrite", "b", 2, 1_000_000, 2),
    ];
    const payload = payload_of(bench_evidence(results));
    // The 1M size has zero full-round pairs and must be omitted, not NaN.
    expect(payload.sizes).toEqual([
      expect.objectContaining({
        size: 1_000,
        comparedScenarios: 1,
        medianRatio: 5,
        handsontableIncomplete: 1,
      }),
    ]);
    expect(payload.heroStats).toMatchObject({
      millionRowScenarios: 2,
      millionRowMedianMs: 2,
    });

    // No comparable pairs downgrades to the placeholder: null must never reach the landing.
    const none = landingBenchPayload({
      evidence: bench_evidence(results.slice(0, 4)),
      source: "x",
    });
    expect(JSON.parse(none).available).toBe(false);
    expect(none).not.toContain("null");
  });

  it("publishes download sizes only when every part is known", () => {
    const first_load = (javascript: number, wasm: number, css: number) => ({
      "bundler.vite.coreInitial.javascript.brotliBytes": { actual: javascript },
      "bundler.vite.coreInitial.wasm.brotliBytes": { actual: wasm },
      "bundler.vite.coreInitial.css.brotliBytes": { actual: css },
    });
    const module = (name: string, brotli_bytes: number) => ({
      name,
      path: `pkg/${name}.wasm`,
      brotliBytes: brotli_bytes,
      budgetBytes: brotli_bytes,
    });
    const engine = {
      modules: [module("primary", 390), module("stats", 28), module("dates", 7)],
    };
    const downloads = landingDownloads({ metrics: first_load(130, 256, 2), engine });
    expect(downloads).toEqual({
      coreFirstLoadBrotliBytes: 388,
      primaryEngineBrotliBytes: 390,
      smallestFamilyBrotliBytes: 7,
      largestFamilyBrotliBytes: 28,
    });

    // A partial report would understate the download, so the landing shows none.
    const { "bundler.vite.coreInitial.css.brotliBytes": _css, ...no_css } = first_load(1, 1, 1);
    expect(landingDownloads({ metrics: no_css, engine })).toBeUndefined();
    expect(landingDownloads({ metrics: first_load(130, 256, 2) })).toBeUndefined();
    expect(
      landingDownloads({
        metrics: first_load(130, 256, 2),
        engine: { modules: engine.modules.slice(0, 1) },
      }),
    ).toBeUndefined();
    expect(landingDownloads({ metrics: first_load(130, Number.NaN, 2), engine })).toBeUndefined();

    // Sizes are published even when no benchmark capture is available.
    const missing = {
      available: false as const,
      reason: "x",
      source: "x",
      reproduction: "x",
    };
    expect(JSON.parse(landingBenchPayload(missing, downloads))).toEqual({
      available: false,
      reason: "x",
      downloads,
    });
  });
});

describe("performance pages", () => {
  const evidence = PERFORMANCE_PAGES.flatMap((page) => page.sections)
    .map((heading) => `## ${heading}\n\n${heading} body.\n`)
    .join("\n");
  const pages_of = (markdown: string) =>
    new Map(
      splitPerformancePages(markdown, {
        measured: "1.0.0",
        current: "1.0.0",
      }).map((page) => [page.route, page.content]),
    );

  it("splits sections onto their pages and rejects a section no page lists", () => {
    const pages = pages_of(evidence);
    expect(pages.get("performance/memory.md")).toContain("## Grid lifetime and trimMemory");
    expect(pages.get("performance/index.md")).toContain("](/docs/performance/memory/)");
    expect(() => pages_of(`${evidence}\n## New benchmark\n\nBody.\n`)).toThrow(
      "performance section has no page: New benchmark",
    );
  });

  it("lifts a one-section page's headings to sit right under its title", () => {
    const fenced = "```md\n### Not a heading\n<h4>Literal</h4>\n```\n";
    const pages = pages_of(
      evidence
        .replace(
          "Formula engine benchmark body.\n",
          `### Scale\n\n<h4>Card</h4>\n\n#### Detail\n\n${fenced}`,
        )
        .replace("Runtime resource ownership body.\n", "### Owners\n"),
    );

    const formula = pages.get("performance/formula-engine.md") ?? "";
    // A one-section page takes its heading from its title.
    expect(formula).not.toContain("## Formula engine benchmark");
    expect(formula).toMatch(/^## Scale$/m);
    expect(formula).toContain("<h3>Card</h3>");
    expect(formula).toMatch(/^### Detail$/m);
    expect(formula).toContain(fenced);
    // A page with several sections keeps their H2s, so nothing moves.
    expect(pages.get("performance/memory.md")).toMatch(/^### Owners$/m);
  });

  it("moves every figure out of its page into a static asset, leaving a placeholder", () => {
    const figure = perfFigure({
      id: "sort",
      title: "Median sort time",
      unit: "ms",
      scale: "log",
      rowHeader: "Rows",
      groups: [
        {
          label: "Linux",
          rows: [
            {
              label: "1k rows",
              bars: [{ label: "", role: "measured", stat: { value: 2 } }],
            },
          ],
        },
      ],
    });
    const page = `Intro.\n\n${figure}\n\nAfter.\n`;
    const { content, assets } = extractFigureAssets("data-engine", page);
    expect(content).toBe(
      'Intro.\n\n<PerfFigure name="data-engine--sort">\n</PerfFigure>\n\nAfter.\n',
    );
    expect(assets.map((asset) => asset.name)).toEqual(["data-engine--sort"]);
    expect(assets[0]?.html).toStartWith('<figure class="perf-bars"');
    expect(() => extractFigureAssets("data-engine", `${page}${figure}`)).toThrow(
      "two figures on performance/data-engine share the id sort",
    );
  });
});

describe("adapter documentation contract", () => {
  it("fails when GridOptions or the Vue emits drift from the contract", () => {
    const grid_options = api_export(
      "GridOptions",
      "interface",
      "interface GridOptions { uncoveredInput?: unknown; }",
      undefined,
      [{ name: "uncoveredInput", documentation: "Uncovered input." }],
    );
    const manifest: PublicApiManifest = {
      formatVersion: 2,
      packages: [
        {
          name: "@sheetwrite/core",
          entryPoints: [entry_point(".", [grid_options])],
        },
        { name: "@sheetwrite/vue", entryPoints: [entry_point(".", [])] },
      ],
    };

    expect(adapterContractIssues(manifest)).toEqual(
      expect.arrayContaining([
        "GridOptions member uncoveredInput is not covered by the adapter documentation contract",
        "@sheetwrite/vue does not export SheetwriteGridEmits",
      ]),
    );
  });
});

describe("API page paths", () => {
  /** The page route of each export of one `@sheetwrite/core/testing` entry. */
  const page_routes = (exports: ApiExport[]): Map<string, string> => {
    const entry = entry_point("./testing", exports);
    const routes = documentationLinkRoutes({
      formatVersion: 2,
      packages: [{ name: "@sheetwrite/core", entryPoints: [entry] }],
    });
    return new Map(exports.map((item) => [item.name, routes.get(item.name)?.[0]?.route ?? ""]));
  };

  it("gives two names that differ only in letter case their own pages, the type's with its kind", () => {
    const routes = page_routes([
      api_export("ShownSuggestion", "interface", "interface ShownSuggestion { text: string; }"),
      api_export("shownSuggestion", "function", "function shownSuggestion(): ShownSuggestion;"),
      api_export("GhostOnScreen", "interface", "interface GhostOnScreen { text: string; }"),
    ]);
    // The function keeps the address it had before the type was exported.
    expect(routes.get("shownSuggestion")).toBe("/docs/api/core-testing/shown-suggestion/");
    expect(routes.get("ShownSuggestion")).toBe(
      "/docs/api/core-testing/shown-suggestion-interface/",
    );
    expect(routes.get("GhostOnScreen")).toBe("/docs/api/core-testing/ghost-on-screen/");
  });

  it("fails when names still fold to one page after the kind", () => {
    expect(() =>
      page_routes([
        api_export("fooBar", "function", "function fooBar(): void;"),
        api_export("foo_bar", "function", "function foo_bar(): void;"),
        api_export("FOO_BAR", "function", "function FOO_BAR(): void;"),
      ]),
    ).toThrow(/fold to the same path "foo-bar-function"/);
  });
});
