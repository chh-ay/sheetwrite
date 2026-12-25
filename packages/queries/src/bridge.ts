import type * as WasmBindings from "../pkg/sheetwrite_queries.js";
import { sourceJson, stepsJson } from "./definitions.slop.js";
import { checkedU32, decodeType, encodeType } from "./encoding.js";
import { QueryError } from "./errors.js";
import type {
  QueryBatch,
  QueryColumn,
  QueryEngine,
  QueryInput,
  QueryLimits,
  QuerySource,
  QueryStep,
} from "./types.js";

type WasmModule = typeof WasmBindings;
type WasmBatch = WasmBindings.QueryBatch;
type WasmColumn = WasmBindings.QueryColumn;
type WasmRunner = WasmBindings.QueryRunner;

const DEFAULT_LIMITS: QueryLimits = {
  maxRows: 1_000_000,
  maxCells: 16_000_000,
  maxSourceBytes: 64 * 1024 * 1024,
  maxOutputBytes: 256 * 1024 * 1024,
  maxSteps: 256,
};

function invoke<T>(wasm: WasmModule, operation: () => T): T {
  try {
    return operation();
  } catch (cause) {
    if (cause instanceof wasm.QueryFailure) {
      try {
        throw new QueryError({
          code: cause.takeCode(),
          column: cause.takeColumn() ?? null,
          step: cause.step ?? null,
          row: cause.row ?? null,
        });
      } finally {
        cause.free();
      }
    }

    throw cause;
  }
}

function import_column(
  wasm: WasmModule,
  column: QueryColumn,
): InstanceType<WasmModule["ColumnBuilder"]> {
  const builder = new wasm.ColumnBuilder(
    encodeType(column.type),
    column.id,
    column.name,
    [...column.errorPool],
    column.validity,
    column.errorRows,
    column.errorCodes,
  );

  try {
    switch (column.type) {
      case "number":
        builder.setNumbers(column.values);
        break;
      case "logical":
        builder.setLogical(column.values);
        break;
      case "text":
        builder.setText(column.bytes, column.offsets);
        break;
      case "date":
        builder.setDates(column.values);
        break;
      case "dateTime":
        builder.setDateTimes(column.values);
        break;
      case "mixed":
        builder.setMixed(column.tags, column.indexes);
        builder.setNumbers(column.numbers);
        builder.setLogical(column.logical);
        builder.setText(column.text, column.offsets);
        builder.setDates(column.dates);
        builder.setDateTimes(column.dateTimes);
        break;
    }

    return builder;
  } catch (cause) {
    builder.free();
    throw cause;
  }
}

function import_batch(wasm: WasmModule, source: QueryBatch): WasmBatch {
  const batch = new wasm.QueryBatch(checkedU32(source.rowCount));

  try {
    for (const column of source.columns) {
      batch.addColumn(import_column(wasm, column));
    }

    return batch;
  } catch (cause) {
    batch.free();
    throw cause;
  }
}

function export_column(column: WasmColumn): QueryColumn {
  const state = {
    id: column.id,
    name: column.name,
    errorPool: column.takeErrorPool(),
    validity: column.takeValidity(),
    errorRows: column.takeErrorRows(),
    errorCodes: column.takeErrorCodes(),
  };

  switch (decodeType(column.columnType)) {
    case "number":
      return { ...state, type: "number", values: column.takeNumbers() };
    case "logical":
      return { ...state, type: "logical", values: column.takeLogical() };
    case "text":
      return { ...state, type: "text", bytes: column.takeText(), offsets: column.takeOffsets() };
    case "date":
      return { ...state, type: "date", values: column.takeDates() };
    case "dateTime":
      return { ...state, type: "dateTime", values: column.takeDateTimes() };
    case "mixed":
      return {
        ...state,
        type: "mixed",
        tags: column.takeTags(),
        indexes: column.takeIndexes(),
        numbers: column.takeNumbers(),
        logical: column.takeLogical(),
        text: column.takeText(),
        offsets: column.takeOffsets(),
        dates: column.takeDates(),
        dateTimes: column.takeDateTimes(),
      };
  }
}

function export_batch(batch: WasmBatch): QueryBatch {
  try {
    const columns: QueryColumn[] = [];
    for (let index = 0; index < batch.columnCount; index += 1) {
      const column = batch.takeColumn(index);
      try {
        columns.push(export_column(column));
      } finally {
        column.free();
      }
    }

    return { rowCount: batch.rowCount, columns };
  } finally {
    batch.free();
  }
}

function with_runner<T>(
  wasm: WasmModule,
  limits: Partial<QueryLimits> | undefined,
  operation: (runner: WasmRunner) => T,
): T {
  const resolved = { ...DEFAULT_LIMITS, ...limits };
  const runner = new wasm.QueryRunner(
    checkedU32(resolved.maxRows),
    checkedU32(resolved.maxCells),
    checkedU32(resolved.maxSourceBytes),
    checkedU32(resolved.maxOutputBytes),
    checkedU32(resolved.maxSteps),
  );

  try {
    return operation(runner);
  } finally {
    runner.free();
  }
}

/** The adapter only transfers buffers; Rust owns source parsing and step semantics. */
export function createEngine(wasm: WasmModule): QueryEngine {
  return {
    parse(bytes: Uint8Array, source: QuerySource, limits?: Partial<QueryLimits>): QueryBatch {
      return invoke(wasm, () =>
        with_runner(wasm, limits, (runner) =>
          export_batch(runner.parseSource(bytes, sourceJson(source))),
        ),
      );
    },

    execute(
      source: QueryBatch,
      steps: readonly QueryStep[],
      inputs: readonly QueryInput[] = [],
      limits?: Partial<QueryLimits>,
    ): QueryBatch {
      return invoke(wasm, () =>
        with_runner(wasm, limits, (runner) => {
          for (const input of inputs) {
            runner.addInput(input.id, import_batch(wasm, input.batch));
          }

          const definition = stepsJson(steps);
          return export_batch(runner.execute(import_batch(wasm, source), definition));
        }),
      );
    },
  };
}
