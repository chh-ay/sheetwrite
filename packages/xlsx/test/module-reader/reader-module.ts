import type { CellValue } from "@sheetwrite/core";
import type { XlsxResourceLimits } from "@sheetwrite/core";
import { cellA1, XlsxResourceError } from "@sheetwrite/core/codec";

import { MAIN_NAMESPACES } from "../../src/format.js";
import type { OpcPackage } from "../../src/opc.js";
import {
  type CellSource,
  type FormulaSource,
  type WorksheetRows,
  WorksheetCellSink,
} from "../../src/reader-rows.js";
import type { ReaderResourceUsage, WorkbookSheetReference } from "../../src/reader-types.js";
import { ModuleCellValue, type SavedCellValue } from "../../src/reader-types.js";
import {
  literalFromModuleCell,
  MODULE_CELL_FORMULA,
  MODULE_VALUE_INLINE_STRING,
  MODULE_VALUE_MASK,
  type ModuleLiteralScope,
  parseUnsigned,
} from "../../src/reader-values.js";
import {
  boundedErrorText,
  checkAbort,
  emitWarning,
  type XlsxCodecContext,
} from "../../src/resources.js";
import type { ParsedCellStyle, ParsedStyles } from "../../src/styles.js";
import { assertXmlRoot, parseXml, type XmlElement } from "../../src/xml.js";
import { normalizePartName, type ZipEntry } from "../../src/zip.js";
import type * as XlsxModule from "./pkg/sheetwrite_xlsx_wasm.js";

type Bindings = typeof XlsxModule;

/**
 * Cells per batch: large enough that the per-batch calls and copies vanish
 * against the cells, small enough that a batch's arrays stay in cache and
 * the abort signal is read often.
 */
const BATCH_CELLS = 16 * 1024;
const ROW_FIELDS = 5;
const ROW_CUSTOM_HEIGHT = 1;
const ROW_CUSTOM_FORMAT = 2;
const ROW_HIDDEN = 4;
const ROW_COLLAPSED = 8;
const ROW_OUTLINE_UNIT = 16;
const FORMULA_FIELDS = 5;
const FORMULA_TYPES = ["normal", "array", "shared", "dataTable", "unknown"] as const;
/** The flag beside a formula's type: Excel calculates it always. */
const FORMULA_ALWAYS = 8;
const NO_RANGE = 0xffff_ffff;
const U32_MAX = 0xffff_ffff;
const SHARED_STRINGS_RICH_TEXT = 1;
const SHARED_STRINGS_PHONETIC_TEXT = 2;

let bindings: Promise<Bindings> | undefined;

/** The module, compiled on first use. */
function load_module(): Promise<Bindings> {
  bindings ??= instantiate();
  return bindings;
}

/** What the module loader uses of Node and Bun, which browsers lack. */
interface FileHost {
  readonly process?: {
    getBuiltinModule?(id: "node:fs"): { readFileSync(path: URL): Uint8Array } | undefined;
  };
}

async function instantiate(): Promise<Bindings> {
  // Dynamic, so the glue and the module load only for an import that takes this path.
  const glue = await import("./pkg/sheetwrite_xlsx_wasm.js");
  const url = new URL("./pkg/sheetwrite_xlsx_wasm_bg.wasm", import.meta.url);
  // Node's fetch takes no file URL; Node and Bun read the file, a browser fetches it.
  // Typed by hand: the package builds without Node's types, and a browser has no `process`.
  const node_process: FileHost["process"] = Reflect.get(globalThis, "process");
  const fs = url.protocol === "file:" ? node_process?.getBuiltinModule?.("node:fs") : undefined;
  if (fs) glue.initSync({ module: fs.readFileSync(url) });
  else await glue.default({ module_or_path: url });
  return glue;
}

/** The host's limits the module applies, in the order `crates/xlsx-wasm/src/lib.rs` reads them. */
function module_limits(limits: Readonly<XlsxResourceLimits>): Uint32Array {
  return Uint32Array.from(
    [
      limits.maxEntryUncompressedBytes,
      limits.maxXmlDepth,
      limits.maxXmlAttributesPerElement,
      limits.maxXmlTextBytes,
      limits.maxXmlElements,
      limits.maxSharedStrings,
    ],
    (limit) => Math.min(limit, U32_MAX),
  );
}

function entry_fields(entry: ZipEntry): Uint32Array {
  return Uint32Array.of(entry.method, entry.crc32, entry.uncompressedSize);
}

/** The module's limit codes, by the resource limit each one applies. */
const LIMITS: Readonly<Record<string, keyof XlsxResourceLimits>> = {
  "xlsx-limit-entry-bytes": "maxEntryUncompressedBytes",
  "xlsx-limit-xml-depth": "maxXmlDepth",
  "xlsx-limit-xml-attributes": "maxXmlAttributesPerElement",
  "xlsx-limit-xml-text-bytes": "maxXmlTextBytes",
  "xlsx-limit-xml-elements": "maxXmlElements",
  "xlsx-limit-shared-strings": "maxSharedStrings",
};

/** Where a module read happens, for its errors. */
interface ReadPlace {
  readonly part: string;
  /** The local name of the part's root element. */
  readonly root: string;
  /** The worksheet's name, for a worksheet. */
  readonly sheet: string;
  readonly context: XlsxCodecContext;
}

/**
 * The detail of today's error for a module failure `code` in `place`, by the
 * prefix it carries; the module's own words for a failure today's reader
 * words otherwise.
 */
function failure_detail(
  failure: XlsxModule.ReadFailure,
  place: ReadPlace,
): readonly [prefix: string, detail: string] {
  const { part, root, sheet } = place;
  const zip = "invalid XLSX ZIP";
  const xml = `invalid XLSX XML in ${part}`;
  const workbook = "invalid XLSX workbook";
  const row = failure.cellRow;
  const column = failure.cellColumn;
  const cell = row === undefined || column === undefined ? "" : cellA1(row, column);
  switch (failure.code) {
    case "xlsx-zip-deflate":
      return [zip, `deflate stream for ${part} is corrupt`];
    case "xlsx-zip-size-exceeded":
      return [zip, `inflated size exceeds declaration for ${part}`];
    case "xlsx-zip-size-short":
      return [zip, `inflated size mismatch for ${part}`];
    case "xlsx-zip-checksum":
      return [zip, `CRC mismatch for ${part}`];
    case "xlsx-xml-doctype":
      return [xml, "DTDs and entities are forbidden"];
    case "xlsx-xml-encoding":
      return [xml, "content is not valid UTF-8"];
    case "xlsx-format-root":
      return [xml, `expected ${root} in an allowed OOXML namespace`];
    case "xlsx-format-cell-reference":
      return [workbook, `cell reference ${failure.input ?? ""} is invalid`];
    case "xlsx-format-cell-outside-row":
      return [workbook, `cell ${cell} is outside its row`];
    case "xlsx-format-row-number":
      return [workbook, `row number in ${sheet} is invalid`];
    case "xlsx-format-outline-level":
      return [workbook, `row outline level in ${sheet} is invalid`];
    case "xlsx-format-range":
      return [workbook, `range ${failure.input ?? ""} is invalid`];
    case "xlsx-format-number":
      return [workbook, `numeric value at ${cell} is invalid`];
    case "xlsx-format-shared-string-index":
      return [workbook, `shared string index at ${cell} is invalid`];
    case "xlsx-format-style-index":
      return [workbook, `style index at ${cell} is invalid`];
    case "xlsx-format-shared-formula-index":
      return [workbook, `shared formula at ${cell} has no index`];
    default:
      return failure.code.startsWith("xlsx-xml-")
        ? [xml, failure.message]
        : [workbook, `${failure.message} in ${part}`];
  }
}

/**
 * The error today's reader gives for what stopped the module. A limit's
 * `actual` is the limit plus one: the module stops at the first unit past
 * it and never counts the rest.
 */
function module_failure(error: unknown, glue: Bindings, place: ReadPlace): unknown {
  if (!(error instanceof glue.ReadFailure)) return error;
  try {
    const resource = LIMITS[error.code];
    if (resource !== undefined) {
      const limit = place.context.limits[resource];
      return new XlsxResourceError(resource, limit, limit + 1, place.context.operation);
    }
    const [prefix, detail] = failure_detail(error, place);
    return new TypeError(boundedErrorText(`Sheetwrite: ${prefix}: ${detail}`));
  } finally {
    error.free();
  }
}

/** Runs `read` on the module, with the module's failures as today's errors. */
function call<T>(read: () => T, glue: Bindings, place: ReadPlace): T {
  try {
    return read();
  } catch (error) {
    throw module_failure(error, glue, place);
  }
}

/** `parseSharedStrings`, inflated and read in the module. */
export async function readModuleSharedStrings(
  packageFile: OpcPackage,
  part: string | undefined,
  context: XlsxCodecContext,
): Promise<string[]> {
  if (!part) return [];
  const glue = await load_module();
  const name = normalizePartName(part);
  const { entry, data } = await packageFile.archive.compressed(name);
  const table = call(
    () => glue.readSharedStrings(data, entry_fields(entry), name, module_limits(context.limits)),
    glue,
    { part: name, root: "sst", sheet: "", context },
  );
  try {
    if (table.problems & SHARED_STRINGS_RICH_TEXT) {
      emitWarning(context, {
        code: "rich-text",
        message: "Rich text formatting was flattened",
        part,
      });
    }
    if (table.problems & SHARED_STRINGS_PHONETIC_TEXT) {
      emitWarning(context, {
        code: "rich-text",
        message: "Phonetic guide text was omitted from the displayed shared string",
        part,
      });
    }
    const text = table.takeText();
    const ends = table.takeEnds();
    const strings = new Array<string>(ends.length);
    let start = 0;
    for (let index = 0; index < ends.length; index++) {
      const end = ends[index]!;
      strings[index] = text.slice(start, end);
      start = end;
    }
    return strings;
  } finally {
    table.free();
  }
}

/** The cell the batch reader is at, as the sink reads it. */
class ModuleCellSource implements CellSource {
  row = 0;
  col = 0;
  kind = 0;
  number = 0;
  text = "";
  cellMetadataRecord = 0;
  valueMetadata = 0;
  #scope: ModuleLiteralScope;
  readonly #address = (): string => cellA1(this.row, this.col);

  constructor(
    readonly sharedStrings: readonly string[],
    readonly sheet: string,
    readonly date1904: boolean,
    context: XlsxCodecContext,
  ) {
    this.#scope = { sharedStrings, context, sheet, date1904 };
  }

  addressText(): string {
    return this.#address();
  }

  fileAddress(): undefined {
    return undefined;
  }

  cellMetadata(): string | undefined {
    return this.cellMetadataRecord > 0 ? String(this.cellMetadataRecord) : undefined;
  }

  literal(style: ParsedCellStyle, context: XlsxCodecContext): CellValue | null {
    if (this.#scope.context !== context) this.#scope = { ...this.#scope, context };
    return literalFromModuleCell(this, style, this.#scope, this.#address);
  }

  saved(): SavedCellValue {
    return new ModuleCellValue(this.kind, this.number, this.text, this.valueMetadata);
  }
}

/** A formula the batch reader is at, as the sink reads it. */
class ModuleFormulaSource implements FormulaSource {
  text = "";
  type: string = "normal";
  area: { r0: number; c0: number; r1: number; c1: number } | undefined;
  hasRef = false;
  sharedIndex: string | undefined;
  always = false;
}

/** Hands one batch's rows and cells to `sink`. */
function ingest_batch(
  batches: XlsxModule.WorksheetBatches,
  sink: WorksheetCellSink,
  cell_source: ModuleCellSource,
  formula_source: ModuleFormulaSource,
): void {
  const rows = batches.takeRows();
  const columns = batches.takeColumns();
  const styles = batches.takeStyles();
  const kinds = batches.takeKinds();
  const numbers = batches.takeNumbers();
  const metadata = batches.takeMetadata();
  const formula_kinds = batches.takeFormulaKinds();
  const formula_fields = batches.takeFormulaFields();
  const text = batches.takeText();
  const text_ends = batches.takeTextEnds();
  const address = { row: 0, col: 0 };
  let cell = 0;
  let formula = 0;
  let text_index = 0;
  let text_start = 0;
  const next_text = (): string => {
    const end = text_ends[text_index++]!;
    const piece = text.slice(text_start, end);
    text_start = end;
    return piece;
  };
  for (let field = 0; field < rows.length; field += ROW_FIELDS) {
    const row = rows[field]!;
    const flags = rows[field + 3]!;
    sink.row(row, {
      heightPoints: rows[field + 2]!,
      customHeight: (flags & ROW_CUSTOM_HEIGHT) !== 0,
      hidden: (flags & ROW_HIDDEN) !== 0,
      outlineLevel: Math.floor(flags / ROW_OUTLINE_UNIT),
      collapsed: (flags & ROW_COLLAPSED) !== 0,
    });
    const row_style = flags & ROW_CUSTOM_FORMAT ? rows[field + 1]! : -1;
    const cells_end = rows[field + 4]!;
    address.row = row;
    cell_source.row = row;
    for (; cell < cells_end; cell++) {
      const col = columns[cell]!;
      address.col = col;
      cell_source.col = col;
      sink.admitColumn(col);
      let style = styles[cell]!;
      if (style < 0) style = row_style;
      if (style < 0) {
        const column_style = sink.columnStyle(col);
        style =
          column_style === undefined
            ? 0
            : parseUnsigned(column_style, `style index at ${cellA1(row, col)}`);
      }
      const kind = kinds[cell]!;
      cell_source.kind = kind;
      cell_source.number = numbers[cell]!;
      cell_source.cellMetadataRecord = metadata[2 * cell]!;
      cell_source.valueMetadata = metadata[2 * cell + 1]!;
      cell_source.text =
        (kind & MODULE_VALUE_MASK) >= MODULE_VALUE_INLINE_STRING ? next_text() : "";
      if (kind & MODULE_CELL_FORMULA) {
        const fields = FORMULA_FIELDS * formula;
        const formula_kind = formula_kinds[formula] ?? 0;
        formula_source.always = (formula_kind & FORMULA_ALWAYS) !== 0;
        formula_source.type = FORMULA_TYPES[formula_kind & ~FORMULA_ALWAYS] ?? "unknown";
        formula_source.sharedIndex = String(formula_fields[fields]);
        const r0 = formula_fields[fields + 1]!;
        formula_source.hasRef = r0 !== NO_RANGE;
        formula_source.area = formula_source.hasRef
          ? {
              r0,
              c0: formula_fields[fields + 2]!,
              r1: formula_fields[fields + 3]!,
              c1: formula_fields[fields + 4]!,
            }
          : undefined;
        formula_source.text = next_text();
        formula++;
        sink.cell(address, style, formula_source, cell_source);
      } else {
        sink.cell(address, style, undefined, cell_source);
      }
    }
  }
}

/** `ingestWorksheetRows`, with the worksheet inflated and its rows read in the module. */
export async function ingestModuleWorksheetRows(
  packageFile: OpcPackage,
  reference: WorkbookSheetReference,
  styles: ParsedStyles,
  sharedStrings: readonly string[],
  context: XlsxCodecContext,
  usage: ReaderResourceUsage,
  date1904: boolean,
  columnSource?: XmlElement,
): Promise<WorksheetRows> {
  const glue = await load_module();
  const target = reference.relationship.target;
  const part = normalizePartName(target);
  const { entry, data } = await packageFile.archive.compressed(part);
  const cells_before_sheet = usage.cells;
  const sink = new WorksheetCellSink(reference, styles, context, usage, columnSource !== undefined);
  if (columnSource) sink.readColumnStyles(columnSource);
  const cell_source = new ModuleCellSource(
    sharedStrings,
    reference.name,
    date1904,
    sink.rowContext,
  );
  const formula_source = new ModuleFormulaSource();
  const place = { part, root: "worksheet", sheet: reference.name, context };
  const read = <T>(step: () => T): T => call(step, glue, place);
  const batches = read(
    () => new glue.WorksheetBatches(data, entry_fields(entry), part, module_limits(context.limits)),
  );
  let root: XmlElement;
  try {
    let more = read(() => batches.start());
    if (more && !sink.columnStylesRead)
      sink.readColumnStyles(parseXml(batches.frameHead(), part, context));
    while (more) {
      checkAbort(context);
      more = read(() => batches.read(BATCH_CELLS));
      ingest_batch(batches, sink, cell_source, formula_source);
    }
    root = parseXml(batches.takeFrame(), part, context);
  } finally {
    batches.free();
  }
  assertXmlRoot(root, "worksheet", MAIN_NAMESPACES, target);
  if (sink.needsSecondPass(root)) {
    usage.cells = cells_before_sheet;
    return ingestModuleWorksheetRows(
      packageFile,
      reference,
      styles,
      sharedStrings,
      context,
      usage,
      date1904,
      root,
    );
  }
  return sink.finish(root);
}
