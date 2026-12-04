import type { STORE_MEMORY_PROTOCOL_VERSION, XlsxWorkbookWarning } from "@sheetwrite/core";

export type CompatibilityArea =
  | "formula"
  | "reference"
  | "worksheet"
  | "view"
  | "style"
  | "validation"
  | "clipboard"
  | "xlsx-import"
  | "xlsx-export";

export type CompatibilityDialect =
  | "shared"
  | "excel"
  | "google-sheets"
  | "openformula"
  | "sheetwrite-extension";

export type CompatibilityStatus =
  | "supported"
  | "partial"
  | "roundtrip-only"
  | "warning"
  | "unsupported";

export type CompatibilityResultMode =
  | "evaluated"
  | "preserved"
  | "flattened"
  | "warning"
  | "unsupported";

/**
 * The page's own code for producer evidence that is recorded but has not run.
 * Every other code is one `@sheetwrite/xlsx` emits, which the docs check
 * confirms against the codec source.
 */
export const PRODUCER_EVIDENCE_WARNING = "unverified-producer-evidence";

export type CompatibilityWarningCode =
  | XlsxWorkbookWarning["code"]
  | typeof PRODUCER_EVIDENCE_WARNING;

/** Producer of the fixtures this repository writes and checks itself. */
export const SHEETWRITE_PRODUCER = "Sheetwrite";

export interface CompatibilityFixture {
  readonly id: string;
  readonly kind: "original-test" | "independent-xlsx" | "spec-xlsx" | "manifest";
  readonly path: string;
  readonly producer: string;
  /**
   * The version of an outside producer. Sheetwrite's own fixtures leave it
   * out: the docs build fills in the package version it builds.
   */
  readonly producerVersion?: string;
  readonly license: string;
  readonly provenance: string;
  readonly sha256?: string;
  readonly expected: readonly string[];
  readonly expectedWarnings: readonly string[];
}

export interface CompatibilityRecord {
  readonly id: string;
  readonly label: string;
  readonly area: CompatibilityArea;
  readonly dialect: CompatibilityDialect;
  readonly status: CompatibilityStatus;
  readonly resultMode: CompatibilityResultMode;
  readonly semantics: string;
  readonly divergence: string;
  readonly source: string;
  readonly evidence: readonly string[];
  readonly fixtureIds: readonly string[];
  readonly importBehavior: string;
  readonly exportBehavior: string;
  readonly warningCode: CompatibilityWarningCode | null;
  readonly lastVerifiedProtocolVersion: typeof STORE_MEMORY_PROTOCOL_VERSION;
}

const POI_COMMIT = "Apache POI commit 913c78891bd0cd20945b050c63abfb8c66c88009";

export const COMPATIBILITY_FIXTURES: readonly CompatibilityFixture[] = [
  {
    id: "formula-engine-vectors",
    kind: "original-test",
    path: "packages/wasm/src/tests/formulas_e2e.rs",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance:
      "Original parser, evaluator, dependency, and spill vectors maintained in this repository.",
    expected: ["operators", "quoted references", "FILTER/SORT/UNIQUE spills", "explicit errors"],
    expectedWarnings: [],
  },
  {
    id: "formula-document-vectors",
    kind: "original-test",
    path: "packages/core/test/formula-matrix.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original document, clipboard, history, snapshot, and spill lifecycle vectors.",
    expected: ["spill ownership", "copy", "history", "snapshot", "dependency invalidation"],
    expectedWarnings: [],
  },
  {
    id: "worksheet-lifecycle-vectors",
    kind: "original-test",
    path: "packages/core/test/sheet-lifecycle.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original stable-ID worksheet lifecycle and active-session export vectors.",
    expected: ["rename", "reorder", "visibility", "active fallback", "undo", "rebase"],
    expectedWarnings: [],
  },
  {
    id: "worksheet-xlsx-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/worksheet-lifecycle.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original in-memory OOXML packages authored from ECMA-376 worksheet structures.",
    expected: [
      "canonical names",
      "quoted references",
      "visibility",
      "activeTab",
      "visible-sheet invariant",
      "tab colors",
    ],
    expectedWarnings: [],
  },
  {
    id: "libreoffice-positive",
    kind: "independent-xlsx",
    path: "packages/xlsx/test/fixtures/sheetwrite-libreoffice-positive.xlsx",
    producer: "LibreOffice",
    producerVersion: "26.2.4.2 build 64a984c51f4702dbd3710b13428c673a2f1292e7",
    license: "Fixture generated from repository-owned CSV input",
    provenance:
      "Headless LibreOffice conversion; command and source checksum are recorded in fixtures/manifest.json.",
    sha256: "cb7cba1a9a804d7115f69da5730a3186b8ea343eb959eb1e8c3e7b95d9ec3a65",
    expected: ["strings", "numbers", "date-formatted numbers", "whitespace", "multiple rows"],
    expectedWarnings: [],
  },
  {
    id: "libreoffice-rich",
    kind: "independent-xlsx",
    path: "packages/xlsx/test/fixtures/libreoffice-rich.xlsx",
    producer: "LibreOffice",
    producerVersion: "26.2.4.2 build 64a984c51f4702dbd3710b13428c673a2f1292e7",
    license: "Fixture generated from repository-owned UNO script",
    provenance:
      "Produced independently through LibreOffice UNO; generator checksum is recorded in fixtures/manifest.json.",
    sha256: "75fb643cafcbe660caaff5062423403a592fc483d3dedf8e76ad9b3a006883c2",
    expected: [
      "formulas",
      "styles",
      "merges",
      "validation",
      "notes",
      "freeze panes",
      "named range",
      "hidden worksheet",
    ],
    expectedWarnings: ["rich-text: comment formatting was flattened"],
  },
  {
    id: "ecma-shared-formula",
    kind: "spec-xlsx",
    path: "packages/xlsx/test/fixtures/shared-formula.xlsx",
    producer: "Hand-authored ECMA-376 package",
    producerVersion: "fflate 0.8.3",
    license: "MIT",
    provenance:
      "Implementation-neutral shared-formula master/slave XML; generator checksum is recorded in fixtures/manifest.json.",
    sha256: "330da901b938e598948c13e8f1e0530b4691a67c4c23c4841c866d9bd74468a5",
    expected: ["shared formula master", "two translated slaves"],
    expectedWarnings: [],
  },
  {
    id: "excel-chart-sample",
    kind: "independent-xlsx",
    path: "packages/xlsx/test/fixtures/preserve-WithChart.xlsx",
    producer: "Apache POI test data; docProps/app.xml names Microsoft Excel",
    producerVersion: `AppVersion 12.0000; ${POI_COMMIT}`,
    license: "Apache-2.0; upstream path and notice in fixtures/preserve-corpus.json",
    provenance:
      "Upstream test-data/spreadsheet/WithChart.xlsx, committed unchanged with its upstream SHA-256.",
    sha256: "51f27aabf7417f5aaa0542857b6bb56a92d4afbabdc5c63f084c06f92b67429d",
    expected: ["line chart with two series", "drawing anchor", "chart kept through a cell edit"],
    expectedWarnings: ["no chart warning when saved after a cell edit"],
  },
  {
    id: "excel-pivot-sample",
    kind: "independent-xlsx",
    path: "packages/xlsx/test/fixtures/preserve-ExcelPivotTableSample.xlsx",
    producer: "Apache POI test data; docProps/app.xml names Microsoft Excel",
    producerVersion: `AppVersion 16.0300; ${POI_COMMIT}`,
    license: "Apache-2.0; upstream path and notice in fixtures/preserve-corpus.json",
    provenance:
      "Upstream test-data/spreadsheet/ExcelPivotTableSample.xlsx, committed unchanged with its upstream SHA-256.",
    sha256: "f0ef1d61c9f3d8b27b18a876b8e24676314c6450ed64a725a7bfaa603fdd67e3",
    expected: ["range and table pivots", "hidden items", "page fields", "saved pivot output"],
    expectedWarnings: ["no pivot warning on import"],
  },
  {
    id: "excel-preservation-corpus",
    kind: "manifest",
    path: "packages/xlsx/test/fixtures/preserve-corpus.json",
    producer: "Apache POI test data; docProps/app.xml names Microsoft Excel or no producer",
    producerVersion: POI_COMMIT,
    license: "Apache-2.0 with the upstream notice recorded in the manifest",
    provenance:
      "Six committed upstream workbooks, each with its upstream path and SHA-256; the preservation tests check each digest before use.",
    expected: [
      "charts",
      "pivot caches",
      "images",
      "VBA",
      "customXml",
      "XML maps",
      "a slicer over a kept pivot",
      "a query table",
    ],
    expectedWarnings: [
      "edited charts, pivots, and the slicers over them kept as parts are dropped with a warning",
    ],
  },
  {
    id: "xlsx-conformance-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/external-conformance.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT with pinned upstream vector attribution in external-case-mapping.json",
    provenance:
      "Retyped implementation-neutral OOXML vectors; no upstream workbook bytes are redistributed.",
    expected: [
      "font flags and underlines",
      "borders and fills",
      "merges",
      "validation warnings",
      "notes",
      "frozen panes",
      "defined names",
    ],
    expectedWarnings: ["exact structured format-loss and unsupported-feature warnings"],
  },
  {
    id: "ooxml-fidelity-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/ooxml-fidelity.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT; original vectors derived from ECMA-376 5th edition",
    provenance:
      "Original raw OOXML packages for names, slicer and timeline parts, validation, links, and AutoFilter.",
    expected: [
      "defined-name formulas",
      "#N/A slicer and timeline names",
      "a kept table slicer",
      "every Data Validation type",
      "external link saved values",
      "worksheet AutoFilter",
    ],
    expectedWarnings: [
      "exact validation-loss and external-formula warnings",
      "unsupported-feature naming a dropped timeline, and for refused names",
    ],
  },
  {
    id: "workbook-table-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/workbook-table.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT; original vectors derived from ECMA-376 5th edition",
    provenance:
      "Original minimal OOXML table packages with ECMA-376 clause URLs and archive checksums; no producer test suite is copied.",
    expected: [
      "stable table and column IDs",
      "structured references",
      "native table parts",
      "table AutoFilter and sort state",
      "calculated-column and totals rules",
    ],
    expectedWarnings: ["exact unsupported table feature warnings"],
  },
  {
    id: "hyperlink-conditional-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/hyperlink-conditional.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT; original vectors derived from ECMA-376 5th edition",
    provenance:
      "Original minimal OPC/SpreadsheetML vectors with ECMA-376 clause URLs and archive checksums.",
    expected: [
      "HTTPS and mailto links",
      "stable internal links",
      "bounded conditional formats",
      "round-trip style and stop precedence",
    ],
    expectedWarnings: ["unsafe hyperlink and unsupported conditional-format warnings"],
  },
  {
    id: "dynamic-array-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/dynamic-array.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original OOXML packages with Excel's dynamic-array cell metadata.",
    expected: [
      "cm=1 array formulas",
      "spill range and cached values",
      "spills read back",
      "legacy formulas read with @",
    ],
    expectedWarnings: [
      "legacy array formulas read as spills, and data tables kept as their values, with warnings",
    ],
  },
  {
    id: "chart-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/chart.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original DrawingML chart packages and the committed Excel chart sample.",
    expected: ["seven chart kinds", "series ranges", "titles and axes", "legends", "anchors"],
    expectedWarnings: [],
  },
  {
    id: "pivot-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/pivot.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original pivot packages and the committed Excel pivot sample.",
    expected: ["pivot definitions", "saved output", "pivot table and cache parts", "value formats"],
    expectedWarnings: ["pivots OOXML cannot express stay in Sheetwrite metadata with a warning"],
  },
  {
    id: "autofilter-sort-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/autofilter.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original worksheet AutoFilter packages, and Excel-shaped filter XML.",
    expected: ["value lists", "custom conditions", "dynamic date filters", "_FilterDatabase"],
    expectedWarnings: ["a repeated column filter or an unknown operator is dropped"],
  },
  {
    id: "sort-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/sort-round-trip.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original sort round trips through XLSX.",
    expected: ["in-place sort", "view sort with sortState", "table sortState", "kept sortState"],
    expectedWarnings: [],
  },
  {
    id: "query-model-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/data-model.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance:
      "Original data model, measure, and Power Query packages, including an Excel-shaped x15:dataModel.",
    expected: ["relationships", "measures", "model pivots", "DataMashup", "query tables"],
    expectedWarnings: ["query-loss for M members; unsupported-feature for other relationships"],
  },
  {
    id: "dashboard-vectors",
    kind: "original-test",
    path: "packages/xlsx/test/dashboard.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original dashboard exports with core's computed item values.",
    expected: ["pivot, slicer, and KPI values as cells", "a native chart", "dashboard reopened"],
    expectedWarnings: ["dashboards are static in Excel"],
  },
  {
    id: "external-producer-manifest",
    kind: "manifest",
    path: "packages/xlsx/test/fixtures/external-corpus.json",
    producer: "Apache POI test fixtures and public Google Sheets export",
    producerVersion: POI_COMMIT,
    license: "Apache-2.0 for POI fixture metadata; Google workbook is not redistributed",
    provenance:
      "Pinned producer/version/checksum records; byte execution is scheduled or supplied through SHEETWRITE_EXTERNAL_XLSX_DIR.",
    expected: [
      "five Excel-family records",
      "one Google Sheets record",
      "explicit unverified features",
    ],
    expectedWarnings: ["producer claims remain partial until checksum-locked bytes execute"],
  },
  {
    id: "excel-checks-pending",
    kind: "manifest",
    path: "docs/contributing/excel-checks/README.md",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance:
      "Input files and steps for behavior only desktop Excel can confirm; scripts/excel-checks-workbook.ts writes them as one workbook.",
    expected: ["sort", "data model", "Power Query", "external links", "dashboards", "charts"],
    expectedWarnings: ["no Excel result has been recorded for any check"],
  },
  {
    id: "clipboard-vectors",
    kind: "original-test",
    path: "packages/core/test/clipboard.test.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Original clipboard and delimited-text security/round-trip vectors.",
    expected: ["plain text", "HTML", "formulas", "refs", "styles", "injection neutralization"],
    expectedWarnings: [],
  },
  {
    id: "interop-browser-contract",
    kind: "original-test",
    path: "test/browser/showcase-interoperability.spec.ts",
    producer: SHEETWRITE_PRODUCER,
    license: "MIT",
    provenance: "Real-browser contract over the optional XLSX package and public Grid APIs.",
    expected: ["fixture import", "round trip", "warnings", "limits", "package isolation"],
    expectedWarnings: ["unsupported behavior remains visible"],
  },
] as const;

export const COMPATIBILITY_INVENTORY: readonly CompatibilityRecord[] = [
  {
    id: "formula.portable-operators",
    label: "Portable arithmetic, comparison, concatenation, and percent operators",
    area: "formula",
    dialect: "shared",
    status: "supported",
    resultMode: "evaluated",
    semantics:
      "Parses and evaluates +, -, *, /, ^, &, comparisons, unary signs, and postfix percent with deterministic coercion and errors.",
    divergence:
      "This is a declared portable subset, not every Excel, Sheets, or OpenFormula coercion edge.",
    source:
      "https://docs.oasis-open.org/office/OpenDocument/v1.3/os/part4-formula/OpenDocument-v1.3-os-part4-formula.html",
    evidence: [
      "packages/wasm/src/tests/formulas_e2e.rs",
      "packages/core/test/formula-matrix.test.ts",
    ],
    fixtureIds: ["formula-engine-vectors", "formula-document-vectors"],
    importBehavior:
      "Formula source is preserved and evaluated when every token is in the portable subset.",
    exportBehavior: "Canonical formula source is emitted to XLSX without cached-value fabrication.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "formula.dynamic-arrays",
    label: "Dynamic arrays and spill ranges",
    area: "formula",
    dialect: "shared",
    status: "partial",
    resultMode: "evaluated",
    semantics:
      "FILTER, SORT, UNIQUE, TRANSPOSE, SEQUENCE, TAKE, DROP, CHOOSECOLS, CHOOSEROWS, direct range arrays, array constants, spill references (A1#), spill ownership, resizing, obstruction, read order between spills, history, and dependency invalidation are evaluated. The implicit-intersection operator (@) reads one value: a range's cell in the formula's row or column, or an array's top-left value. The full engine adds SORTBY, VSTACK, HSTACK, TOCOL, WRAPROWS, EXPAND, GROUPBY, PIVOTBY, and the LAMBDA array helpers.",
    divergence:
      "The functions only the full engine (@sheetwrite/formulas) evaluates return #NAME? in the default engine. A legacy formula that reads a defined name of several cells gets no @ on import, so it spills where Excel returns one value. The space intersection operator between references is supported.",
    source:
      "https://support.microsoft.com/en-us/office/dynamic-array-formulas-and-spilled-array-behavior-205c6b06-03ba-4151-89a1-87a7eb36e531",
    evidence: [
      "packages/wasm/src/tests/spill.rs",
      "packages/wasm/src/tests/reference_operators.rs",
      "packages/wasm/src/formula_xlsx.rs",
      "packages/core/test/formula-matrix.test.ts",
      "packages/xlsx/test/dynamic-array.test.ts",
      "packages/xlsx/test/formula-source-preservation.test.ts",
      "test/browser/examples.spec.ts",
    ],
    fixtureIds: ["formula-engine-vectors", "formula-document-vectors", "dynamic-array-vectors"],
    importBehavior:
      "Excel's dynamic arrays (cm with t=array) import as formulas that spill again, without the cached values of the cells they cover. Every other formula is a legacy one, which Excel reads with implicit intersection: it imports with @ where Excel shows it, such as =@A1:A10 or =@INDEX(A1:A10,B1), and _xlfn.SINGLE reads as @. A legacy array formula (Ctrl+Shift+Enter) imports as a formula that spills from its first cell, where Excel fills exactly its range, with an unsupported-feature warning when the range has more than one cell. A data-table formula keeps the values Excel saved, which do not recalculate, with an unsupported-feature warning.",
    exportBehavior:
      "A formula whose result is an array, or that reads a range as an array where Excel would intersect it, such as =SUM(A1:A3*B1:B3), is written as an Excel dynamic array with the xl/metadata.xml part; a grid export also writes the spill range and the values it shows. An @ that Excel would show anyway is left out; any other is written as _xlfn.SINGLE. AVG and POW are written as AVERAGE and POWER.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "formula.let",
    label: "Bounded lexical and lazy LET bindings",
    area: "formula",
    dialect: "excel",
    status: "supported",
    resultMode: "evaluated",
    semantics:
      "LET evaluates lexical, case-insensitive bindings lazily; inner bindings shadow outer bindings, and unused reads, errors, and volatility do not become dependencies.",
    divergence:
      "At most 126 bindings and 16,384 expanded AST nodes are admitted; LET does not define or execute reusable functions.",
    source:
      "https://support.microsoft.com/en-us/office/let-function-34842dd8-b92b-4d3f-b325-b8b8f9908999",
    evidence: [
      "packages/wasm/src/tests/formulas_e2e.rs",
      "docs/src/content/docs/features/formulas/authoring-and-references.md",
    ],
    fixtureIds: ["formula-engine-vectors"],
    importBehavior:
      "Recognized LET source evaluates within the bounded lexical subset; invalid names, arity, or resource expansion return explicit formula errors.",
    exportBehavior:
      "The exact formula source is preserved and emitted without a fabricated cached result.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "formula.let-lambda",
    label: "LAMBDA and its array helpers",
    area: "formula",
    dialect: "excel",
    status: "partial",
    resultMode: "evaluated",
    semantics:
      "Both engines evaluate plain defined-name formulas, including relative references and sheet scope. The full engine also evaluates named LAMBDAs, immediate calls, LET-bound functions, ISOMITTED, and the MAP, REDUCE, SCAN, BYROW, BYCOL, and MAKEARRAY helpers.",
    divergence:
      "LAMBDA calls require the full engine (@sheetwrite/formulas); the default engine stores the definitions but returns #NAME?. Calls nest at most 64 deep (#NUM! beyond that), unlike Excel's parameter-dependent recursion allowance. An uncalled LAMBDA returns #CALC!. No JavaScript execution fallback is provided.",
    source:
      "https://support.microsoft.com/en-us/office/lambda-function-bd212d27-1cd1-4321-a34a-ccbf254b8b67",
    evidence: [
      "packages/wasm/src/eval/analysis/lambda.rs",
      "packages/wasm/src/named_formula_tests.rs",
      "packages/xlsx/test/ooxml-fidelity.test.ts",
      "packages/core/test/side-panel.test.ts",
      "docs/src/content/docs/features/formulas/analysis-formulas.md",
    ],
    fixtureIds: ["formula-engine-vectors", "ooxml-fidelity-vectors"],
    importBehavior:
      "Native defined-name formulas are retained. Future-function and LAMBDA parameter prefixes are removed by the engine. Named LAMBDA source evaluates only with the full engine.",
    exportBehavior:
      "Native definedName elements keep formula names and scope, with Excel future-function and LAMBDA parameter prefixes and no fabricated cached result.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "reference.cross-sheet-stable-id",
    label: "Quoted cross-sheet and 3-D references through stable worksheet identity",
    area: "reference",
    dialect: "shared",
    status: "supported",
    resultMode: "evaluated",
    semantics:
      "Cross-sheet references resolve by stable sheet handle and survive rename and reorder with canonical quoting. 3-D references such as Jan:Mar!A1 span the sheets between the endpoints in tab order and follow sheet insert, move, rename and delete.",
    divergence:
      "Tests check 3-D references in SUM, COUNT, MAX and AVERAGE, and #VALUE! for a 3-D reference anywhere else, such as VLOOKUP or a bare reference. The engine also admits them in the other aggregate functions Excel lets read them; those functions have no 3-D test. References to other workbooks are a separate record.",
    source: "https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/",
    evidence: [
      "packages/wasm/src/tests/reference_operators.rs",
      "packages/xlsx/test/worksheet-lifecycle.test.ts",
      "packages/xlsx/test/formula-source-preservation.test.ts",
    ],
    fixtureIds: ["formula-engine-vectors", "worksheet-xlsx-vectors"],
    importBehavior: "Native same-workbook references map to stable worksheet IDs.",
    exportBehavior:
      "References are rendered using the current canonical sheet name and quoting rules.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "reference.external-workbook-links",
    label: "Linked workbooks (external references and Edit Links)",
    area: "reference",
    dialect: "excel",
    status: "partial",
    resultMode: "evaluated",
    semantics:
      "Excel external link parts import as the saved values of each linked workbook. Formulas such as '[1]Annual Plan'!C10 stay live as '[Budget 2024.xlsx]Annual Plan'!C10 and read those values in both engines, and so do formulas that use a defined name of the link. Update Values, Change Source and Break Link work on the saved values.",
    divergence:
      "Sheetwrite never opens a linked file: values come from the saved cache or from a host resolver. A formula that names another workbook without a link part is neutralized as inert text, with external-relationship and external-formula warnings. Excel has not opened a Sheetwrite-written link file yet (Excel checks external-links and external-link-added are pending).",
    source: "https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/",
    evidence: [
      "packages/xlsx/test/ooxml-fidelity.test.ts",
      "packages/core/test/external-link.test.ts",
      "packages/core/test/external-link-commands.test.ts",
    ],
    fixtureIds: ["ooxml-fidelity-vectors", "excel-checks-pending"],
    importBehavior:
      "Link parts become workbook.externalLinks with each linked sheet's saved cells and defined names; [n] references are rewritten to the workbook's file name.",
    exportBehavior:
      "Formulas are written back in the [n] form. An unchanged link part is written byte for byte, and a changed link is written from its saved values.",
    warningCode: "external-formula",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "worksheet.lifecycle",
    label: "Create, rename, reorder, hide, unhide, remove, tab color, and active fallback",
    area: "worksheet",
    dialect: "shared",
    status: "supported",
    resultMode: "evaluated",
    semantics:
      "Stable IDs, canonical names, ordinary visibility, tab colors, active fallback, history, rebase, persistence, and session export share one lifecycle.",
    divergence: "veryHidden is host-managed and cannot be revealed through the stock tab strip.",
    source: "https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/",
    evidence: [
      "packages/core/test/sheet-lifecycle.test.ts",
      "packages/xlsx/test/worksheet-lifecycle.test.ts",
      "test/browser/vue-workbench.spec.ts",
    ],
    fixtureIds: ["worksheet-lifecycle-vectors", "worksheet-xlsx-vectors"],
    importBehavior:
      "Valid names, visibility, and tab colors are retained; invalid all-hidden workbooks fail or select a visible fallback as specified. A sheet inserted by another application before a known sheet gets its own identity.",
    exportBehavior:
      "Current Grid active state, ordinary visibility, and tab colors are emitted without mutating shared navigation history.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "worksheet.very-hidden",
    label: "veryHidden worksheet preservation",
    area: "worksheet",
    dialect: "excel",
    status: "roundtrip-only",
    resultMode: "preserved",
    semantics:
      "veryHidden metadata remains formula-addressable and survives snapshot/XLSX round trips.",
    divergence: "Stock worksheet tabs intentionally do not expose or unhide it.",
    source: "https://learn.microsoft.com/en-us/office/vba/api/excel.xlsheetvisibility",
    evidence: [
      "packages/xlsx/test/worksheet-lifecycle.test.ts",
      "packages/core/test/sheet-lifecycle.test.ts",
    ],
    fixtureIds: ["worksheet-xlsx-vectors", "worksheet-lifecycle-vectors"],
    importBehavior: "The visibility token is retained as host-only state.",
    exportBehavior: "The token is emitted when retained by the canonical workbook.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.basic-values",
    label: "Independent XLSX strings, numbers, dates, and whitespace",
    area: "xlsx-import",
    dialect: "openformula",
    status: "supported",
    resultMode: "evaluated",
    semantics:
      "A LibreOffice-produced workbook with a recorded file hash imports the declared scalar and format subset without warnings.",
    divergence: "Evidence covers this file and version, not all LibreOffice documents.",
    source: "packages/xlsx/test/fixtures/manifest.json",
    evidence: [
      "packages/xlsx/test/xlsx-import.test.ts",
      "test/browser/showcase-interoperability.spec.ts",
    ],
    fixtureIds: ["libreoffice-positive", "interop-browser-contract"],
    importBehavior: "Expected cells import with zero warnings.",
    exportBehavior: "Equivalent Sheetwrite scalar cells export through the optional XLSX package.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.rich-workbook",
    label: "Styles, merges, validation, notes, panes, names, and hidden sheets",
    area: "xlsx-import",
    dialect: "openformula",
    status: "partial",
    resultMode: "warning",
    semantics:
      "A LibreOffice-produced workbook with a recorded file hash imports formulas, styles, merges, a decimal validation, a note, frozen panes, a named range, and a hidden worksheet, with one rich-text warning. Retyped exceljs and openpyxl vectors cover font flags, borders, fills, sheet views, merges, scoped and formula defined names, and multi-author notes.",
    divergence:
      "Note text imports as plain text: its rich formatting is flattened with a rich-text warning. Double and accounting underlines, diagonal borders, and pattern and gradient fills import, export and draw; the Excel check fill-underline-look records how closely the drawing matches Excel's. Split panes, right-to-left and zoomed views, and print areas and titles import and export as Excel wrote them, but the grid does not show them yet. Threaded comments have no test, so this page makes no claim about them.",
    source: "packages/xlsx/test/fixtures/manifest.json",
    evidence: [
      "packages/xlsx/test/xlsx-import.test.ts",
      "packages/xlsx/test/ooxml-fidelity.test.ts",
      "packages/xlsx/test/external-conformance.test.ts",
      "test/browser/showcase-interoperability.spec.ts",
    ],
    fixtureIds: ["libreoffice-rich", "xlsx-conformance-vectors", "interop-browser-contract"],
    importBehavior:
      "Supported native parts become workbook data, and the hidden worksheet stays hidden; the only warning is the flattened note formatting.",
    exportBehavior:
      "Canonical supported parts export. Other parts are written back only when they are of a retained kind (see the preserved-parts record).",
    warningCode: "rich-text",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.shared-formulas",
    label: "ECMA-376 shared formula master and translated slaves",
    area: "xlsx-import",
    dialect: "excel",
    status: "supported",
    resultMode: "evaluated",
    semantics:
      "Shared formula records expand in the engine, with the copy rule paste and fill use, into canonical per-cell formula source with translated relative references.",
    divergence:
      "Export writes canonical ordinary formulas rather than promising the producer's shared-record packing. When a master does not lex, each other cell keeps the text its writer stored, or the master's, with an unsupported-feature warning.",
    source: "https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/",
    evidence: [
      "packages/xlsx/test/xlsx-import.test.ts",
      "packages/xlsx/test/ooxml-fidelity.test.ts",
    ],
    fixtureIds: ["ecma-shared-formula", "ooxml-fidelity-vectors"],
    importBehavior: "Master/slave records import as three exact formula sources.",
    exportBehavior:
      "Equivalent formulas export semantically, not byte-for-byte or record-for-record.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "validation.native-subset",
    label: "Native data validation",
    area: "validation",
    dialect: "excel",
    status: "partial",
    resultMode: "warning",
    semantics:
      "Every Data Validation type (any value, whole number, decimal, list, date, time, text length, and custom) round-trips with every comparison operator, formula sources and bounds, the in-cell dropdown flag, the error alert, and the input message.",
    divergence:
      "A rule Sheetwrite cannot hold without broadening it, a formula longer than Excel's 255 characters, and rules past 1,000 on a sheet are dropped with validation-loss warnings.",
    source: "https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/",
    evidence: [
      "packages/xlsx/test/ooxml-fidelity.test.ts",
      "packages/xlsx/test/external-conformance.test.ts",
      "packages/core/test/grid.test.ts",
    ],
    fixtureIds: ["ooxml-fidelity-vectors", "xlsx-conformance-vectors"],
    importBehavior:
      "Supported rules import; a dropped rule does not masquerade as a broader validation.",
    exportBehavior: "Rules emit native dataValidation records with their alerts and messages.",
    warningCode: "validation-loss",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "table.native-subset",
    label: "Native workbook tables and structured references",
    area: "xlsx-import",
    dialect: "excel",
    status: "partial",
    resultMode: "warning",
    semantics:
      "Stable table and column identities, body/header/totals/current-row structured references, structural rewrites, table AutoFilter and sort state, calculated-column formulas, and totals-row functions and formulas round-trip.",
    divergence:
      "A query table is written back as a query table with its kept queryTable part, so Excel can refresh it from the kept connections; Sheetwrite does not refresh it, and Excel has not opened such a file yet (Excel check query-table is pending). External-data bindings, table extensions, and non-standard calculated-column arrays stay unsupported metadata with exact warnings. A table whose name collides with a defined name is dropped with a warning.",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/core/test/workbook-table.test.ts",
      "packages/wasm/src/tests/tables.rs",
      "packages/xlsx/test/workbook-table.test.ts",
      "packages/xlsx/test/preservation.test.ts",
    ],
    fixtureIds: ["workbook-table-vectors"],
    importBehavior:
      "Native tables import with stable identities; unsupported table features emit exact warnings and are not activated.",
    exportBehavior:
      "Canonical tables emit native worksheet relationships and table parts without fabricating unsupported features.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.autofilter",
    label: "Worksheet AutoFilter",
    area: "xlsx-import",
    dialect: "excel",
    status: "partial",
    resultMode: "evaluated",
    semantics:
      "A worksheet autoFilter imports with value lists matched by shown text, one- and two-condition custom filters, dynamic date filters, and non-blank filters; rows Excel hid become filtered rows. Export writes autoFilter, the _xlnm._FilterDatabase name, and the rows the filter hides.",
    divergence:
      "Filter kinds with no Sheetwrite equivalent are dropped with an unsupported-feature warning; tests cover a repeated column filter and an unknown custom operator.",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/xlsx/test/autofilter.test.ts",
      "packages/xlsx/test/ooxml-fidelity.test.ts",
    ],
    fixtureIds: ["autofilter-sort-vectors", "ooxml-fidelity-vectors"],
    importBehavior: "The range and each supported column filter import exactly.",
    exportBehavior: "The range and every condition round-trip exactly.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.sort-state",
    label: "Sort and sortState",
    area: "xlsx-export",
    dialect: "excel",
    status: "partial",
    resultMode: "preserved",
    semantics:
      "An in-place sort writes the cells in their new rows; a view sort writes source order with a sortState; an in-place sort of a table body records the table's sortState. An imported worksheet sortState is kept, not applied, and written back.",
    divergence:
      "A kept worksheet sortState that no longer fits the sheet is dropped with an unsupported-feature warning. Excel has not sorted the check files yet (Excel checks sort-order, sort-formulas, sort-quick-header, sort-table and sort-range are pending).",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/xlsx/test/sort-round-trip.test.ts",
      "packages/xlsx/test/workbook-table.test.ts",
    ],
    fixtureIds: ["sort-vectors", "workbook-table-vectors", "excel-checks-pending"],
    importBehavior: "A worksheet sortState is kept as sheet metadata without re-sorting the rows.",
    exportBehavior: "Sort state is written natively for worksheets and tables.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "hyperlink.safe-subset",
    label: "Host-safe external and internal hyperlinks",
    area: "xlsx-import",
    dialect: "excel",
    status: "partial",
    resultMode: "warning",
    semantics:
      "Absolute HTTPS/mailto targets and stable same-workbook sheet/range targets round-trip with bounded display and style metadata.",
    divergence:
      "Activation remains host-owned; unsafe schemes, malformed ranges, package traversal, and over-limit metadata fail closed or emit exact warnings.",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/core/test/hyperlink.test.ts",
      "packages/xlsx/test/hyperlink-conditional.test.ts",
      "packages/xlsx/test/external-conformance.test.ts",
    ],
    fixtureIds: ["hyperlink-conditional-vectors"],
    importBehavior:
      "Safe external and internal targets import without fetching; unsafe or malformed targets never enter the snapshot.",
    exportBehavior:
      "Safe external targets emit OPC relationships and internal targets emit stable worksheet locations.",
    warningCode: "hyperlink",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "conditional-format.native-subset",
    label: "Bounded native conditional formatting",
    area: "style",
    dialect: "excel",
    status: "partial",
    resultMode: "warning",
    semantics:
      "Excel's cell-value, text, blank, error, date, top/bottom, above/below average, duplicate, unique and formula rules evaluate dependency-scoped styles with stop-if-true precedence; colour scales, data bars (with x14 axes, negative bars and borders) and icon sets (including x14 and custom icons) draw in the cell; up to 65,536 rules per sheet.",
    divergence:
      "A rule whose sqref lists several areas becomes one rule per area, each anchored and read on its own. x14 rules other than data bars and icon sets, such as rules that read other sheets, are dropped with a warning.",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/core/test/conditional-format.test.ts",
      "packages/wasm/src/tests/window.rs",
      "packages/xlsx/test/hyperlink-conditional.test.ts",
    ],
    fixtureIds: ["hyperlink-conditional-vectors", "excel-checks-pending"],
    importBehavior:
      "Supported rules import in priority order; unsupported and over-limit rules emit exact warnings.",
    exportBehavior:
      "Supported rules emit native differential styles and conditional-format records.",
    warningCode: "format-loss",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.charts",
    label: "Charts and PivotCharts",
    area: "xlsx-import",
    dialect: "excel",
    status: "partial",
    resultMode: "evaluated",
    semantics:
      "Column, bar, line, area, pie, doughnut, and scatter charts round-trip with series ranges, titles, axis titles, legends, anchors, and multi-level category labels. A line chart in an Excel-saved sample imports and survives a cell edit. A chart over a worksheet pivot is written with the values it plots and read back over the pivot.",
    divergence:
      "Charts the chart model cannot hold, such as a 3-D line chart, stay kept parts with an unsupported-feature warning, and are dropped with a warning once a cell changes. Excel has not opened the multi-level label file yet (Excel check chart-levels is pending).",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/xlsx/test/chart.test.ts",
      "packages/xlsx/test/chart-levels.test.ts",
      "packages/xlsx/test/pivot-chart.test.ts",
      "packages/xlsx/test/preservation.test.ts",
    ],
    fixtureIds: ["chart-vectors", "excel-chart-sample", "excel-checks-pending"],
    importBehavior: "Supported DrawingML charts become Sheet.charts.",
    exportBehavior: "Sheet.charts are written as native chart parts.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.pivots",
    label: "PivotTables",
    area: "xlsx-import",
    dialect: "excel",
    status: "partial",
    resultMode: "evaluated",
    semantics:
      "Range and table pivots import into pivot definitions with hidden items, page fields, totals, subtotals, sorting, layout, and value number formats; Excel's rendered output is kept as saved output. Export writes a pivot table part and a cache with refreshOnLoad, so Excel calculates the output on open.",
    divergence:
      "Pivots that use a feature a definition cannot hold, such as Show Values As, stay opaque parts with an unsupported-feature warning, and are dropped with a warning once a cell changes. Pivots OOXML cannot express stay in Sheetwrite metadata with a warning; a data-model pivot's current values are written as cells.",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: [
      "packages/xlsx/test/pivot.test.ts",
      "packages/xlsx/test/preservation.test.ts",
      "packages/xlsx/test/data-model.test.ts",
    ],
    fixtureIds: ["pivot-vectors", "excel-pivot-sample"],
    importBehavior: "Expressible pivots become definitions; the rest stay opaque with a warning.",
    exportBehavior: "Definitions are written as native pivot parts with a record-free cache.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.data-model-queries",
    label: "Data model, measures, and Power Query",
    area: "xlsx-export",
    dialect: "excel",
    status: "partial",
    resultMode: "preserved",
    semantics:
      "Table relationships, measures, and model pivots round-trip through Sheetwrite metadata. Import reads the active relationships of an Excel x15:dataModel whose model tables load worksheet tables. With a Power Query codec, saved queries are written as a DataMashup with a connection and a query table per output table, and supported M members are read back; M is never evaluated.",
    divergence:
      "Sheetwrite does not write an Excel data model, so Excel opens an export without one. Other model relationships are reported with unsupported-feature warnings, and M members outside the supported set with query-loss warnings. Excel has not opened these files yet (Excel checks model-relationships, model-pivot, query-refresh, measures-pivot and measures-model are pending).",
    source: "https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-qdeff/",
    evidence: ["packages/xlsx/test/data-model.test.ts", "packages/xlsx/test/power-query.test.ts"],
    fixtureIds: ["query-model-vectors", "excel-checks-pending"],
    importBehavior:
      "Sheetwrite metadata restores relationships, measures, and queries; Excel's model contributes only its active worksheet-table relationships.",
    exportBehavior:
      "Relationships and measures stay in Sheetwrite metadata; queries become native Power Query parts when a codec is passed.",
    warningCode: "query-loss",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.dashboards",
    label: "Dashboards, slicers, and KPI cards",
    area: "xlsx-export",
    dialect: "sheetwrite-extension",
    status: "partial",
    resultMode: "flattened",
    semantics:
      "Each dashboard is written as a worksheet of its current values (pivot results, slicer selections, and KPI values) with PivotCharts as native charts, and the Sheetwrite metadata reopens it as the same dashboard.",
    divergence:
      "Excel shows a static worksheet, with an unsupported-feature warning on export: no Excel slicer or PivotTable is written for a dashboard. Excel has not opened the dashboard file yet (Excel check dashboard is pending).",
    source: "packages/xlsx/test/dashboard.test.ts",
    evidence: ["packages/xlsx/test/dashboard.test.ts"],
    fixtureIds: ["dashboard-vectors", "excel-checks-pending"],
    importBehavior: "Sheetwrite metadata restores the dashboard and its items.",
    exportBehavior: "Item values are written as cells at each item's box.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.preserved-parts",
    label: "VBA, customXml, XML maps, connections, themes, properties, and images",
    area: "xlsx-export",
    dialect: "excel",
    status: "roundtrip-only",
    resultMode: "preserved",
    semantics:
      "These parts are kept as their original compressed bytes and written back unchanged; VBA, customXml, and themes survive store edits. Sheetwrite never runs VBA.",
    divergence:
      "Images are dropped when their sheet's rows or columns move or the sheet goes. Part graphs over maxPreservedBytes, or whose bytes or relationships were tampered with, are dropped with an unsupported-feature warning.",
    source: "packages/xlsx/test/fixtures/preserve-corpus.json",
    evidence: ["packages/xlsx/test/preservation.test.ts"],
    fixtureIds: ["excel-preservation-corpus"],
    importBehavior: "Retained part graphs are stored in workbook.xlsxSource.",
    exportBehavior: "Retained parts are written back byte for byte with a valid package.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.slicers-timelines",
    label: "Excel slicers and timelines",
    area: "xlsx-export",
    dialect: "excel",
    status: "roundtrip-only",
    resultMode: "preserved",
    semantics:
      "Excel's slicers and timelines are kept parts: their caches, slicers and timelines parts, and drawing shapes are written back with the table, column, and sheet numbers of the saved file, and listed again in the extLst of the workbook and the sheet, so Excel reopens them working. The #N/A defined names Excel writes for them import as names, so formulas that use those names return #N/A.",
    divergence:
      "Sheetwrite does not show them or apply their filters, and they do not become dashboard slicers. A slicer over a pivot that imports as a pivot definition is dropped with an unsupported-feature warning that names it, because export writes that pivot anew; so is one whose table column or kept pivot is gone. Excel has not opened such a file yet (Excel check slicers-timelines is pending).",
    source: "https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/",
    evidence: [
      "packages/xlsx/test/ooxml-fidelity.test.ts",
      "packages/xlsx/test/preservation.test.ts",
    ],
    fixtureIds: ["ooxml-fidelity-vectors", "excel-preservation-corpus", "excel-checks-pending"],
    importBehavior:
      "Slicer and timeline parts are stored in workbook.xlsxSource with the tables, columns, and sheets they name.",
    exportBehavior:
      "Kept slicers and timelines are written back, renumbered to the saved file; dropped ones lose their drawing shapes.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "xlsx.advanced-unsupported",
    label: "Threaded comments and other unread parts",
    area: "xlsx-import",
    dialect: "excel",
    status: "unsupported",
    resultMode: "unsupported",
    semantics:
      "Parts outside the read features above and the retained kinds that the preservation tests check, such as threaded comments, are not read.",
    divergence:
      "No test imports threaded comments, so this page claims no warning and no preservation for them.",
    source: "https://ecma-international.org/publications-and-standards/standards/ecma-376/",
    evidence: ["packages/xlsx/test/preservation.test.ts", "packages/xlsx/src/preservation.ts"],
    fixtureIds: ["excel-preservation-corpus"],
    importBehavior: "Other unread parts have no checked result.",
    exportBehavior: "Sheetwrite does not fabricate these application parts.",
    warningCode: "unsupported-feature",
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "clipboard.delimited",
    label: "CSV/TSV and browser clipboard interchange",
    area: "clipboard",
    dialect: "shared",
    status: "partial",
    resultMode: "flattened",
    semantics:
      "Delimited export/import and HTML/plain clipboard paths preserve the declared scalar, formula, reference, and style subset with injection neutralization.",
    divergence:
      "CSV/TSV cannot represent workbook structure, formulas with cached semantics, or rich OOXML features.",
    source: "https://www.rfc-editor.org/rfc/rfc4180",
    evidence: [
      "packages/core/test/clipboard.test.ts",
      "test/browser/showcase-interoperability.spec.ts",
    ],
    fixtureIds: ["clipboard-vectors", "interop-browser-contract"],
    importBehavior:
      "Bounded delimited text becomes typed columnar data; over-limit input fails explicitly.",
    exportBehavior:
      "Leading formula-like text is neutralized and only the selected/active rectangular data is emitted.",
    warningCode: null,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "producer.microsoft-excel",
    label: "Recorded Microsoft Excel-produced test files",
    area: "xlsx-import",
    dialect: "excel",
    status: "partial",
    resultMode: "warning",
    semantics:
      "Six committed Apache POI test workbooks, five of which name Microsoft Excel in their document properties, back the chart, pivot, link, and preservation records. Five more producer, version, source, and file-hash records are scheduled against the reader.",
    divergence:
      "The scheduled workbook bytes are not checked in, and no Excel result exists for a file Sheetwrite wrote: the Excel checks workbook lists the checks that wait for a maintainer to run them in Excel. These files cannot support a blanket Excel claim.",
    source: "packages/xlsx/test/fixtures/external-corpus.json",
    evidence: [
      "packages/xlsx/test/external-corpus.test.ts",
      "packages/xlsx/test/fixtures/external-corpus.json",
      "packages/xlsx/test/preservation.test.ts",
      "docs/contributing/excel-checks/README.md",
      "scripts/excel-checks-workbook.ts",
    ],
    fixtureIds: ["external-producer-manifest", "excel-preservation-corpus", "excel-checks-pending"],
    importBehavior:
      "The committed samples import as their records state. When separately supplied bytes match their recorded hashes, the scheduled check compares exact expected results and warnings; no such result exists in the default checkout.",
    exportBehavior: "No Excel resave claim is made until a maintainer records the Excel checks.",
    warningCode: PRODUCER_EVIDENCE_WARNING,
    lastVerifiedProtocolVersion: 3,
  },
  {
    id: "producer.google-sheets",
    label: "Recorded public Google Sheets export",
    area: "xlsx-import",
    dialect: "google-sheets",
    status: "warning",
    resultMode: "warning",
    semantics:
      "One non-redistributed public export has a recorded URL, producer, file hash, expected subset, and warning boundary.",
    divergence:
      "The local checkout contains metadata only; most Google Sheets workbook behaviors remain explicitly unverified.",
    source: "packages/xlsx/test/fixtures/external-corpus.json",
    evidence: [
      "packages/xlsx/test/external-corpus.test.ts",
      "test/browser/showcase-interoperability.spec.ts",
    ],
    fixtureIds: ["external-producer-manifest", "interop-browser-contract"],
    importBehavior:
      "Separately supplied bytes may verify only the declared export when the file hash matches; missing bytes display unavailable status.",
    exportBehavior: "No Google Sheets import or resave behavior is claimed.",
    warningCode: PRODUCER_EVIDENCE_WARNING,
    lastVerifiedProtocolVersion: 3,
  },
] as const;
