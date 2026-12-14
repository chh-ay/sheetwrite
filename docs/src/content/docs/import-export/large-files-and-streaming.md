---
title: Large files and streaming
description: Import large XLSX files from a File or Blob without reading them into one buffer, and stream exports in small chunks, within set limits.
---

```ts prelude="core" partial="requires an initialized grid and a host-owned WritableStream<Uint8Array> named destination" title="Stream a workbook to a destination"
import { toXlsxWorkbookStream, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

declare const destination: WritableStream<Uint8Array>;
const controller = new AbortController();
await toXlsxWorkbookStream(grid.exportSnapshot(), {
  signal: controller.signal,
  onWarning: (warning) => console.warn(warning.code, warning.message),
}).pipeTo(destination);
```

| Output | Result |
| --- | --- |
| Destination receives bytes | Bounded `Uint8Array` chunks, not one complete file buffer. |
| Destination slows down | Backpressure slows the export to match. |
| Reader cancels | Export stops reading the store. |
| `controller.abort(reason)` | The stream errors with `reason` at the next ZIP entry, worksheet or chunk of cells. |

The output contains the same XLSX parts as buffered export. ZIP entry order and container bytes can differ.

Export writes text cells as Excel does, through one shared string table that holds each distinct text once. The table is written after the worksheets, so a stream keeps it in memory until then: its size grows with the number of distinct texts, not with the number of text cells. It holds at most `maxSharedStrings` texts (the import limit, so the file opens again); other distinct texts are written in their cells.

[Try it live: resource-limit failures](/showcases/interoperability/#security). The lab demonstrates typed limits, not a whole-file memory guarantee.

<details>
<summary>Full setup</summary>

This browser example reads a selected `File` without calling `arrayBuffer()` on the whole compressed input. Its writable consumer counts bytes instead of collecting them:

```ts compile title="Seekable import and bounded output consumption"
import { fromXlsxWorkbookFile, toXlsxWorkbookStream, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

const input = document.querySelector<HTMLInputElement>('input[type="file"]');
const file = input?.files?.[0];
if (!file) throw new Error("Choose an XLSX file first");
const options = {
  onWarning: (warning: import("@sheetwrite/core").XlsxWorkbookWarning) =>
    console.warn(warning.code, warning.message),
};
const snapshot = await fromXlsxWorkbookFile(file, options);
let outputBytes = 0;
await toXlsxWorkbookStream(snapshot, options).pipeTo(new WritableStream<Uint8Array>({
  write(chunk) { outputBytes += chunk.byteLength; },
}));
console.log(outputBytes); // Total depends on the selected workbook.
```

Replace the counting consumer with your real writable destination to save bytes. Collecting chunks into a `Blob` or using `new Response(stream).arrayBuffer()` buffers the output again.

</details>

## Streaming functions

| Function | Input | Result |
| --- | --- | --- |
| `toCsvStream(sheet, store, options?)` | Visible table view | `ReadableStream<Uint8Array>`. |
| `toTsvStream(range, store, options?)` | A range in data order, ignoring view sorts and filters | `ReadableStream<Uint8Array>`. |
| `toXlsxTableStream(workbook, store, options?)` | Active-sheet table | `ReadableStream<Uint8Array>`. |
| `toXlsxWorkbookStream(snapshot, options?)` | Workbook snapshot | `ReadableStream<Uint8Array>`. |
| `fromXlsxWorkbookFile(file, options?)` | A `File` or `Blob`, read in parts | `Promise<WorkbookSnapshot>`. |

CSV/TSV remain core-only; XLSX needs the add-on: `initSheetwrite({ addons: [xlsxAddon()] })`. Existing string and `Uint8Array` APIs remain available.

Both XLSX imports, from bytes and from a Blob, keep the ZIP directory and read each worksheet a small decompressed chunk at a time. Neither builds a whole-worksheet string or XML tree. Snapshot cells are built as rows stream, with one cell representation rather than a second parsed record. The snapshot still holds **every imported cell**: streaming is not a lazy or constant-memory workbook store.

## Resource limits

Every XLSX table/workbook path shares `XlsxWorkbookOptions`:

| Option | Meaning |
| --- | --- |
| `maxCells` | Logical accepted cells; default `4_194_304`, four whole columns at Excel's 1,048,576-row limit. |
| `resourceLimits` | Override specific input, archive, XML, dimension, preservation and output budgets. |
| `signal` | Checked before the work and once per ZIP entry, worksheet and chunk of XML elements or cells, never once per cell. |
| `onWarning` | Report what the file loses, as structured warnings; one conversion reports at most 64 warnings. |
| `powerQuery` | Reader and writer for saved Power Query queries, such as `loadPowerQueryCodec()` from `@sheetwrite/queries`. Without it, query parts are kept unchanged without being read. |
| `compression` | Export only: `"deterministic"` (default) or `"native"`. See [XLSX export](/docs/import-export/xlsx-export/#options-and-limits). |

Defaults are exported as `DEFAULT_XLSX_RESOURCE_LIMITS`:

| Resource | Default |
| --- | --- |
| Input bytes | 32 MiB |
| Output bytes | 128 MiB |
| Archive entries | 1,024 |
| Per-entry uncompressed bytes | 256 MiB |
| Total uncompressed bytes | 512 MiB |
| Kept parts Sheetwrite does not read | 64 MiB compressed |
| Compression ratio | ×100 |
| Sheets | 256 |
| Rows per sheet | 1,048,576 |
| Columns per sheet | 16,384 |
| Merges | 100,000 |
| Shared strings | 1,000,000 |
| Style records | 65,536 |
| XML elements held at once (a worksheet's rows are released once read) | 2,000,000 |
| XML depth | 64 |
| XML attributes per element | 128 |
| XML text bytes | 16 MiB |

Hard resource bounds are checked before unsafe decompression or allocation. Exceeding one rejects with `XlsxResourceError`, which names the resource, limit and observed value. The [kept-part budget](/docs/import-export/kept-parts-and-round-trips/#drops-and-warnings) instead drops over-budget graphs with warnings. Do not raise limits merely to suppress failures; budget for the resulting snapshot as well as the codec. Measured under Bun on a Linux laptop, importing a worksheet of 1,048,576 numbers and loading it in a store takes about 7 seconds and peaks at 0.5 GB of memory; 4,194,304 numbers (1,048,576 rows by 4 columns) take 20 to 30 seconds and peak at 1.6 GB.

## Abort

An abort is not a failure. After `signal` fires, every import and export call rejects (and every stream errors) with `signal.reason` itself, not with a `SheetwriteError`. CSV and TSV parsing and export do the same with `DelimitedTextOptions.signal`, checked once per 1,024 records and once per store window. An aborted import keeps no partial snapshot, and an aborted export does not change the store. Compare the rejection with the reason to tell an abort from a failure:

```ts compile title="Tell an abort from a failure"
import { fromXlsxWorkbook, isSheetwriteError, initSheetwrite } from "@sheetwrite/core";
import { xlsxAddon } from "@sheetwrite/xlsx";

await initSheetwrite({ addons: [xlsxAddon()] });

declare const bytes: Uint8Array;
const controller = new AbortController();
try {
  await fromXlsxWorkbook(bytes, { signal: controller.signal });
} catch (error) {
  if (error === controller.signal.reason) console.info("Import cancelled");
  else if (isSheetwriteError(error)) console.error(error.code, error.message);
  else throw error;
}
```

An XLSX error message keeps at most 8 KiB of text from the file, so a hostile part name or attribute cannot make a large error.

## Memory use

Importing an XLSX workbook holds the whole result in memory. On a Linux machine with an Intel Core i9-12900H, generated workbooks of 8 columns peaked at about this much process memory (median of seven runs, with the largest run in brackets). These figures were measured in October 2026, during 0.6.1 development, and have not been measured again since; the [XLSX codec performance page](/docs/performance/xlsx-codec/) has newer captures of other workloads.

| Generated workbook | Import path | Peak memory |
| --- | --- | --- |
| 200,000 × 8 | Buffered | 800 MiB (814 MiB) |
| 200,000 × 8 | Blob | 779 MiB (791 MiB) |
| 1,000,000 × 8 | Buffered | 3,352 MiB (3,512 MiB) |
| 1,000,000 × 8 | Blob | 3,336 MiB (3,504 MiB) |

These runs raised the resource budgets above their defaults. Other workbooks use more or less memory, so these numbers are not a memory ceiling.

## See also

- [XLSX import](/docs/import-export/xlsx-import/)
- [XLSX export](/docs/import-export/xlsx-export/)
- [CSV and TSV](/docs/import-export/csv-and-tsv/)
- [`XlsxWorkbookOptions`](/docs/api/core/xlsx-workbook-options/)
- [`XlsxResourceLimits`](/docs/api/core/xlsx-resource-limits/)
