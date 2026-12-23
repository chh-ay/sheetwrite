import type {
  SheetwriteAddon,
  SheetwriteAddonContext,
  XlsxTableExportBackend,
  XlsxModelStoreReader,
  XlsxTableImportBackend,
  XlsxWorkbookBackend,
} from "@sheetwrite/core";

function import_codec() {
  return import("./codec.js");
}

type Codec = Awaited<ReturnType<typeof import_codec>>;

/**
 * Backends that load the codec on their first call. Once it loads, the
 * codec's own backends replace them, which also turns on the check of kept
 * parts when a store loads a snapshot. A failed load rejects the call that
 * started it and is not kept, so the next call loads the codec again.
 */
function lazy_backends(context: SheetwriteAddonContext): {
  workbook: XlsxWorkbookBackend & Required<Pick<XlsxWorkbookBackend, "writesStoreCells">>;
  tableImport: XlsxTableImportBackend;
  tableExport: XlsxTableExportBackend;
  modelStore: XlsxModelStoreReader;
} {
  let pending: Promise<Codec> | undefined;

  const codec = (): Promise<Codec> => {
    pending ??= import_codec().then(
      (loaded) => {
        context.xlsx({
          workbook: loaded.sheetwriteWorkbookBackend,
          tableImport: loaded.sheetwriteTableImportBackend,
          tableExport: loaded.sheetwriteTableExportBackend,
        });
        return loaded;
      },
      (error: unknown) => {
        pending = undefined;
        throw error;
      },
    );
    return pending;
  };

  return {
    workbook: {
      name: "sheetwrite-ooxml",
      writesStoreCells: true,
      async toXlsxWorkbook(snapshot, options, export_context) {
        const loaded = await codec();
        return loaded.sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot, options, export_context);
      },
      async *toXlsxWorkbookStream(snapshot, options, export_context) {
        const loaded = await codec();
        yield* loaded.sheetwriteWorkbookBackend.toXlsxWorkbookStream(
          snapshot,
          options,
          export_context,
        );
      },
      async fromXlsxWorkbook(data, options) {
        const loaded = await codec();
        return loaded.sheetwriteWorkbookBackend.fromXlsxWorkbook(data, options);
      },
      async fromXlsxWorkbookFile(file, options) {
        const loaded = await codec();
        return loaded.sheetwriteWorkbookBackend.fromXlsxWorkbookFile(file, options);
      },
      async readCheckedFile(file, options) {
        const loaded = await codec();
        return loaded.sheetwriteWorkbookBackend.readCheckedFile(file, options);
      },
    },
    // Its own chunk, loaded only for a workbook with stored tables.
    modelStore: {
      async decodeStoredTables(part, tables, signal) {
        const loaded = await import("./model/model-store.js");
        return loaded.sheetwriteModelStoreReader.decodeStoredTables(part, tables, signal);
      },
    },
    tableImport: {
      name: "sheetwrite-ooxml-table",
      async fromXlsxTable(data, options) {
        const loaded = await codec();
        return loaded.sheetwriteTableImportBackend.fromXlsxTable(data, options);
      },
    },
    tableExport: {
      name: "sheetwrite-ooxml-table",
      async toXlsxTable(workbook, store, options) {
        const loaded = await codec();
        return loaded.sheetwriteTableExportBackend.toXlsxTable(workbook, store, options);
      },
      async *toXlsxTableStream(workbook, store, options) {
        const loaded = await codec();
        yield* loaded.sheetwriteTableExportBackend.toXlsxTableStream(workbook, store, options);
      },
    },
  };
}

/**
 * The XLSX add-on. It installs the workbook and table XLSX backends that
 * core's `fromXlsx*` and `toXlsx*` functions and `grid.exportXlsx` use. The
 * codec loads on the first XLSX call, so installing the add-on at startup
 * adds no codec code to the first chunk.
 *
 * @example
 * ```ts
 * import { fromXlsxWorkbook, initSheetwrite } from "@sheetwrite/core";
 * import { xlsxAddon } from "@sheetwrite/xlsx";
 *
 * await initSheetwrite({ addons: [xlsxAddon()] });
 * async function open(file: File) {
 *   return fromXlsxWorkbook(await file.arrayBuffer());
 * }
 * ```
 * @see /docs/import-export/xlsx-export/
 */
export function xlsxAddon(): SheetwriteAddon {
  return {
    name: "xlsx",
    setup(context) {
      context.xlsx(lazy_backends(context));
    },
  };
}
