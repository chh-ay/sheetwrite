---
title: Public API contract
description: Which Sheetwrite imports are public and stable, how a breaking change is recorded, and where the generated API pages come from.
menu: API contract
order: 10
icon: book
---

Sheetwrite treats each package `exports` map as the public boundary. Before any package publishes, the release check builds the packages, reads the emitted declarations with TypeScript, and rejects undocumented, ambiguous, or accidentally exposed symbols.

## Entry-point classifications

Every exported subpath has one explicit classification:

| Classification | Contract |
| --- | --- |
| `supported` | Public application API. The generated reference describes it. Before 1.0, a minor release can change it; see [Deprecations and removals](#deprecations-and-removals). |
| `internal` | Required runtime plumbing, such as the WASM loader. Published intentionally but not a general extension surface. |
| `test-only` | Helpers for your own tests that give the same result on every run; never production code. |
| `asset` | CSS, Worker, or WASM bytes rather than a TypeScript symbol surface. |

The `internal` entry points are the engine package (`@sheetwrite/wasm` and `@sheetwrite/wasm/history`) and `@sheetwrite/core/codec`, which is for Sheetwrite's own codecs; no compatibility promise.

The [generated API index](/docs/api/) lists every package entry point, its classification, and every compiler-visible export. Beside it, the repository keeps a reviewed list of export names and signature digests, which the release check compares with the build.

## What the manifest records

For every TypeScript export, the API manifest records:

- symbol name and declaration kind;
- normalized primary signature;
- owning declaration files and source location;
- source JSDoc and JSDoc tags;
- documented interface and class members.

Named re-exports preserve documentation from both the export statement and the declaration target. Framework-generated declarations are analyzed from the bytes that packages actually ship.

## Stability and changes

`bun run api:check` compares the built exports with the reviewed baseline in `scripts/public-api/`: one file per package entry point, such as `core/index.txt` for `@sheetwrite/core` and `core/history.txt` for `@sheetwrite/core/history`, listing every export by name with its kind and declaration. Each declaration has its own block, with each member, array element and union arm on its own line. An export the files do not list, a listed export that is gone, or an export whose kind or declaration changed fails the check until `bun run api:baseline` rewrites the files and the declaration diff is reviewed. Changes to different exports, or to different members of one declaration, edit different lines, so they merge without conflict. The check also catches duplicate declaration merges, missing documentation, and dependency types that leak into the public surface.

The API manifest describes type compatibility. Runtime behavior is covered by package tests, the framework component lifecycle tests, browser scenarios, checks of the published package files, and download-size budgets.

## Deprecations and removals

Sheetwrite is before 1.0. A minor release, such as 0.7.0, can remove or change a `supported` API without a deprecation period first.

Each removal and each change is listed in the release notes and in the upgrade guide for that release, with its replacement. For 0.7.0, see [Upgrade to 0.7.0](/docs/start/upgrade-to-0-7-0/).

Deprecation periods start at 1.0. From 1.0, a `supported` API is marked `@deprecated` before it is removed.

`internal` entry points, such as the WASM engine, can change in any minor release. The changelog lists each change. The table below lists the removals and changes of the engine bindings.

| Package | Removed or deprecated | Replacement | Release |
| --- | --- | --- | --- |
| `@sheetwrite/wasm` | Removed `CellStore.setBlock` | `CellStore.setBlockPacked` | 0.5.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Removed `CellStore.sortRows`, `styleIdAt`, `hydratePageNumbers`, `hydratePageStringsPacked`, `pinRange` | `sortRowsMulti` with one key; `getCell(...).style`; `setSparseBlock` inside `beginPageLoad`/`commitSources`; no replacement for `pinRange` | 0.6.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Removed `CellStore.canDirtyCell`, `dirtyRevision`, `markCellCleanRevision`, `spillOwnerCoordinates`, `isSheetAlive` | None (no caller) | 0.6.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Removed `SourceSnapshot.byteLength` | None (no caller); `RangeSnapshot.byteLength` is unchanged | 0.6.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Changed the `texts: string[]` argument of `CellStore.setSparseBlock` | `setSparseCells(store, sheet, cells)` from 0.7.2, with one string per entry; the raw method takes `textBuf` and `textOffsets`, the UTF-8 bytes of the string entries, as `setBlockPacked` takes them | 0.7.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Removed `PivotFields.names()` and `types()` | `takeNames()` and `takeTypes()` | 0.7.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Removed `CellStore.setColumnNumbers`, `setColumnStrings`, `setColumnStringsPacked` | `setColumnBlockCells`, `setBlockCells` or `setSparseCells` from 0.7.2; the raw `setColumnBlockPacked`, `setBlockPacked` or `setSparseBlock` | 0.7.0 |
| `@sheetwrite/wasm` (history kernel) | Removed `DiffKernel.clearPage` and `pageLength` | Consume the returned page arrays; read the length of a page array | 0.7.0 |
| `@sheetwrite/wasm`, `@sheetwrite/formulas` | Removed `formulaToXlsx` and `formulaFromXlsx`; changed `convertXlsxFormulas` to take joined sources | `formulasToXlsx` and `formulasFromXlsx` from 0.7.2, with a list of one formula; see [Direct engine calls](/docs/start/upgrade-to-0-7-0/#direct-engine-calls) | 0.7.0 |
| `@sheetwrite/formulas` | Removed the package | `@sheetwrite/wasm`, which computes every function and loads its families on demand; see [Upgrade to 0.8.0](/docs/start/upgrade-to-0-8-0/#remove-the-formulas-package) | 0.8.0 |
| `@sheetwrite/wasm` | Removed `referenceOffsets` and `referenceTargets` from cell blocks, and the two last arguments of `CellStore.setSparseBlock`, `setBlockPacked` and `setColumnBlockPacked` | A formula such as `=Data!A1` in `formulaOffsets` and `formulaSources` | 0.9.0 |
| `@sheetwrite/wasm` | Removed `CellStore.referenceTarget`, `referencesTargeting` and `captureReferences`, and `referenceOffsets()` and `referenceTargets()` of `SourceSnapshot` and `RangeSnapshot` | `CellStore.formulaSource` and `captureSources`; `formulaOffsets()` and `formulaSources()` | 0.9.0 |
| `@sheetwrite/wasm` | Changed `RangeSnapshot.exportMemoryState` to take no argument, and the records of `CellStore.persistedCellData` to seven fields before the formula text | Call it without the sheet; read records without the source kind | 0.9.0 |
| `@sheetwrite/wasm` | Removed `CellStore.setStorageLimits` and `isLocalPaged` | None: the engine chooses how it stores a sheet, and `storedCells()` counts the filled cells | 0.9.0 |
