import { readdir, readFile } from "node:fs/promises";
import { dirname, extname, join, normalize, relative, resolve, sep } from "node:path";

export interface ImportGraphIssue {
  readonly kind:
    | "cycle"
    | "dom"
    | "dom-exception"
    | "generic-module"
    | "leaf-facade"
    | "store-edge"
    | "type-barrel"
    | "type-edge"
    | "type-owner";
  readonly message: string;
}

const STORE_EDGES: Readonly<Record<string, readonly string[]>> = {
  "autofilter.ts": [
    "../date-serial.ts",
    "../types/cell.ts",
    "../types/document.ts",
    "../types/table.ts",
  ],
  "engine-filtered-rows.ts": ["../types/coordinates.ts", "sheet-registry.ts"],
  "mutation-policy.ts": [
    "../error-text.ts",
    // What each operation edits, shared with rebasing, history and the grid.
    "../operation-facts.ts",
    "../restore-block.ts",
    // The longest texts that a person's edit can make; a file can hold longer ones.
    "../text-limits.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "../types/pivot.ts",
    // A transaction's pending list edits, copied once rather than per operation.
    "list-drafts.ts",
    // Where protected ranges are after a move, by the engine's rule.
    "object-changes.ts",
    // The link that an operation removes, by its id.
    "object-lists.ts",
    // Protected ranges by row, so a write is checked only against those on its rows.
    "protection-index.ts",
    "ranges.ts",
    "sheet-registry.ts",
    // What a data validation rule accepts, shared with the grid's error alert.
    "../validation-rule.ts",
  ],
  "ranges.ts": [
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "autofilter.ts",
  ],
  "sheet-registry.ts": ["../errors.ts", "../types/coordinates.ts", "../types/document.ts"],
  "snapshot-codec.ts": [
    "../dashboard.ts",
    "../document-protocol.ts",
    "../plain-data.ts",
    "../reference.ts",
    // Which snapshots were validated already, so a load does not validate them again.
    "../snapshot-check.ts",
    "../snapshot-limits.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    // The images a saved copy keeps: those some picture shows.
    "../types/picture.ts",
    "../types/style.ts",
    "window-reader.ts",
  ],
  // How sort keys reach the engine's sortRowsMulti, shared by the range sort and the view sort.
  "sort-key-arguments.ts": ["../types/document.ts"],
  "view-patches.ts": [
    // Marks a filter's copied picks as owned, so the transaction measures them in one pass.
    "../json-bytes.ts",
    "../plain-data.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "../types/table.ts",
  ],
  "view-state.ts": [
    "../error-text.ts",
    "../errors.ts",
    "../plain-data.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "applied-rows.ts",
    "autofilter.ts",
    "engine-filtered-rows.ts",
    "row-runs.slop.ts",
    "sheet-registry.ts",
    "sheet-rows.slop.ts",
    "sort-key-arguments.ts",
    "../types/store.ts",
    "wire-tags.ts",
  ],
  "wire-tags.ts": [],
  "window-reader.ts": [
    // Reads a persisted typed error's code back from its engine slot.
    "../cell-error.ts",
    // Gives a pivot field the number format its first source cell shows in.
    "../cell-look.ts",
    "../conditional-format.ts",
    // Colour scales, data bars, icon sets and rule formulas, loaded on demand.
    "../conditional-draw.ts",
    "../conditional-paint-loader.ts",
    "../lazy-paint.ts",
    "../errors.ts",
    "../utf8.ts",
    // Paints pivot labels in their source field's number format.
    "../pivot-labels.ts",
    // Shows a Show Values As share as a percentage, as Excel does.
    "../pivot-calculations.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "../types/painted-style.ts",
    "../types/pivot.ts",
    "../types/store.ts",
    "../types/style.ts",
    // Goes with the grid's own list of conditional formats.
    "conditional-formats.slop.ts",
    "pivot-status.ts",
    "sheet-registry.ts",
    // What the engine paints for each style number, and conditional formats over it.
    "style-list.ts",
    "window-styles.ts",
    "wire-tags.ts",
  ],
};

/**
 * Entries that load without a DOM (headless servers, workers, tests): the files their
 * value imports reach, directly or not, must not touch the DOM when they run. Every file
 * under `DOM_FREE_FOLDERS` is an entry too.
 */
const DOM_FREE_ENTRIES: Readonly<Record<string, true>> = {
  "packages/core/src/codec.ts": true,
  "packages/core/src/external-links.ts": true,
  "packages/core/src/functions.ts": true,
  "packages/core/src/history-archive.ts": true,
  "packages/core/src/history-indexeddb.ts": true,
  "packages/core/src/sync-entry.ts": true,
  "packages/core/src/testing.ts": true,
};
const DOM_FREE_FOLDERS: readonly string[] = [
  "packages/core/src/functions/",
  "packages/core/src/store/",
];

/**
 * Files those entries reach that use the DOM today, with the use. The list only shrinks:
 * a listed file that no entry reaches, or that no longer uses the DOM, fails the check.
 */
const DOM_EXCEPTIONS: Readonly<Record<string, string>> = {
  "packages/core/src/collaboration.ts": "heartbeat timer on window.setInterval, from ./sync",
  "packages/core/src/scope.ts": "frame scheduling on requestAnimationFrame, from ./history",
};

const DOM_GLOBAL_OBJECTS = "document|window|navigator";
const DOM_USE = new RegExp(
  [
    `(?<![\\w$.])(?<global>globalThis\\.)?(?<object>${DOM_GLOBAL_OBJECTS})\\s*\\??\\.`,
    "(?<![\\w$.])(?:globalThis\\.)?(?:requestAnimationFrame|cancelAnimationFrame|getComputedStyle|matchMedia)\\s*\\(",
    "(?<![\\w$.])new\\s+(?:ResizeObserver|MutationObserver|IntersectionObserver|Image|DOMParser|XMLSerializer|OffscreenCanvas|Path2D|FontFace)\\b",
    "\\.getContext\\s*\\(",
  ].join("|"),
  "g",
);
const LOCAL_DOM_NAME = new RegExp(
  `(?:\\b(?:const|let|var|function|class)\\s+|[(,]\\s*)(${DOM_GLOBAL_OBJECTS})\\b(?!\\s*\\??\\.)`,
  "g",
);

export interface PublicTypeDomain {
  readonly source: string;
  readonly dependencies: readonly string[];
  readonly exports: readonly string[];
}

/** Canonical source ownership of the public types, checked by the import checker and the public API manifest. */
export const PUBLIC_TYPE_DOMAINS: Readonly<Record<string, PublicTypeDomain>> = {
  style: {
    source: "packages/core/src/types/style.ts",
    dependencies: [],
    exports: [
      "Alignment",
      "Border",
      "Borders",
      "CellProtection",
      "Color",
      "DiagonalBorder",
      "Fill",
      "FontStyle",
      "Gradient",
      "GradientStop",
      "InnerRectangle",
      "LineStyle",
      "NumberFormat",
      "PatternFill",
      "PatternStyle",
      "Style",
      "TextRotation",
      "ThemeColor",
    ],
  },
  "painted-style": {
    source: "packages/core/src/types/painted-style.ts",
    dependencies: ["style"],
    exports: [
      "PaintedAlign",
      "PaintedBorders",
      "PaintedGradient",
      "PaintedLine",
      "PaintedStyle",
      "PaintedVerticalAlign",
    ],
  },
  coordinates: {
    source: "packages/core/src/types/coordinates.ts",
    dependencies: [],
    exports: [
      "CellAddress",
      "HighlightRange",
      "MergeRange",
      "PresenceOverlay",
      "Range",
      "Selection",
      "SheetId",
    ],
  },
  table: {
    source: "packages/core/src/types/table.ts",
    dependencies: ["cell", "coordinates", "style"],
    exports: [
      "WorkbookTable",
      "WorkbookTableColumn",
      "WorkbookTableId",
      "WorkbookTablePatch",
      "WorkbookTableStyle",
      "WorkbookTableTotalsFunction",
      "WorkbookTableUnsupportedFeature",
      "WorkbookTableXmlElement",
    ],
  },
  "data-model": {
    source: "packages/core/src/types/data-model.ts",
    dependencies: ["table"],
    exports: [
      "CalculatedColumn",
      "DataModel",
      "DecodedStoredColumn",
      "DecodedStoredTable",
      "Measure",
      "MeasureStatus",
      "ModelHierarchy",
      "RelationshipStatus",
      "StoredColumnType",
      "StoredColumnValues",
      "StoredTable",
      "StoredTableColumn",
      "StoredTableId",
      "StoredTableStatus",
      "TableColumnRef",
      "TableRelationship",
    ],
  },
  "external-link": {
    source: "packages/core/src/types/external-link.ts",
    dependencies: [],
    exports: [
      "ExternalLink",
      "ExternalLinkCell",
      "ExternalLinkName",
      "ExternalLinkSheet",
      "ExternalLinkValue",
    ],
  },
  dashboard: {
    source: "packages/core/src/types/dashboard.ts",
    dependencies: ["cell", "chart", "coordinates", "data-model", "pivot"],
    exports: [
      "Dashboard",
      "DashboardBox",
      "DashboardChartItem",
      "DashboardExport",
      "DashboardItem",
      "DashboardItemExport",
      "DashboardKpiItem",
      "DashboardPivotItem",
      "DashboardSlicerItem",
      "SheetKind",
    ],
  },
  pivot: {
    source: "packages/core/src/types/pivot.ts",
    dependencies: ["cell", "coordinates", "data-model", "table"],
    exports: [
      "PivotAggregation",
      "PivotAxisLine",
      "PivotCalculatedField",
      "PivotCollapsed",
      "PivotDateFilter",
      "PivotDateGroupBy",
      "PivotDefinition",
      "PivotFieldGroup",
      "PivotFieldSettings",
      "PivotFieldType",
      "PivotFilter",
      "PivotItemChoice",
      "PivotItemName",
      "PivotLabelFilter",
      "PivotLabelOp",
      "PivotLayout",
      "PivotResultView",
      "PivotShowValues",
      "PivotShowValuesAs",
      "PivotSort",
      "PivotSource",
      "PivotSourceField",
      "PivotStyle",
      "PivotValueField",
      "PivotValueFilter",
      "PivotValueOp",
    ],
  },
  query: {
    source: "packages/core/src/types/query.ts",
    dependencies: ["coordinates", "table"],
    exports: [
      "PowerQueryCodec",
      "PowerQueryExport",
      "PowerQueryImport",
      "PowerQueryLoss",
      "PowerQueryUnsupported",
      "QueryAggregate",
      "QueryCommands",
      "QueryColumnSpec",
      "QueryColumnType",
      "QueryJoinKind",
      "QueryPredicate",
      "QueryStep",
      "SavedQuery",
      "SavedQueryOutput",
      "SavedQuerySource",
    ],
  },
  cell: {
    source: "packages/core/src/types/cell.ts",
    dependencies: ["coordinates", "style"],
    exports: [
      "CellErrorCode",
      "CellScalar",
      "CellHyperlink",
      "CellValue",
      "Column",
      "ColumnCellStyle",
      "ColumnFilter",
      "ConditionalColorPoint",
      "ConditionalDatePeriod",
      "ConditionalFormatPredicate",
      "ConditionalFormatRule",
      "ConditionalIcon",
      "ConditionalIconSetName",
      "ConditionalIconThreshold",
      "ConditionalOperand",
      "ConditionalThreshold",
      "CustomColumnFilter",
      "DynamicDateFilter",
      "FilterCondition",
      "HyperlinkTarget",
    ],
  },
  chart: {
    source: "packages/core/src/types/chart.ts",
    dependencies: ["cell", "coordinates"],
    exports: [
      "ChartAnchor",
      "ChartAxis",
      "ChartCategoryLevel",
      "ChartChangeEvent",
      "ChartChangeListener",
      "ChartColor",
      "ChartColors",
      "ChartDash",
      "ChartDataLabels",
      "ChartDataTable",
      "ChartDefinition",
      "ChartKind",
      "ChartLabelPosition",
      "ChartLine",
      "ChartLineCap",
      "ChartLineCompound",
      "ChartLineJoin",
      "ChartLiteral",
      "ChartMarker",
      "ChartMarkerSymbol",
      "ChartPivotSeries",
      "ChartRange",
      "ChartRef",
      "ChartSeries",
      "ChartSeriesFormat",
      "ChartSeriesView",
      "ChartShape",
      "ChartSource",
      "ChartText",
      "ChartView",
      "ChartViewProvider",
      "ChartRenderer",
      "ChartEdgeReserve",
      "MountedChart",
      "ReadonlyChartDefinition",
    ],
  },
  slicer: {
    source: "packages/core/src/types/slicer.ts",
    dependencies: ["chart"],
    exports: ["SheetSlicer", "Slicer", "SlicerItemsWithNoData", "Timeline", "TimelineLevel"],
  },
  picture: {
    source: "packages/core/src/types/picture.ts",
    dependencies: ["coordinates"],
    exports: [
      "PictureAnchor",
      "PictureCell",
      "PictureMediaType",
      "PictureRef",
      "SheetPicture",
      "WorkbookMedia",
    ],
  },
  document: {
    source: "packages/core/src/types/document.ts",
    dependencies: [
      "cell",
      "chart",
      "coordinates",
      "dashboard",
      "data-model",
      "external-link",
      "picture",
      "pivot",
      "query",
      "slicer",
      "style",
      "table",
    ],
    exports: [
      "AddSheetInput",
      "AutoFilter",
      "CalculationSettings",
      "CellBlock",
      "CellNote",
      "CommitReason",
      "DataValidationComparison",
      "DataValidationOperand",
      "DataValidationCondition",
      "DataValidationRule",
      "DocumentOp",
      "MutationIssue",
      "MutationPolicyMode",
      "NamedRangeSnapshot",
      "PackedCellBlock",
      "ProtectedRange",
      "ProtectionRequest",
      "ProtectionResolver",
      "SheetLifecycleIssueCode",
      "SheetNameIssueCode",
      "SheetNameValidationResult",
      "RowGroup",
      "RowMetadata",
      "Sheet",
      "SheetSnapshot",
      "SheetSplit",
      "SheetVisibility",
      "SnapshotCell",
      "SpillHolder",
      "SpillHolderChange",
      "SortKey",
      "ValidationErrorStyle",
      "ValidationPolicy",
      "Workbook",
      "WorkbookFont",
      "WorkbookSnapshot",
      "WorkbookThemeColors",
      "XlsxSourceDataModel",
      "XlsxSourceDefinedName",
      "XlsxSourceDependency",
      "XlsxSourceGraph",
      "XlsxSourceLinks",
      "XlsxSourceModelRelationship",
      "XlsxSourceModelTable",
      "XlsxSourcePart",
      "XlsxSourceSnapshot",
      "XlsxUnsupportedQuery",
    ],
  },
  transaction: {
    source: "packages/core/src/types/transaction.ts",
    dependencies: ["cell", "coordinates", "document", "style"],
    exports: [
      "ApplyTransactionResult",
      "CellChange",
      "ChangeEvent",
      "CommitJournal",
      "CommittedTransaction",
      "GridTransaction",
      "OperationSource",
      "PendingCommit",
      "PersistenceAdapter",
      "PersistenceBatchCommitRequest",
      "PersistenceCommitRequest",
      "PersistenceCommitResponse",
      "RemoteOperationOptions",
      "RemoteOperationSource",
      "RestoreProvenance",
      "SyncMutationRecord",
      "SyncMutationStatus",
      "Transaction",
      "TransactionApplicationOptions",
      "TransactionResourceLimits",
      "VersionedOperation",
      "VersionBatchMember",
    ],
  },
  data: {
    source: "packages/core/src/types/data.ts",
    dependencies: ["cell", "coordinates", "style"],
    exports: [
      "AggregateOp",
      "ColumnarData",
      "DataCell",
      "DataColumnType",
      "DataColumnTypes",
      "DataSource",
      "DataSourceCapabilities",
      "DataSourceColumnBand",
      "DataSourceErrorEvent",
      "DataSourcePage",
      "DataSourceRequest",
      "DataSourceStorageOptions",
      "RowData",
    ],
  },
  store: {
    source: "packages/core/src/types/store.ts",
    dependencies: [
      "cell",
      "chart",
      "coordinates",
      "document",
      "painted-style",
      "style",
      "transaction",
    ],
    exports: [
      "CellLoadState",
      "ClipboardWindowView",
      "ChartRendererFactory",
      "ChartViewProviderFactory",
      "PagedStoreStats",
      "QueryCapability",
      "ResolvedCell",
      "Store",
      "TransientResourcePeak",
      "PaintedWindow",
      "VisibleWindowView",
      "WindowNumbers",
    ],
  },
  render: {
    source: "packages/core/src/types/render.ts",
    dependencies: ["cell", "painted-style", "store"],
    exports: [
      "CellPaintContext",
      "CellRenderer",
      "FilterHeaderSpan",
      "PanePaint",
      "Renderer",
      "RenderLayout",
      "RowChecks",
      "Theme",
      "Viewport",
    ],
  },
  problem: {
    source: "packages/core/src/types/problem.ts",
    dependencies: [],
    exports: ["Problem", "ProblemCode"],
  },
  csv: {
    source: "packages/core/src/types/csv.ts",
    dependencies: ["coordinates", "problem"],
    exports: [
      "CsvColumn",
      "CsvColumnType",
      "CsvEncoding",
      "CsvExport",
      "CsvExportOptions",
      "CsvExportReport",
      "CsvLimits",
      "CsvPreview",
      "CsvPreviewOptions",
      "CsvProgress",
      "CsvReadOptions",
      "CsvReadReport",
      "CsvSource",
    ],
  },
  xlsx: {
    source: "packages/core/src/types/xlsx.ts",
    dependencies: [
      "cell",
      "chart",
      "coordinates",
      "dashboard",
      "data",
      "data-model",
      "document",
      "query",
      "store",
    ],
    exports: [
      "XlsxFormulaValueExport",
      "XlsxModelStoreReader",
      "XlsxResourceLimits",
      "XlsxSpillExport",
      "XlsxTableExportBackend",
      "XlsxTableImportBackend",
      "XlsxWorkbookBackend",
      "XlsxWorkbookExportContext",
      "XlsxWorkbookOptions",
      "XlsxWorkbookWarning",
    ],
  },
  grid: {
    source: "packages/core/src/types/grid.ts",
    dependencies: [
      "cell",
      "chart",
      "coordinates",
      "csv",
      "data",
      "document",
      "notice",
      "painted-style",
      "picture",
      "pivot",
      "problem",
      "render",
      "slicer",
      "store",
      "style",
      "transaction",
      "view-state",
      "xlsx",
    ],
    exports: [
      "BorderPreset",
      "CellEditor",
      "CellEditorContext",
      "CellEditorInstance",
      "CellEditorNavigation",
      "CellEditorRect",
      "CellInputSnapshot",
      "CellMode",
      "ClipboardOutcome",
      "CommandFlags",
      "ContextMenuActionName",
      "ContextMenuContext",
      "ContextMenuItem",
      "GridCommandName",
      "GridCommandState",
      "GridCommandStateChangeEvent",
      "ContextMenuItems",
      "DatePickerOptions",
      "FormatCellsTab",
      "Grid",
      "GridActions",
      "GridPresentation",
      "GridConfig",
      "GridEvents",
      "GridPanel",
      "IconOverrides",
      "InsertPictureOptions",
      "InsertPictureResult",
      "KeyBindings",
      "KeyboardAction",
      "KeyboardOptions",
      "KeyboardSettingsOptions",
      "KeyShortcut",
      "PasteSpecialKind",
      "PasteSpecialOperation",
      "PasteSpecialOptions",
      "ReplaceChange",
      "ReplacePreview",
      "ReplaceResult",
      "RibbonConfig",
      "RibbonMode",
      "RowSelectionChange",
      "RowSelectionOptions",
      "SearchOptions",
      "SheetLifecycleResult",
      "SearchResult",
      "SelectionSummary",
      "ToolbarActionName",
      "ToolbarIcon",
      "ToolbarItem",
      "WorkbookSource",
    ],
  },
  "grid-start": {
    source: "packages/core/src/types/grid-start.ts",
    dependencies: ["addon", "data", "document", "grid", "notice", "render", "store", "transaction"],
    exports: [
      "CreateGridOptions",
      "EngineOptions",
      "GridOptions",
      "GridSettings",
      "GridStartOptions",
      "SheetwriteAddonSettings",
    ],
  },
  notice: {
    source: "packages/core/src/types/notice.ts",
    dependencies: [],
    exports: [
      "Notice",
      "NoticeAction",
      "NoticeKind",
      "NoticeOptions",
      "ProgressOptions",
      "ProgressPresentation",
      "ProgressTask",
    ],
  },
  "view-state": {
    source: "packages/core/src/types/view-state.ts",
    dependencies: ["coordinates"],
    exports: ["GridViewState", "ScrollPosition", "SheetViewState"],
  },
  "formula-suggestion": {
    source: "packages/core/src/types/formula-suggestion.ts",
    dependencies: ["cell", "coordinates", "document"],
    exports: [
      "FormulaEdit",
      "FormulaSheetReads",
      "FormulaSuggester",
      "FormulaSuggestion",
      "FormulaSuggestionSession",
    ],
  },
  addon: {
    source: "packages/core/src/types/addon.ts",
    dependencies: ["formula-suggestion", "grid", "query", "store", "xlsx"],
    exports: [
      "SheetwriteAddon",
      "SheetwriteAddonContext",
      "SheetwriteAddonGridContext",
      "SheetwriteChartParts",
      "SheetwriteXlsxParts",
    ],
  },
};

const TYPE_DOMAIN_BY_SOURCE: Readonly<Record<string, string>> = Object.fromEntries(
  Object.entries(PUBLIC_TYPE_DOMAINS).map(([name, domain]) => [domain.source, name]),
);
const TYPE_FACADE_IMPORTERS: Readonly<Record<string, true>> = {
  "packages/core/src/adapter.ts": true,
  "packages/core/src/index.ts": true,
};

export function analyzeImportGraph(files: ReadonlyMap<string, string>): ImportGraphIssue[] {
  const normalized_files = new Map<string, string>();
  for (const [file, source] of files) normalized_files.set(to_posix(normalize(file)), source);

  const graph = new Map<string, string[]>();
  const issues: ImportGraphIssue[] = [];
  for (const [file, source] of normalized_files) {
    const base = file.slice(file.lastIndexOf("/") + 1);
    if (/^(?:utils|helpers)\.ts$/.test(base)) {
      issues.push({
        kind: "generic-module",
        message: `${file}: generic helper modules are forbidden`,
      });
    }

    const imports = static_imports(source)
      .filter((specifier) => specifier.startsWith("."))
      .map((specifier) => resolve_import(file, specifier, normalized_files))
      .filter((target): target is string => target !== null);
    graph.set(file, imports);

    if (
      file.includes("/store/") &&
      imports.some((target) => target.endsWith("/store.ts") && !target.endsWith("/types/store.ts"))
    ) {
      issues.push({
        kind: "leaf-facade",
        message: `${file}: store collaborators must not import store.ts`,
      });
    }

    if (imports.includes("packages/core/src/types.ts") && TYPE_FACADE_IMPORTERS[file] !== true) {
      issues.push({
        kind: "type-barrel",
        message: `${file}: internal modules must import exact type-domain owners`,
      });
    }

    const type_domain_name = TYPE_DOMAIN_BY_SOURCE[file];
    const type_domain =
      type_domain_name === undefined ? undefined : PUBLIC_TYPE_DOMAINS[type_domain_name];
    if (type_domain !== undefined) {
      const allowed_dependencies = new Set(type_domain.dependencies);
      for (const target of imports) {
        const dependency_name = TYPE_DOMAIN_BY_SOURCE[target];
        if (dependency_name !== undefined && !allowed_dependencies.has(dependency_name)) {
          issues.push({
            kind: "type-edge",
            message: `${file}: disallowed type-domain dependency ${dependency_name}`,
          });
        }
      }
    }

    if (file.includes("/store/") && STORE_EDGES[base]) {
      const owner_dir = dirname(file);
      const allowed = new Set(
        STORE_EDGES[base].map((target) =>
          to_posix(
            normalize(target.startsWith("../") ? join(owner_dir, target) : join(owner_dir, target)),
          ),
        ),
      );
      for (const target of imports) {
        if (!allowed.has(target)) {
          issues.push({
            kind: "store-edge",
            message: `${file}: disallowed store dependency ${target}`,
          });
        }
      }
    }
  }

  const expected_owner_by_symbol = new Map<string, string>();
  const declared_owners = new Map<string, string[]>();
  for (const domain of Object.values(PUBLIC_TYPE_DOMAINS)) {
    for (const name of domain.exports) expected_owner_by_symbol.set(name, domain.source);
    const source = normalized_files.get(domain.source);
    if (source === undefined) continue;
    for (const match of source.matchAll(
      /\bexport\s+(?:declare\s+)?(?:interface|type)\s+([A-Za-z_$][\w$]*)/g,
    )) {
      const name = match[1]!;
      const owners = declared_owners.get(name) ?? [];
      owners.push(domain.source);
      declared_owners.set(name, owners);
    }
  }

  if (
    [...Object.values(PUBLIC_TYPE_DOMAINS)].some((domain) => normalized_files.has(domain.source))
  ) {
    for (const [name, expected_owner] of expected_owner_by_symbol) {
      const owners = declared_owners.get(name) ?? [];
      if (owners.length !== 1 || owners[0] !== expected_owner) {
        issues.push({
          kind: "type-owner",
          message: `${name}: expected one owner ${expected_owner}; found ${owners.join(", ") || "none"}`,
        });
      }
    }
    for (const [name, owners] of declared_owners) {
      if (expected_owner_by_symbol.has(name)) continue;
      issues.push({
        kind: "type-owner",
        message: `${name}: undeclared public type owner ${owners.join(", ")}`,
      });
    }

    const facade = normalized_files.get("packages/core/src/types.ts");
    if (facade === undefined) {
      issues.push({ kind: "type-owner", message: "packages/core/src/types.ts: missing facade" });
    } else {
      const facade_targets = static_imports(facade)
        .map((specifier) =>
          resolve_import("packages/core/src/types.ts", specifier, normalized_files),
        )
        .filter((target): target is string => target !== null)
        .sort();
      const expected_targets = Object.values(PUBLIC_TYPE_DOMAINS)
        .map((domain) => domain.source)
        .sort();
      if (JSON.stringify(facade_targets) !== JSON.stringify(expected_targets)) {
        issues.push({
          kind: "type-owner",
          message:
            "packages/core/src/types.ts: facade must re-export every type domain exactly once",
        });
      }
      if (/\bexport\s+(?!type\s+\*)/.test(facade)) {
        issues.push({
          kind: "type-owner",
          message: "packages/core/src/types.ts: facade may only contain type-star re-exports",
        });
      }
    }
  }

  const state = new Map<string, 0 | 1 | 2>();
  const stack: string[] = [];
  const reported = new Set<string>();
  const visit = (file: string): void => {
    state.set(file, 1);
    stack.push(file);
    for (const target of graph.get(file) ?? []) {
      if (!graph.has(target)) continue;
      if (state.get(target) === 1) {
        const start = stack.indexOf(target);
        const cycle = [...stack.slice(start), target];
        const key = canonical_cycle(cycle);
        if (!reported.has(key)) {
          reported.add(key);
          issues.push({ kind: "cycle", message: `import cycle: ${cycle.join(" -> ")}` });
        }
      } else if (state.get(target) !== 2) {
        visit(target);
      }
    }
    stack.pop();
    state.set(file, 2);
  };

  for (const file of graph.keys()) if (!state.has(file)) visit(file);
  issues.push(...dom_free_issues(normalized_files));
  return issues;
}

/**
 * Walks the value imports from each DOM-free entry and reports every reached file that
 * uses the DOM and is not a listed exception, with the import path that reaches it.
 */
function dom_free_issues(files: ReadonlyMap<string, string>): ImportGraphIssue[] {
  const entries = [...files.keys()].filter(
    (file) =>
      DOM_FREE_ENTRIES[file] === true || DOM_FREE_FOLDERS.some((folder) => file.startsWith(folder)),
  );
  if (entries.length === 0) return [];

  const issues: ImportGraphIssue[] = [];
  const reached_parent = new Map<string, string | null>();
  for (const entry of entries) if (!reached_parent.has(entry)) reached_parent.set(entry, null);
  const queue = [...reached_parent.keys()];
  for (let index = 0; index < queue.length; index++) {
    const file = queue[index] ?? "";
    for (const specifier of value_imports(files.get(file) ?? "")) {
      if (!specifier.startsWith(".")) continue;
      const target = resolve_import(file, specifier, files);
      if (target === null || reached_parent.has(target)) continue;
      reached_parent.set(target, file);
      queue.push(target);
    }
  }

  const dom_users = new Set<string>();
  for (const file of queue) {
    const use = dom_use(files.get(file) ?? "");
    if (use === null) continue;
    dom_users.add(file);
    if (DOM_EXCEPTIONS[file] !== undefined) continue;
    const path = [file];
    for (let parent = reached_parent.get(file); parent; parent = reached_parent.get(parent)) {
      path.unshift(parent);
    }
    issues.push({
      kind: "dom",
      message: `${file}: uses the DOM (${use}) and is loaded by a DOM-free entry: ${path.join(" -> ")}`,
    });
  }
  for (const file of Object.keys(DOM_EXCEPTIONS)) {
    if (dom_users.has(file)) continue;
    issues.push({
      kind: "dom-exception",
      message: `${file}: listed in DOM_EXCEPTIONS but no DOM-free entry loads a DOM use there; remove it`,
    });
  }
  return issues;
}

/** The first run-time DOM use in a source file, or null. Comments and string text are skipped. */
function dom_use(source: string): string | null {
  const code = mask_comments_and_strings(source);
  const locals = new Set([...code.matchAll(LOCAL_DOM_NAME)].map((match) => match[1]));
  for (const match of code.matchAll(DOM_USE)) {
    const object = match.groups?.object;
    if (object !== undefined && match.groups?.global === undefined && locals.has(object)) continue;
    return match[0].replace(/\s+/g, " ");
  }
  return null;
}

/** Replaces comments, string text and regular expression literals with spaces, keeping template substitutions. */
function mask_comments_and_strings(source: string): string {
  let masked = "";
  let index = 0;
  const template_depths: number[] = [];
  let brace_depth = 0;
  const skip_to = (end: number): void => {
    masked += " ".repeat(end - index);
    index = end;
  };
  const string_end = (quote: string, from: number): number => {
    let at = from;
    while (at < source.length && source[at] !== quote) at += source[at] === "\\" ? 2 : 1;
    return Math.min(at + 1, source.length);
  };
  const template_end = (from: number): number => {
    let at = from;
    while (at < source.length && source[at] !== "`" && !source.startsWith("${", at)) {
      at += source[at] === "\\" ? 2 : 1;
    }
    return at;
  };
  while (index < source.length) {
    const char = source[index];
    if (source.startsWith("//", index)) {
      const end = source.indexOf("\n", index);
      skip_to(end === -1 ? source.length : end);
    } else if (source.startsWith("/*", index)) {
      const end = source.indexOf("*/", index + 2);
      skip_to(end === -1 ? source.length : end + 2);
    } else if (char === '"' || char === "'") {
      skip_to(string_end(char, index + 1));
    } else if (char === "`" || (char === "}" && template_depths.at(-1) === brace_depth)) {
      if (char === "}") template_depths.pop();
      masked += char;
      index++;
      skip_to(template_end(index));
      if (source.startsWith("${", index)) {
        masked += "${";
        index += 2;
        template_depths.push(brace_depth);
      } else if (index < source.length) {
        masked += "`";
        index++;
      }
    } else if (char === "/" && starts_regex(masked)) {
      let at = index + 1;
      let in_class = false;
      while (at < source.length && source[at] !== "\n" && (in_class || source[at] !== "/")) {
        if (source[at] === "[") in_class = true;
        else if (source[at] === "]") in_class = false;
        at += source[at] === "\\" ? 2 : 1;
      }
      skip_to(Math.min(at + 1, source.length));
    } else {
      if (char === "{") brace_depth++;
      else if (char === "}") brace_depth--;
      masked += char;
      index++;
    }
  }
  return masked;
}

/** Whether a `/` after this code starts a regular expression literal, not a division. */
function starts_regex(code_before: string): boolean {
  const before = code_before.trimEnd();
  if (before === "") return true;
  if (/(?:^|[^\w$])(?:return|typeof|case|in|of|void|throw|delete|yield|await)$/.test(before)) {
    return true;
  }
  return /[(,=:[!&|?{};+\-*%<>~^]$/.test(before);
}

/** Static imports and re-exports that load the module at run time: not `import type` or `export type`. */
function value_imports(source: string): string[] {
  const imports: string[] = [];
  const declaration = /\b(?:import|export)\s+(type\s+)?(?:[^"'`;]*?\s+from\s+)?["']([^"']+)["']/g;
  for (const match of source.matchAll(declaration)) {
    if (match[1] === undefined && match[2] !== undefined) imports.push(match[2]);
  }
  return imports;
}

export async function readTypeScriptSources(root: string): Promise<Map<string, string>> {
  const absolute_root = resolve(root);
  const files = new Map<string, string>();
  const walk = async (directory: string): Promise<void> => {
    const entries = await readdir(directory, { withFileTypes: true });
    for (const entry of entries) {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.isFile() && extname(entry.name) === ".ts") {
        files.set(to_posix(relative(process.cwd(), path)), await readFile(path, "utf8"));
      }
    }
  };
  await walk(absolute_root);
  return files;
}

function static_imports(source: string): string[] {
  const imports: string[] = [];
  const declaration = /\b(?:import|export)\s+(?:type\s+)?(?:[^"'`;]*?\s+from\s+)?["']([^"']+)["']/g;
  const dynamic = /\bimport\(\s*["']([^"']+)["']\s*\)/g;
  for (const match of source.matchAll(declaration)) imports.push(match[1]!);
  for (const match of source.matchAll(dynamic)) imports.push(match[1]!);
  return imports;
}

function resolve_import(
  importer: string,
  specifier: string,
  files: ReadonlyMap<string, string>,
): string | null {
  const unresolved = to_posix(normalize(join(dirname(importer), specifier)));
  const candidates = unresolved.endsWith(".js")
    ? [`${unresolved.slice(0, -3)}.ts`]
    : [unresolved, `${unresolved}.ts`, `${unresolved}/index.ts`];
  return candidates.find((candidate) => files.has(candidate)) ?? null;
}

function canonical_cycle(cycle: readonly string[]): string {
  const nodes = cycle.slice(0, -1);
  let best = nodes.join("\0");
  for (let index = 1; index < nodes.length; index++) {
    const rotated = [...nodes.slice(index), ...nodes.slice(0, index)].join("\0");
    if (rotated < best) best = rotated;
  }
  return best;
}

function to_posix(path: string): string {
  return sep === "/" ? path : path.split(sep).join("/");
}

if (import.meta.main) {
  const files = await readTypeScriptSources("packages/core/src");
  const issues = analyzeImportGraph(files);
  if (issues.length > 0) {
    for (const issue of issues) console.error(issue.message);
    process.exitCode = 1;
  } else {
    console.log(
      `check:cycles: ${files.size} core modules are acyclic with exact store and public-type ownership, and the DOM-free entries load no DOM`,
    );
  }
}
