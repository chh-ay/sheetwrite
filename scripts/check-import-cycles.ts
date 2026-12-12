import { readdir, readFile } from "node:fs/promises";
import { dirname, extname, join, normalize, relative, resolve, sep } from "node:path";

export interface ImportGraphIssue {
  readonly kind:
    | "cycle"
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
  "engine-hidden-rows.ts": ["../types/coordinates.ts", "../types/document.ts", "sheet-registry.ts"],
  "mutation-policy.ts": [
    "../error-text.ts",
    // What each operation edits, shared with rebasing, history and the grid.
    "../operation-facts.ts",
    "../restore-block.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "../types/pivot.ts",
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
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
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
    "autofilter.ts",
    "engine-hidden-rows.ts",
    "sheet-registry.ts",
    "sort-key-arguments.ts",
    "../types/store.ts",
    "wire-tags.ts",
  ],
  "wire-tags.ts": [],
  "window-reader.ts": [
    // Reads a persisted typed error's code back from its engine slot.
    "../cell-error.ts",
    "../conditional-format.ts",
    // Colour scales, data bars, icon sets and rule formulas, loaded on demand.
    "../conditional-draw.ts",
    "../conditional-paint-loader.ts",
    "../lazy-paint.ts",
    "../errors.ts",
    "../style-dictionary.ts",
    "../utf8.ts",
    // Paints pivot labels in their source field's number format.
    "../pivot-labels.ts",
    // Shows a Show Values As share as a percentage, as Excel does.
    "../pivot-calculations.ts",
    "../types/cell.ts",
    "../types/coordinates.ts",
    "../types/document.ts",
    "../types/pivot.ts",
    "../types/store.ts",
    "pivot-status.ts",
    "sheet-registry.ts",
    "wire-tags.ts",
  ],
};

export interface PublicTypeDomain {
  readonly source: string;
  readonly dependencies: readonly string[];
  readonly exports: readonly string[];
}

/** Canonical source ownership of the public types, checked by the import checker and the public API manifest. */
export const PUBLIC_TYPE_DOMAINS: Readonly<Record<string, PublicTypeDomain>> = {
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
    dependencies: ["cell", "coordinates"],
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
    dependencies: ["cell", "chart", "coordinates", "data-model"],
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
      "PivotCalculatedField",
      "PivotCollapsed",
      "PivotDateFilter",
      "PivotDateGroupBy",
      "PivotDefinition",
      "PivotFieldGroup",
      "PivotFieldSettings",
      "PivotFieldType",
      "PivotFilter",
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
    dependencies: ["coordinates"],
    exports: [
      "CellAlign",
      "CellBorder",
      "CellBorders",
      "CellDiagonalBorder",
      "CellErrorCode",
      "CellFormat",
      "CellGradientFill",
      "CellGradientStop",
      "CellPatternStyle",
      "CellScalar",
      "CellHyperlink",
      "CellStyle",
      "CellTextRotation",
      "CellUnderline",
      "CellValue",
      "CellVerticalAlign",
      "Column",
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
    dependencies: ["coordinates"],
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
      "ChartRange",
      "ChartRef",
      "ChartSeries",
      "ChartSeriesView",
      "ChartShape",
      "ChartSource",
      "ChartText",
      "ChartView",
      "ChartViewProvider",
      "ChartRenderer",
      "MountedChart",
      "ReadonlyChartDefinition",
    ],
  },
  slicer: {
    source: "packages/core/src/types/slicer.ts",
    dependencies: ["chart"],
    exports: ["SheetSlicer", "Slicer", "SlicerItemsWithNoData", "Timeline", "TimelineLevel"],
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
      "pivot",
      "query",
      "slicer",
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
    dependencies: ["cell", "coordinates", "document"],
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
    dependencies: ["cell", "coordinates"],
    exports: [
      "AggregateOp",
      "ColumnarData",
      "DataCell",
      "DataSource",
      "DataSourceCapabilities",
      "DataSourceColumnBand",
      "DataSourcePage",
      "DataSourceRequest",
      "DataSourceStorageOptions",
      "RowData",
    ],
  },
  store: {
    source: "packages/core/src/types/store.ts",
    dependencies: ["cell", "chart", "coordinates", "document", "transaction"],
    exports: [
      "CellLoadState",
      "ClipboardWindowView",
      "ChartRendererFactory",
      "ChartViewProviderFactory",
      "PagedStoreStats",
      "QueryCapability",
      "ResolvedCell",
      "Store",
      "ResourceOwnerBytes",
      "VisibleWindowView",
    ],
  },
  render: {
    source: "packages/core/src/types/render.ts",
    dependencies: ["cell", "store"],
    exports: [
      "CellPaintContext",
      "CellRenderer",
      "FilterHeaderSpan",
      "PanePaint",
      "Renderer",
      "RenderLayout",
      "Theme",
      "Viewport",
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
      "data",
      "document",
      "pivot",
      "render",
      "slicer",
      "store",
      "transaction",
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
      "FormatCellsTab",
      "Grid",
      "GridActions",
      "GridPresentation",
      "GridConfig",
      "GridEvents",
      "GridOptions",
      "GridPanel",
      "IconOverrides",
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
      "SearchOptions",
      "SheetLifecycleResult",
      "SearchResult",
      "SelectionSummary",
      "SheetwriteAddonSettings",
      "ToolbarActionName",
      "ToolbarIcon",
      "ToolbarItem",
    ],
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
  return issues;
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
      `check:cycles: ${files.size} core modules are acyclic with exact store and public-type ownership`,
    );
  }
}
