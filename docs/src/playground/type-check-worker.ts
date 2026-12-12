/// <reference lib="webworker" />
/**
 * Type checks the playground's example with TypeScript itself, compiled to
 * WebAssembly (`@typescript/typescript-wasip1-wasm`), off the page's thread.
 * The playground starts this worker only after the reader turns type checking
 * on (playground/type-check.ts), so the 10 MB compiler never loads otherwise.
 * The example sees the published declarations of the packages it may import,
 * bundled into this worker.
 */
import tscUrl from "@typescript/typescript-wasip1-wasm/lib/tsc.wasm?url";
import { createFileSystemLayer, createFileSystemWithLib } from "typescript/fs";
import { API, type Program, type Snapshot } from "typescript/sync";
import { instantiateWasm, WasmTransport } from "typescript/wasm";

import type { TypeCheckReply, TypeCheckRequest, TypeDiagnostic } from "./type-check-protocol.js";

declare const self: DedicatedWorkerGlobalScope;

const ROOT = "/play";
const EXAMPLE = `${ROOT}/example.ts`;

/** Package files the example resolves, by path under `node_modules`. */
const PACKAGE_FILES: Readonly<Record<string, string>> = {
  ...mount(
    "@sheetwrite/core",
    import.meta.glob("../../../packages/core/dist/**/*.d.ts", {
      query: "?raw",
      import: "default",
      eager: true,
    }),
  ),
  ...mount(
    "@sheetwrite/core",
    import.meta.glob("../../../packages/core/package.json", {
      query: "?raw",
      import: "default",
      eager: true,
    }),
  ),
  ...mount(
    "@sheetwrite/charts",
    import.meta.glob("../../../packages/charts/dist/**/*.d.ts", {
      query: "?raw",
      import: "default",
      eager: true,
    }),
  ),
  ...mount(
    "@sheetwrite/charts",
    import.meta.glob("../../../packages/charts/package.json", {
      query: "?raw",
      import: "default",
      eager: true,
    }),
  ),
  ...mount(
    "@sheetwrite/wasm",
    import.meta.glob(
      [
        "../../../packages/wasm/*.d.ts",
        "../../../packages/wasm/pkg/sheetwrite_wasm.d.ts",
        "../../../packages/wasm/package.json",
      ],
      { query: "?raw", import: "default", eager: true },
    ),
  ),
};

/** The files of `glob` (keyed by path from here) under `node_modules/<name>/`. */
function mount(name: string, glob: Record<string, unknown>): Record<string, string> {
  const files: Record<string, string> = {};
  for (const [path, text] of Object.entries(glob)) {
    const inside = path.replace(/^(?:\.\.\/)+packages\/[^/]+\//, "");
    files[`${ROOT}/node_modules/${name}/${inside}`] = String(text);
  }
  return files;
}

/** Side-effect stylesheet imports (`import "…/styles.css"`) have no types. */
const AMBIENT = `${ROOT}/ambient.d.ts`;
const AMBIENT_TEXT = 'declare module "*.css" {}\n';

const COMPILER_OPTIONS = {
  strict: true,
  noEmit: true,
  skipLibCheck: true,
  target: 99, // ESNext: examples use top-level await
  module: 99, // ESNext
  moduleResolution: 100, // Bundler
  lib: ["lib.esnext.d.ts", "lib.dom.d.ts", "lib.dom.iterable.d.ts"],
};

function reply(message: TypeCheckReply): void {
  self.postMessage(message);
}

/** tsc.wasm's bytes, reporting progress; the total is known only for an unencoded response. */
async function download(): Promise<Uint8Array<ArrayBuffer>> {
  const response = await fetch(tscUrl);
  if (!response.ok || response.body === null) {
    throw new Error(`TypeScript failed to load (HTTP ${response.status})`);
  }
  const length = Number(response.headers.get("Content-Length"));
  const total = response.headers.has("Content-Encoding") || !(length > 0) ? undefined : length;
  const chunks: Uint8Array[] = [];
  let received = 0;
  for await (const chunk of response.body) {
    chunks.push(chunk);
    received += chunk.byteLength;
    reply({ type: "progress", receivedBytes: received, totalBytes: total });
  }
  const bytes = new Uint8Array(received);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return bytes;
}

interface Session {
  readonly api: API;
  snapshot: Snapshot;
  readonly program: Program["id"];
}

let session: Promise<Session> | undefined;

async function start(code: string): Promise<Session> {
  const module = await WebAssembly.compile(await download());
  const api = new API({
    transport: new WasmTransport({ instance: await instantiateWasm(module) }),
  });
  const snapshot = api.createSnapshot({
    fileSystem: createFileSystemWithLib([
      [EXAMPLE, code],
      [AMBIENT, AMBIENT_TEXT],
      ...Object.entries(PACKAGE_FILES),
    ]),
    createPrograms: [{ rootFiles: [EXAMPLE, AMBIENT], compilerOptions: COMPILER_OPTIONS }],
  });
  const program = snapshot.operation.createdPrograms[0];
  if (program === undefined) throw new Error("TypeScript made no program for the example");
  return { api, snapshot, program: program.id };
}

/** The example's type errors, one per line it reports, from 1. */
function diagnostics_of(program: Program): TypeDiagnostic[] {
  return [
    ...program.getSyntacticDiagnostics(EXAMPLE),
    ...program.getSemanticDiagnostics(EXAMPLE),
  ].map((diagnostic) => ({
    line: (diagnostic.startPosition?.line ?? 0) + 1,
    message: diagnostic.text,
  }));
}

async function check(code: string): Promise<TypeDiagnostic[]> {
  if (session === undefined) {
    session = start(code);
    const started = await session;
    const program = started.snapshot.getProgram(started.program);
    if (program === undefined) throw new Error("The example's program is gone");
    return diagnostics_of(program);
  }
  const current = await session;
  const next = current.snapshot.update({
    fileSystem: createFileSystemLayer([[EXAMPLE, code]]),
    ensurePrograms: [current.program],
  });
  current.snapshot.dispose();
  current.snapshot = next;
  const program = next.getProgram(current.program);
  if (program === undefined) throw new Error("The example's program is gone");
  return diagnostics_of(program);
}

self.addEventListener("message", (event: MessageEvent<TypeCheckRequest>) => {
  const { id, code } = event.data;
  check(code).then(
    (diagnostics) => reply({ type: "result", id, diagnostics }),
    (error: unknown) => {
      // A failed start is forgotten, so turning type checking on again retries it.
      session = undefined;
      reply({
        type: "failed",
        id,
        message: error instanceof Error ? error.message : String(error),
      });
    },
  );
});
