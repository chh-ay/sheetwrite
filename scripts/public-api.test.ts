import { afterEach, describe, expect, it } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  baselineFromManifest,
  checkPublicApiBaseline,
  readPublicApiBaseline,
  writePublicApiBaseline,
} from "./public-api-baseline.js";
import { analyzePublicApi } from "./public-api.js";

const roots: string[] = [];

const canonical_declarations = `
/** Canonical document operation. */
export type DocumentOp = { op: "set" };
/** Cancellable host datasource contract. */
export interface DataSource { getRows(request: unknown): Promise<unknown>; }
/** Committed grid change payload. */
export interface ChangeEvent {
  /** Committed transaction body. */
  transaction: { patches: DocumentOp[] };
}
/** Low-level transaction store. */
export interface Store {
  /** Applies one transaction. */
  applyTransaction(tx: { patches: DocumentOp[] }): void;
}
/** Optional table export backend. */
export interface XlsxTableExportBackend { toXlsxTable(): Promise<Uint8Array>; }
/** Optional table import backend. */
export interface XlsxTableImportBackend { fromXlsxTable(): Promise<unknown>; }
/** Optional workbook backend. */
export interface XlsxWorkbookBackend { toXlsxWorkbook(): Promise<Uint8Array>; }
/** Exports a table through the registered backend. */
export declare function toXlsxTable(): Promise<Uint8Array>;
/** Imports a table through the registered backend. */
export declare function fromXlsxTable(): Promise<unknown>;
/** Optional package installed by initSheetwrite. */
export interface SheetwriteAddon { name: string; setup(context: unknown): void; }
/** Loads the engine and installs add-ons. */
export declare function initSheetwrite(options?: { addons?: SheetwriteAddon[] }): Promise<void>;
/** Exports a workbook through the registered backend. */
export declare function toXlsxWorkbook(): Promise<Uint8Array>;
/** Imports a workbook through the registered backend. */
export declare function fromXlsxWorkbook(): Promise<unknown>;
/** Generic public fixture type. */
export interface Box<T extends string = string> { value: T; }
`;

async function fixture(
  index = canonical_declarations,
  extra_files?: Record<string, string>,
): Promise<string> {
  const root = await mkdtemp(join(tmpdir(), "sheetwrite-api-policy-"));
  roots.push(root);
  const package_root = join(root, "packages/core");
  await mkdir(package_root, { recursive: true });
  await writeFile(
    join(root, "package.json"),
    JSON.stringify({ private: true, workspaces: ["packages/*"] }),
  );
  await writeFile(
    join(package_root, "package.json"),
    JSON.stringify({
      name: "@sheetwrite/core",
      types: "./index.d.ts",
      exports: { ".": { types: "./index.d.ts", default: "./index.js" } },
    }),
  );
  await writeFile(join(package_root, "index.d.ts"), index);
  for (const [name, content] of Object.entries(extra_files ?? {})) {
    const path = join(package_root, name);
    await mkdir(join(path, ".."), { recursive: true });
    await writeFile(path, content);
  }
  return root;
}

afterEach(async () => {
  await Promise.all(roots.splice(0).map((root) => rm(root, { force: true, recursive: true })));
});

describe("re-export documentation", () => {
  it("keeps interface kind, signature, and member docs through re-exports", async () => {
    const root = await fixture(
      `${canonical_declarations}\nexport * from "./generated.js";\n/** Instantiated module exports. */\nexport type { GeneratedOutput } from "./generated.js";\nexport type { ExternalService } from "framework";\n`,
      {
        "generated.d.ts":
          "export interface GeneratedOutput {\n  /** Shared linear memory. */\n  readonly memory: object;\n}\n",
        "node_modules/framework/package.json": JSON.stringify({
          name: "framework",
          types: "./index.d.ts",
        }),
        "node_modules/framework/index.d.ts": [
          "/** Upstream service.",
          " * @see https://example.com/upstream",
          " */",
          "export interface ExternalService {",
          "  /** Upstream property.",
          "   * @see https://example.com/property",
          "   */",
          "  value: string;",
          "}",
        ].join("\n"),
      },
    );
    const { manifest } = await analyzePublicApi(root);
    const entry = manifest.packages[0]?.entryPoints[0];
    const generated = entry?.exports.find((candidate) => candidate.name === "GeneratedOutput");
    expect(generated?.kind).toBe("interface");
    expect(generated?.documentation).toBe("Instantiated module exports.");
    expect(generated?.signature).toContain("readonly memory: object;");
    expect(generated?.memberDocs).toEqual([
      { name: "memory", documentation: "Shared linear memory." },
    ]);
    const external = entry?.exports.find((candidate) => candidate.name === "ExternalService");
    expect(external?.documentation).toBe("Upstream service.");
    expect(external?.memberDocs).toEqual([{ name: "value", documentation: "Upstream property." }]);
  });

  it("preserves example and see tags for symbols and their members", async () => {
    const tagged = [
      "/** A documented service.",
      " * @example",
      " * ```ts",
      " * const service = new Service();",
      " * ```",
      " * @see {@link DataSource | Load data}",
      " * @see DataSource",
      " */",
      "export declare class Service {",
      "  /** Make a service for `name`. */",
      "  constructor(name: string);",
      "  /** Run the service.",
      "   * @example",
      "   * ```ts",
      "   * service.run();",
      "   * ```",
      "   * @see https://example.com/run",
      "   */",
      "  run(): void;",
      "  /** Stop the service. */",
      "  [Symbol.dispose](): void;",
      "}",
    ].join("\n");
    const { manifest } = await analyzePublicApi(
      await fixture(`${canonical_declarations}\n${tagged}`),
    );
    const service = manifest.packages[0]?.entryPoints[0]?.exports.find(
      (candidate) => candidate.name === "Service",
    );
    expect(service?.documentation).toContain(
      "@example\n```ts\nconst service = new Service();\n```",
    );
    expect(service?.documentation).toContain("@see\n{@link DataSource | Load data}");
    expect(service?.documentation).toContain("@see\nDataSource");
    expect(service?.memberDocs).toContainEqual({
      name: "run",
      documentation:
        "Run the service.\n@example\n```ts\nservice.run();\n```\n@see\nhttps://example.com/run",
    });
    expect(service?.memberDocs).toContainEqual({
      name: "constructor",
      documentation: "Make a service for `name`.",
    });
    // A symbol-keyed member keeps the name its declaration writes.
    expect(service?.signature).toContain("[Symbol.dispose]: () => void");
    expect(service?.memberDocs).toContainEqual({
      name: "[Symbol.dispose]",
      documentation: "Stop the service.",
    });
  });

  it("keeps param, returns and throws tags, a thrown type as code or link, and drops empty ones", async () => {
    const tagged = [
      "/**",
      " * Mounts a widget.",
      " * @param {object} host - Element the widget mounts into.",
      " * @param size",
      " * @returns {number} The widget's id.",
      " * @throws {TypeError} when `host` is detached.",
      " * @throws {@link RangeError} when `size` is negative,",
      " *   or too large.",
      " * @throws SheetwriteError with code `aborted` when cancelled.",
      " */",
      "export declare function mount(host: object, size: number): number;",
      "/**",
      " * Reads nothing.",
      " * @returns {number}",
      " */",
      "export declare function nothing(): number;",
    ].join("\n");
    const { manifest } = await analyzePublicApi(
      await fixture(`${canonical_declarations}\n${tagged}`),
    );
    const exports = manifest.packages[0]?.entryPoints[0]?.exports ?? [];
    const documentation = (name: string) =>
      exports.find((candidate) => candidate.name === name)?.documentation;
    expect(documentation("mount")).toBe(
      "Mounts a widget.\n@param host - Element the widget mounts into.\n@returns The widget's id.\n@throws `TypeError` when `host` is detached.\n@throws {@link RangeError} when `size` is negative,\nor too large.\n@throws SheetwriteError with code `aborted` when cancelled.",
    );
    expect(documentation("nothing")).toBe("Reads nothing.");
  });
});

describe("public API policy", () => {
  it("rejects untyped error payloads, Error subclasses and ambiguous re-exports", async () => {
    const root = await fixture(
      `${canonical_declarations}
/** Untyped operational failure. */
export interface OperationalFailure { error: unknown; }
/** Non-canonical public exception. */
export class LegacyFailure extends RangeError {}
export * from "./left.js";
export * from "./right.js";`,
      {
        "left.d.ts": "export interface Duplicate { left: true }\n",
        "right.d.ts": "export interface Duplicate { right: true }\n",
      },
    );
    const { issues } = await analyzePublicApi(root);
    expect(issues).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ code: "unstable-error-contract", symbol: "OperationalFailure" }),
        expect.objectContaining({ code: "unstable-error-contract", symbol: "LegacyFailure" }),
        expect.objectContaining({ code: "duplicate-export" }),
      ]),
    );
  });

  it("writes one file per entry point with one block per export and reads them back", async () => {
    const root = await fixture();
    const { manifest } = await analyzePublicApi(root);
    const directory = join(root, "scripts/public-api");
    await mkdir(join(directory, "core"), { recursive: true });
    await writeFile(join(directory, "core/removed-entry.txt"), "type Gone\n  type Gone = 1;\n");
    const written = await writePublicApiBaseline(root, manifest);

    expect(await readPublicApiBaseline(root)).toEqual(written);
    const text = await readFile(join(directory, "core/index.txt"), "utf8");
    expect(text).toContain(
      [
        "",
        "interface DataSource",
        "  export interface DataSource {",
        "    getRows(request: unknown): Promise<unknown>;",
        "  }",
        "",
        "",
      ].join("\n"),
    );
  });

  it("rejects baseline files that are not in the written form", async () => {
    const root = await fixture();
    const directory = join(root, "scripts/public-api");
    const path = join(directory, "core/index.txt");
    await writePublicApiBaseline(root, (await analyzePublicApi(root)).manifest);
    const text = await readFile(path, "utf8");
    const [first = "", second = "", ...rest] = text.slice(0, -1).split("\n\n");

    for (const [written, error] of [
      [`${[second, first, ...rest].join("\n\n")}\n`, "sorted by name"],
      [text.slice(0, -1), "does not end with a newline"],
      [`${text}\n`, "indented declaration"],
      [text.replace("\n  ", "\n"), "indented declaration"],
    ] as const) {
      await writeFile(path, written);
      await expect(readPublicApiBaseline(root)).rejects.toThrow(error);
    }
    await writeFile(path, text);
    await writeFile(join(directory, "core/index.json"), "{}\n");
    await expect(readPublicApiBaseline(root)).rejects.toThrow("is not a .txt baseline file");
  });

  it("reports unlisted, removed and changed signatures but not documentation edits", async () => {
    const baseline = baselineFromManifest((await analyzePublicApi(await fixture())).manifest);
    const issues_after = async (from: string, to: string) =>
      checkPublicApiBaseline(
        (await analyzePublicApi(await fixture(canonical_declarations.replace(from, to)))).manifest,
        baseline,
      ).map((issue) => [issue.code, issue.symbol]);

    expect(await issues_after("interface DataSource", "interface DataProvider")).toEqual([
      ["unlisted-export", "DataProvider"],
      ["removed-export", "DataSource"],
    ]);
    for (const [from, to, symbol] of [
      ["getRows(request: unknown)", "getRows?(request: unknown)", "DataSource"],
      ['{ op: "set" };', '{ op: "set" } | { op: "clear" };', "DocumentOp"],
      ["Box<T extends string = string>", "Box<T extends string | number = string>", "Box"],
    ] as const) {
      expect(await issues_after(from, to)).toContainEqual(["changed-signature", symbol]);
    }
    expect(
      await issues_after(
        "/** Canonical document operation. */",
        "/** Changed document operation. */",
      ),
    ).toEqual([]);
  }, 20_000);
});
