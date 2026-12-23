import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

import * as Core from "@sheetwrite/core";
import * as Adapter from "@sheetwrite/core/adapter";
import * as Browser from "@sheetwrite/core/browser";
import * as BrowserHistory from "@sheetwrite/core/browser/history";
import * as Codec from "@sheetwrite/core/codec";
import * as Dashboards from "@sheetwrite/core/dashboards";
import * as EngineDownload from "@sheetwrite/core/engine-download";
import * as ExternalLinks from "@sheetwrite/core/external-links";
import * as Functions from "@sheetwrite/core/functions";
import * as History from "@sheetwrite/core/history";
import * as Pivots from "@sheetwrite/core/pivots";
import * as Shell from "@sheetwrite/core/shell";
import * as Sync from "@sheetwrite/core/sync";
import * as Testing from "@sheetwrite/core/testing";
import * as Vite from "@sheetwrite/core/vite";

// Node and Bun load core's bundled build (the `node` and `bun` export
// conditions); bundlers keep the per-module files. Every entry point must
// resolve into the bundled build, or a runtime would hold two copies of core.
const entries = {
  "@sheetwrite/core": Core,
  "@sheetwrite/core/adapter": Adapter,
  "@sheetwrite/core/browser": Browser,
  "@sheetwrite/core/browser/history": BrowserHistory,
  "@sheetwrite/core/codec": Codec,
  "@sheetwrite/core/dashboards": Dashboards,
  "@sheetwrite/core/engine-download": EngineDownload,
  "@sheetwrite/core/external-links": ExternalLinks,
  "@sheetwrite/core/functions": Functions,
  "@sheetwrite/core/history": History,
  "@sheetwrite/core/pivots": Pivots,
  "@sheetwrite/core/shell": Shell,
  "@sheetwrite/core/sync": Sync,
  "@sheetwrite/core/testing": Testing,
  "@sheetwrite/core/vite": Vite,
};
for (const name of Object.keys(entries)) {
  if (!/[/\\]dist[/\\]bundled[/\\]/.test(fileURLToPath(import.meta.resolve(name)))) {
    throw new Error(`${name} resolves to ${import.meta.resolve(name)}, not the bundled build`);
  }
}
// The packages built on core load the same copy.
for (const dependent of ["@sheetwrite/xlsx", "@sheetwrite/charts", "@sheetwrite/react"]) {
  const resolved = createRequire(import.meta.resolve(dependent)).resolve("@sheetwrite/core");
  if (resolved !== fileURLToPath(import.meta.resolve("@sheetwrite/core"))) {
    throw new Error(`${dependent} loads @sheetwrite/core from ${resolved}`);
  }
}
// Each module exists once, whichever entry points load it: subclasses from
// two entry points extend the same error class, and an export that two entry
// points share is the same value, so `instanceof` and module state agree.
for (const subclass of [Sync.SyncProtocolError, Browser.IndexedDbPendingCommitStorageError]) {
  if (!(subclass.prototype instanceof Core.SheetwriteError)) {
    throw new Error(`${subclass.name} extends a different copy of SheetwriteError`);
  }
}
const first_owner = new Map();
let shared = 0;
for (const [name, entry] of Object.entries(entries)) {
  for (const [key, value] of Object.entries(entry)) {
    // The bundle keeps every public name: a class or function is named as it is exported.
    if (typeof value === "function" && value.name !== key) {
      throw new Error(`${name} exports ${key} as a function named ${value.name}`);
    }
    const owner = first_owner.get(key);
    if (owner === undefined) {
      first_owner.set(key, { name, value });
      continue;
    }
    shared += 1;
    if (owner.value !== value) {
      throw new Error(`${owner.name} and ${name} export different copies of ${key}`);
    }
  }
}
if (shared === 0) throw new Error("No export is shared between @sheetwrite/core entry points");

// The published code stays readable: a stack frame names no renamed function
// and points at the published line that created the error.
let error;
try {
  new Core.SheetwriteStore({ activeSheet: "s1", sheets: [] });
} catch (caught) {
  error = caught;
}
if (!(error instanceof Core.SheetwriteError) || error.code !== "initialization-required") {
  throw new Error(`Expected an initialization-required SheetwriteError, got ${error}`);
}
const stack = String(error.stack);
if (/\$\d+\b/.test(stack)) throw new Error(`A stack frame shows a renamed function:\n${stack}`);
const frames = [
  ...stack.matchAll(
    /\((\S+?[/\\]core[/\\]dist[/\\]\S+?):(\d+):\d+\)|at (\S+?[/\\]core[/\\]dist[/\\]\S+?):(\d+):\d+/g,
  ),
];
const creates_error = frames.some((frame) => {
  const file = frame[1] ?? frame[3];
  const line = Number(frame[2] ?? frame[4]);
  const path = file.startsWith("file:") ? fileURLToPath(file) : file;
  return (readFileSync(path, "utf8").split("\n")[line - 1] ?? "").includes("new SheetwriteError(");
});
if (!creates_error) {
  throw new Error(`No @sheetwrite/core frame points at the line that creates the error:\n${stack}`);
}

process.stdout.write(
  `@sheetwrite/core entry points share ${shared} exports; stack frames point at published lines\n`,
);
