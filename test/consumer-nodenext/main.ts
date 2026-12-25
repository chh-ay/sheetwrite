// Declaration-resolution guard: a strict `moduleResolution: nodenext` consumer
// must be able to follow @sheetwrite/core's d.ts graph (every relative
// specifier inside dist/*.d.ts needs an explicit .js extension).
// Import order matters: each negative import binds the error directive above it.
import type {
  ChangeEvent,
  DataSource,
  DataSourceRequest,
  DocumentOp,
  GridOptions,
  PersistenceAdapter,
  PersistenceCommitResponse,
  Store,
  Theme,
  TransactionApplicationOptions,
  VersionedOperation,
  Workbook,
  WorkbookSnapshot,
  XlsxTableExportBackend,
  XlsxTableImportBackend,
  SheetwriteAddon,
} from "@sheetwrite/core";
import {
  createGrid,
  fromXlsxTable,
  initSheetwrite,
  MemoryPersistenceAdapter,
  toXlsxTable,
} from "@sheetwrite/core";
import { createGridController } from "@sheetwrite/core/adapter";
import { SyncCoordinator } from "@sheetwrite/core/sync";
import * as Xlsx from "@sheetwrite/xlsx";
import * as Charts from "@sheetwrite/charts";
import * as FormulaAssist from "@sheetwrite/formula-assist";

// Removed pre-release names must stay absent from packed declarations.
// @ts-expect-error `Patch` is not exported; use `DocumentOp`.
import type { Patch as RemovedPatch } from "@sheetwrite/core";
// @ts-expect-error `LegacyDataSource` (positional datasources) is not exported.
import type { LegacyDataSource as RemovedLegacyDataSource } from "@sheetwrite/core";
// @ts-expect-error `XlsxBackend` is not exported; use `XlsxTableExportBackend`.
import type { XlsxBackend as RemovedXlsxBackend } from "@sheetwrite/core";
// @ts-expect-error `XlsxImportBackend` is not exported; use `XlsxTableImportBackend`.
import type { XlsxImportBackend as RemovedXlsxImportBackend } from "@sheetwrite/core";
// @ts-expect-error use `toXlsxTable`.
import type { toXlsx as removedToXlsx } from "@sheetwrite/core";
// @ts-expect-error use `fromXlsxTable`.
import type { fromXlsx as removedFromXlsx } from "@sheetwrite/core";
// @ts-expect-error use `initSheetwrite({ addons })`.
import type { setXlsxBackend as removedSetXlsxBackend } from "@sheetwrite/core";
// @ts-expect-error use `initSheetwrite({ addons })`.
import type { setXlsxImportBackend as removedSetXlsxImportBackend } from "@sheetwrite/core";
// @ts-expect-error use `createGrid(host, { snapshot })`.
import type { createGridFromSnapshot as removedCreateGridFromSnapshot } from "@sheetwrite/core";
// @ts-expect-error `SnapshotGridOptions` is not exported; use `CreateGridOptions`.
import type { SnapshotGridOptions as RemovedSnapshotGridOptions } from "@sheetwrite/core";

export type RemovedExportsMustStayAbsent = [
  RemovedPatch,
  RemovedLegacyDataSource,
  RemovedXlsxBackend,
  RemovedXlsxImportBackend,
  typeof removedToXlsx,
  typeof removedFromXlsx,
  typeof removedSetXlsxBackend,
  typeof removedSetXlsxImportBackend,
  typeof removedCreateGridFromSnapshot,
  RemovedSnapshotGridOptions,
];

const workbook: Workbook = {
  activeSheet: "s1",
  sheets: [
    {
      id: "s1",
      name: "Sheet 1",
      rowCount: 1,
      columns: [{ key: "a", header: "A", width: 100 }],
    },
  ],
};

const options: GridOptions = { workbook };
const theme: Partial<Theme> = { bg: "#ffffff" };
const snapshot = null as unknown as WorkbookSnapshot;
const persistence = null as unknown as PersistenceAdapter;
const commitResponse = null as unknown as PersistenceCommitResponse;
const versionedOperation = null as unknown as VersionedOperation;

const operation: DocumentOp = {
  op: "set",
  addr: { sheet: "s1", row: 0, col: 0 },
  value: { kind: "literal", value: 1 },
};
const datasource: DataSource = {
  capabilities: { columns: "windowed" },
  async getRows(request: DataSourceRequest) {
    return { start: request.start, columns: request.columns, rows: [] };
  },
};
const tableExportBackend: XlsxTableExportBackend = {
  name: "consumer-export",
  async toXlsxTable() {
    return new Uint8Array();
  },
};
const tableImportBackend: XlsxTableImportBackend = {
  name: "consumer-import",
  async fromXlsxTable() {
    return { rowCount: 0, columns: {} };
  },
};
const tableAddon: SheetwriteAddon = {
  name: "consumer-table",
  setup(context) {
    context.xlsx({ tableExport: tableExportBackend, tableImport: tableImportBackend });
  },
};
void initSheetwrite({
  addons: [Xlsx.xlsxAddon(), Charts.chartsAddon(), FormulaAssist.formulaAssistAddon(), tableAddon],
});
void toXlsxTable;
void fromXlsxTable;
void datasource;
void operation;
void Charts.createChartViewCache;

const positionalDatasource: DataSource = {
  capabilities: { columns: "windowed" },
  // @ts-expect-error positional datasource implementations are not accepted.
  getRows: async (_sheet: string, _start: number, _end: number) => [],
};
const applicationOptions: TransactionApplicationOptions = {
  // @ts-expect-error outgoing ownership is handled by `SyncCoordinator`.
  markDirty: true,
};
declare const event: ChangeEvent;
// @ts-expect-error change events expose only their current transaction.
void event.dirty;
declare const store: Store;
// @ts-expect-error the store has no manual dirty queue; `SyncCoordinator` owns outgoing changes.
void store.getDirty();
// @ts-expect-error the store has no manual dirty queue.
store.markClean([]);
// @ts-expect-error the store has no dirty-tracking suspension.
store.suspendDirtyTracking();
void positionalDatasource;
void applicationOptions;

export {
  commitResponse,
  createGrid,
  createGridController,
  initSheetwrite,
  MemoryPersistenceAdapter,
  options,
  persistence,
  SyncCoordinator,
  snapshot,
  theme,
  versionedOperation,
};
