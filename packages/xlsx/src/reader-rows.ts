import type { CellValue, SheetSnapshot, SnapshotCell } from "@sheetwrite/core";
import { cellA1 } from "@sheetwrite/core/codec";
import { formulaContainsExternalReference } from "@sheetwrite/core/external-links";

import { type CellRect, parseCellRect, parseCellReference } from "./cell-reference.js";
import { linkedFormula } from "./external-links.js";
import { MAIN_NAMESPACES, META_MARKER, META_STEM } from "./format.js";
import { OpcPackage } from "./opc.js";
import { lastColumnDeclarations } from "./reader-columns.js";
import { SpillAreas } from "./reader-spill-areas.js";
import type {
  WorkbookSheetReference,
  ReaderResourceUsage,
  ColumnCells,
  SavedCellValue,
  SavedFormulaValue,
} from "./reader-types.js";
import { CellStyleIndices } from "./reader-types.js";
import { readerFailure, parseUnsigned, literalFromCell } from "./reader-values.js";
import { assertResource, emitWarning, type XlsxCodecContext } from "./resources.js";
import { type SharedFormulaGroup, type SharedFormulaMember } from "./shared-formula.js";
import {
  type SheetCell,
  type SheetRow,
  SheetRowScanner,
  sheetRowFromElement,
} from "./sheet-rows.js";
import { type ParsedCellStyle, ParsedStyles } from "./styles.js";
import {
  assertXmlRoot,
  decodeXstring,
  parseXml,
  parseXmlChunks,
  type XmlChildStream,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
  xmlLocalName,
} from "./xml.js";
import { normalizePartName } from "./zip.js";

const BUFFERED_WORKSHEET_XML_BYTES = 64 * 1024;
const POINTS_PER_INCH = 72;
const PIXELS_PER_INCH = 96;

/** A shared-formula cell whose master may follow it in the worksheet. */
interface PendingSharedFormula extends SharedFormulaMember {
  /** The group's `si` index. */
  readonly index: string;
}

interface SharedFormulaMaster {
  formula: string;
  row: number;
  col: number;
  authoritative: boolean;
}

/** Group each sheet's shared-formula cells under their master. */
function shared_formula_groups(
  pending: readonly PendingSharedFormula[],
  masters: ReadonlyMap<string, SharedFormulaMaster>,
  sheet: string,
): SharedFormulaGroup[] {
  const groups = new Map<string, SharedFormulaGroup & { members: SharedFormulaMember[] }>();
  for (const member of pending) {
    let group = groups.get(member.index);
    if (!group) {
      const master = masters.get(member.index);
      if (!master) {
        return readerFailure(`shared formula ${member.index} at ${member.address} has no master`);
      }

      group = { sheet, formula: master.formula, row: master.row, col: master.col, members: [] };
      groups.set(member.index, group);
    }
    group.members.push(member);
  }
  return [...groups.values()];
}

export interface WorksheetRows {
  readonly root: XmlElement;
  readonly cells: SnapshotCell[];
  readonly cellStyles: CellStyleIndices;
  readonly columnCells: ReadonlyMap<number, ColumnCells>;
  readonly sharedFormulas: readonly SharedFormulaGroup[];
  /**
   * The cells whose formulas the file marks as dynamic arrays. Every other
   * formula is a legacy one, which Excel reads with implicit intersection.
   */
  readonly dynamicArrays: readonly SnapshotCell[];
  /** Each formula cell's saved value, read only if the engine refuses its formula. */
  readonly savedValues: ReadonlyMap<SnapshotCell, SavedFormulaValue>;
  readonly rowMeta: NonNullable<SheetSnapshot["rowMeta"]>;
  readonly outlineLevels: ReadonlyMap<number, number>;
  readonly collapsedRows: ReadonlySet<number>;
  readonly maxRow: number;
  readonly maxCol: number;
}

/** A reader of the parts that hold a workbook's cells: the shared strings and the worksheets. */
export interface SheetDataReader {
  readonly readSharedStrings: (
    packageFile: OpcPackage,
    part: string | undefined,
    context: XlsxCodecContext,
  ) => Promise<string[]>;
  readonly ingestWorksheetRows: typeof ingestWorksheetRows;
}

/** What a reader found on a `<row>`, already read as numbers and flags. */
export interface RowAttributes {
  /** Height in points; not a positive finite number when the row has none. */
  readonly heightPoints: number;
  readonly customHeight: boolean;
  readonly hidden: boolean;
  /** 0 to 7. */
  readonly outlineLevel: number;
  readonly collapsed: boolean;
}

/** A cell's `<f>`, as a reader gives it. */
export interface FormulaSource {
  /** The formula without `=`, with its `_xHHHH_` escapes decoded. */
  readonly text: string;
  /** Its `t`, `normal` when the file gives none. */
  readonly type: string;
  /** The range its `ref` names, if that is one. */
  readonly area: CellRect | undefined;
  /** Whether it has a `ref` at all. */
  readonly hasRef: boolean;
  /** Its `si`. */
  readonly sharedIndex: string | undefined;
  /** Its `ca`: whether Excel calculates it always. */
  readonly always: boolean;
}

/** What a reader gives of a cell besides its place, its style and its formula. */
export interface CellSource {
  /** The cell's A1 reference, as the file wrote it or as it follows the cell before. */
  addressText(): string;
  /** The A1 reference the file wrote, kept for later warnings; undefined when it is the cell's place. */
  fileAddress(): string | undefined;
  /** Its `cm`, which marks a formula as a dynamic array. */
  cellMetadata(): string | undefined;
  /** The value the file saved, with its warnings; null for a cell with none. */
  literal(style: ParsedCellStyle, context: XlsxCodecContext): CellValue | null;
  /** The saved value, to read again if the engine refuses the cell's formula. */
  saved(): SavedCellValue;
}

/**
 * Where a worksheet's rows and cells go as a reader reads them: the cells of
 * the snapshot, and what the rest of the import needs of them. Both readers
 * feed it, so every rule over a cell (style inheritance, spill areas, shared
 * formula groups, the date system, the resource limits) is written once.
 */
export class WorksheetCellSink {
  readonly cells: SnapshotCell[] = [];
  readonly cellStyles = new CellStyleIndices();
  readonly columnCells = new Map<number, ColumnCells>();
  readonly dynamicArrays: SnapshotCell[] = [];
  readonly savedValues = new Map<SnapshotCell, SavedFormulaValue>();
  readonly rowMeta: NonNullable<SheetSnapshot["rowMeta"]> = [];
  readonly outlineLevels = new Map<number, number>();
  readonly collapsedRows = new Set<number>();
  /** Whether the columns' styles were read before the first row. */
  columnsPrecedeRows = false;
  #column_styles_read = false;
  readonly #inherited_column_styles = new Map<number, string>();
  readonly #pending_shared_formulas: PendingSharedFormula[] = [];
  readonly #shared_masters = new Map<string, SharedFormulaMaster>();
  // The areas of the dynamic arrays read so far that reach the current row:
  // Sheetwrite computes the values Excel saved in their covered cells.
  #spill_areas: SpillAreas | undefined;
  #internal_metadata = false;
  #max_row = -1;
  #max_col = -1;
  /** The context for warnings about rows and cells: without them on a second pass. */
  readonly rowContext: XlsxCodecContext;

  constructor(
    readonly reference: WorkbookSheetReference,
    readonly styles: ParsedStyles,
    readonly context: XlsxCodecContext,
    readonly usage: ReaderResourceUsage,
    secondPass: boolean,
  ) {
    this.rowContext =
      secondPass && context.options
        ? { ...context, options: { ...context.options, onWarning: undefined } }
        : context;
  }

  /** Reads the column styles of `root` once: every cell without its own style inherits them. */
  readColumnStyles(root: XmlElement): void {
    if (this.#column_styles_read) return;
    this.#column_styles_read = true;
    const column_collection = xmlChild(root, "cols");
    this.columnsPrecedeRows = column_collection !== undefined;
    const spans: number[] = [];
    const column_styles: string[] = [];
    for (const column_element of column_collection ? xmlChildren(column_collection, "col") : []) {
      const style = xmlAttribute(column_element, "style");
      if (style === undefined) continue;
      const min = parseUnsigned(xmlAttribute(column_element, "min"), "column minimum");
      const max = parseUnsigned(xmlAttribute(column_element, "max"), "column maximum");
      if (min < 1 || max < min) readerFailure("column range is invalid");
      assertResource(this.context, "maxColumnsPerSheet", max);
      spans.push(min - 1, max - 1);
      column_styles.push(style);
    }

    lastColumnDeclarations(spans).forEach((declaration, col) => {
      const style = column_styles[declaration];
      if (style !== undefined) this.#inherited_column_styles.set(col, style);
    });
  }

  /** Whether the column styles were read, before the first row or after the last. */
  get columnStylesRead(): boolean {
    return this.#column_styles_read;
  }

  /** The style a cell of `col` without its own inherits from its column. */
  columnStyle(col: number): string | undefined {
    return this.#inherited_column_styles.get(col);
  }

  /** A row starts at the zero-based `row`. */
  row(row: number, attributes: RowAttributes): void {
    assertResource(this.context, "maxRowsPerSheet", row + 1);
    this.#max_row = Math.max(this.#max_row, row);
    const height_points = attributes.heightPoints;
    const has_fixed_height =
      attributes.customHeight && Number.isFinite(height_points) && height_points > 0;
    const hidden = attributes.hidden;
    if (attributes.outlineLevel > 0) this.outlineLevels.set(row, attributes.outlineLevel);
    if (attributes.collapsed) this.collapsedRows.add(row);
    if (has_fixed_height || hidden) {
      this.rowMeta.push([
        row,
        {
          ...(has_fixed_height
            ? { height: (height_points * PIXELS_PER_INCH) / POINTS_PER_INCH }
            : {}),
          ...(hidden ? { hidden: true } : {}),
        },
      ]);
    }
    this.#spill_areas?.expire(row);
  }

  /** Checks a cell's column against the limit, before its style is read. */
  admitColumn(col: number): void {
    assertResource(this.context, "maxColumnsPerSheet", col + 1);
    this.#max_col = Math.max(this.#max_col, col);
  }

  /** A cell of the row that started last, whose style record is `styleIndex`. */
  cell(
    address: { readonly row: number; readonly col: number },
    styleIndex: number,
    formula: FormulaSource | undefined,
    source: CellSource,
  ): void {
    const style_record = this.styles.at(styleIndex);
    let value: CellValue | null;
    let shared_formula: string | undefined;
    let own_shared_formula: string | undefined;
    let dynamic_array = false;
    if (formula) {
      dynamic_array = formula.type === "array";
      ({
        value,
        shared: shared_formula,
        own: own_shared_formula,
      } = this.#formula_value(address, formula, source, style_record));
    } else if (this.#spill_areas?.covers(address.row, address.col)) {
      value = null;
    } else {
      value = source.literal(style_record, this.rowContext);
    }
    if (!value && !style_record.style && !shared_formula) return;
    const cells = this.cells;
    if (
      cells.length === 0 &&
      this.reference.name.startsWith(META_STEM) &&
      address.row === 0 &&
      address.col === 0 &&
      value?.kind === "literal" &&
      value.value === META_MARKER
    ) {
      this.#internal_metadata = true;
    }
    if (!this.#internal_metadata) {
      this.usage.cells += 1;
      assertResource(this.context, "maxCells", this.usage.cells);
    }
    const cell: SnapshotCell = {
      rowOffset: address.row,
      colOffset: address.col,
      value: value ?? { kind: "literal", value: null },
    };
    cells.push(cell);
    this.cellStyles.push(styleIndex);
    let column = this.columnCells.get(address.col);
    if (!column) {
      column = { styleIndices: new Set() };
      this.columnCells.set(address.col, column);
    }
    column.styleIndices.add(styleIndex);
    if (dynamic_array && value?.kind === "formula") this.dynamicArrays.push(cell);
    if (value?.kind === "formula" || shared_formula) {
      const address_text = source.fileAddress();
      this.savedValues.set(cell, {
        cell: source.saved(),
        style: style_record,
        address: address_text,
        always: formula?.always === true,
      });
      if (shared_formula) {
        const { row, col } = address;
        this.#pending_shared_formulas.push({
          cell,
          index: shared_formula,
          get address() {
            return address_text ?? cellA1(row, col);
          },
          ownFormula: own_shared_formula,
        });
      }
    }
  }

  /** The value of a formula cell, and its shared formula group if it has one. */
  #formula_value(
    address: { readonly row: number; readonly col: number },
    formula: FormulaSource,
    source: CellSource,
    style_record: ParsedCellStyle,
  ): { value: CellValue | null; shared?: string; own?: string } {
    const context = this.context;
    const row_context = this.rowContext;
    const sheet = this.reference.name;
    const formula_text = formula.text;
    const formula_type = formula.type;
    // Excel evaluates an array formula as an array over its `ref`: a
    // dynamic one (`cm` metadata) spills from its first cell, and a
    // legacy one (Ctrl+Shift+Enter) fills that range. Both read as a
    // spill here.
    const spill_area = formula_type === "array" ? formula.area : undefined;
    if (
      spill_area !== undefined &&
      (spill_area.r1 > spill_area.r0 || spill_area.c1 > spill_area.c0)
    ) {
      const cell_metadata = source.cellMetadata();
      if (
        cell_metadata === undefined ||
        context.dynamicArrayMetadata?.has(cell_metadata) !== true
      ) {
        emitWarning(row_context, {
          code: "unsupported-feature",
          message:
            "Excel array formula (Ctrl+Shift+Enter) was read as a dynamic array that spills from its first cell",
          sheet,
          cell: source.addressText(),
        });
      }
    }
    // Excel writes a spill's area from its formula's cell; another area
    // is not this formula's, and its covered cells keep their values.
    if (spill_area && spill_area.r0 === address.row && spill_area.c0 === address.col) {
      this.#spill_areas ??= new SpillAreas(context.limits.maxColumnsPerSheet);
      const admitted = this.#spill_areas.add({
        ...spill_area,
        r1: Math.min(spill_area.r1, context.limits.maxRowsPerSheet - 1),
        c1: Math.min(spill_area.c1, context.limits.maxColumnsPerSheet - 1),
      });
      if (!admitted) {
        emitWarning(row_context, {
          code: "unsupported-feature",
          message: "Dynamic array overlaps another spill; the values saved in its cells were kept",
          sheet,
          cell: source.addressText(),
        });
      }
    }
    if (formula_type === "shared") {
      const shared_formula = formula.sharedIndex;
      if (!shared_formula) readerFailure(`shared formula at ${source.addressText()} has no index`);
      if (!formula_text) return { value: null, shared: shared_formula };
      const existing = this.#shared_masters.get(shared_formula);
      if (formula.hasRef || !existing) {
        this.#shared_masters.set(shared_formula, {
          formula: formula_text,
          ...address,
          authoritative: formula.hasRef,
        });
      }
      return { value: null, shared: shared_formula, own: formula_text };
    }
    if (formula_type === "dataTable") {
      // A data table (What-If Analysis) has no Sheetwrite equivalent. Its
      // first cell keeps the value Excel saved, as its other cells do.
      emitWarning(row_context, {
        code: "unsupported-feature",
        message: "Excel data table was kept as the values it saved, which do not recalculate",
        sheet,
        cell: source.addressText(),
      });
      return { value: source.literal(style_record, row_context) };
    }
    if (formula_type !== "normal" && formula_type !== "array") {
      emitWarning(row_context, {
        code: "unsupported-feature",
        message: `Excel ${formula_type} formula was neutralized because its type is unknown`,
        sheet,
        cell: source.addressText(),
      });
      return { value: formula_text ? { kind: "literal", value: `=${formula_text}` } : null };
    }
    if (formulaContainsExternalReference(formula_text)) {
      const linked = linkedFormula(formula_text, context.externalBooks);
      if (linked !== undefined) return { value: { kind: "formula", src: `=${linked}` } };
      emitWarning(row_context, {
        code: "external-formula",
        message: "External-data formula was neutralized as inert text",
        sheet,
        cell: source.addressText(),
      });
      return { value: { kind: "literal", value: `=${formula_text}` } };
    }
    return { value: formula_text ? { kind: "formula", src: `=${formula_text}` } : null };
  }

  /** The rows read, with `root`: the worksheet outside its rows. */
  finish(root: XmlElement): WorksheetRows {
    this.readColumnStyles(root);
    return {
      root,
      cells: this.cells,
      cellStyles: this.cellStyles,
      columnCells: this.columnCells,
      sharedFormulas: shared_formula_groups(
        this.#pending_shared_formulas,
        this.#shared_masters,
        this.reference.name,
      ),
      dynamicArrays: this.dynamicArrays,
      savedValues: this.savedValues,
      rowMeta: this.rowMeta,
      outlineLevels: this.outlineLevels,
      collapsedRows: this.collapsedRows,
      maxRow: this.#max_row,
      maxCol: this.#max_col,
    };
  }

  /**
   * Whether the rows must be read again: the columns' styles came after the
   * rows, and some cell may inherit one. Styles apply to every row,
   * including rows already streamed; a second streamed pass is cheaper than
   * retaining the worksheet document.
   */
  needsSecondPass(root: XmlElement): boolean {
    const late_columns = xmlChild(root, "cols");
    return (
      this.#column_styles_read &&
      !this.columnsPrecedeRows &&
      late_columns !== undefined &&
      xmlChildren(late_columns, "col").some((column) => xmlAttribute(column, "style") !== undefined)
    );
  }
}

/** A cell the TypeScript reader read, as the sink takes it. */
class XmlCellSource implements CellSource {
  #cell: SheetCell | undefined;
  #address = "";

  constructor(
    readonly sharedStrings: readonly string[],
    readonly sheet: string,
    readonly date1904: boolean,
  ) {}

  /** Moves on to `cell`, at `address`. */
  at(cell: SheetCell, address: string): this {
    this.#cell = cell;
    this.#address = address;
    return this;
  }

  addressText(): string {
    return this.#address;
  }

  fileAddress(): string {
    return this.#address;
  }

  cellMetadata(): string | undefined {
    return this.#current().cm;
  }

  literal(style: ParsedCellStyle, context: XlsxCodecContext): CellValue | null {
    return literalFromCell(
      this.#current(),
      this.sharedStrings,
      style,
      context,
      this.sheet,
      this.#address,
      this.date1904,
    );
  }

  saved(): SavedCellValue {
    // Without the formula, whose text the snapshot already holds.
    return { ...this.#current(), formula: undefined };
  }

  #current(): SheetCell {
    return this.#cell ?? readerFailure("cell read before its row");
  }
}

/**
 * Rows are streamed from the inflated worksheet; only cells and the small
 * non-row tree stay resident. `columnSource` is set for the second pass over a
 * worksheet whose `cols` follow its rows, whose row warnings were already sent.
 */
export async function ingestWorksheetRows(
  packageFile: OpcPackage,
  reference: WorkbookSheetReference,
  styles: ParsedStyles,
  sharedStrings: readonly string[],
  context: XlsxCodecContext,
  usage: ReaderResourceUsage,
  date1904: boolean,
  columnSource?: XmlElement,
): Promise<WorksheetRows> {
  const target = reference.relationship.target;
  const cells_before_sheet = usage.cells;
  const sink = new WorksheetCellSink(reference, styles, context, usage, columnSource !== undefined);
  const source = new XmlCellSource(sharedStrings, reference.name, date1904);
  let inferred_row = 0;
  if (columnSource) sink.readColumnStyles(columnSource);

  const process_row = (sheet_row: SheetRow, root: XmlElement): void => {
    if (!sink.columnStylesRead) assertXmlRoot(root, "worksheet", MAIN_NAMESPACES, target);
    sink.readColumnStyles(root);
    const row =
      sheet_row.r === undefined ? inferred_row : parseUnsigned(sheet_row.r, "row number") - 1;
    if (row < 0) readerFailure(`row number in ${reference.name} is invalid`);
    assertResource(context, "maxRowsPerSheet", row + 1);
    inferred_row = row + 1;
    const outline_level = Number(sheet_row.outlineLevel ?? 0);
    if (!Number.isInteger(outline_level) || outline_level < 0 || outline_level > 7) {
      readerFailure(`row outline level in ${reference.name} is invalid`);
    }
    sink.row(row, {
      heightPoints: Number(sheet_row.ht),
      customHeight: xmlBoolean(sheet_row.customHeight),
      hidden: xmlBoolean(sheet_row.hidden),
      outlineLevel: outline_level,
      collapsed: xmlBoolean(sheet_row.collapsed),
    });
    const row_style = xmlBoolean(sheet_row.customFormat) ? sheet_row.s : undefined;
    let inferred_col = 0;
    for (const sheet_cell of sheet_row.cells) {
      const address_text = sheet_cell.r ?? cellA1(row, inferred_col);
      const address =
        parseCellReference(address_text) ??
        readerFailure(`cell reference ${address_text} is invalid`);
      if (address.row !== row) readerFailure(`cell ${address_text} is outside its row`);
      inferred_col = address.col + 1;
      sink.admitColumn(address.col);
      const style_index = parseUnsigned(
        sheet_cell.s ?? row_style ?? sink.columnStyle(address.col) ?? "0",
        `style index at ${address_text}`,
      );
      const cell_formula = sheet_cell.formula;
      sink.cell(
        address,
        style_index,
        cell_formula && {
          text: decodeXstring(cell_formula.text),
          type: cell_formula.t ?? "normal",
          area: parseCellRect(cell_formula.ref ?? ""),
          hasRef: cell_formula.ref !== undefined,
          sharedIndex: cell_formula.si,
          always: cell_formula.ca === "1" || cell_formula.ca === "true",
        },
        source.at(sheet_cell, address_text),
      );
    }
  };

  const part = normalizePartName(target);
  const scanner = new SheetRowScanner(context.limits);
  const row_stream: XmlChildStream = {
    parent: "sheetData",
    parentIsRoot: false,
    // Only `row` children of `sheetData` hold cells; other children are skipped.
    child: (row_element, root_element) => {
      if (xmlLocalName(row_element.name) === "row") {
        process_row(sheetRowFromElement(row_element), root_element);
      }
    },
    // Most rows are read without building their elements; the tree parser reads the rest.
    scan: (source_text, start, budget, root_element) => {
      const scanned = scanner.scan(source_text, start, budget);
      if (scanned) process_row(scanned.row, root_element);
      return scanned;
    },
  };
  const entry = packageFile.archive.entries.get(part);
  // For a small worksheet, the asynchronous XML driver costs more than the parse. Both parsers
  // apply the same XML limits, and the declared size is checked against the inflated bytes.
  const root =
    entry && entry.uncompressedSize <= BUFFERED_WORKSHEET_XML_BYTES
      ? parseXml(await packageFile.archive.read(part), part, context, row_stream)
      : await parseXmlChunks(packageFile.archive.chunks(part), part, context, row_stream);
  assertXmlRoot(root, "worksheet", MAIN_NAMESPACES, target);
  if (sink.needsSecondPass(root)) {
    usage.cells = cells_before_sheet;
    return ingestWorksheetRows(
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
