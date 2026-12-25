import type { GlyphName } from "../docs/src/lib/glyphs.js";

/*
 * The hand-written part of the API reference: which entry to import for a job,
 * what each package is for, where to start in an entry point, and the tasks a
 * large symbol's members are grouped by. Every name here is checked against
 * the generated API (`apiGuideIssues` in docs-api.ts), so a renamed or removed
 * export fails generation instead of leaving a dead row.
 */

/**
 * A public name: `<entry point>:<export>`, or `<entry point>:<export>.<member>`
 * for one member of an export (`@sheetwrite/core:Grid.setChart`).
 */
export type ApiNameRef = `@sheetwrite/${string}:${string}`;

/** One row of "Which entry do I import?" on the API front page. */
export interface ApiImportChoice {
  /** What the reader wants to do, as they would say it. */
  readonly job: string;
  /** The entry points to import, as their import paths. */
  readonly entries: readonly string[];
  /** The first names to reach for. */
  readonly names: readonly ApiNameRef[];
  /** Smaller pieces to use instead of the names, introduced by "or one piece". */
  readonly pieces?: readonly ApiNameRef[];
}

export const API_IMPORT_CHOICES: readonly ApiImportChoice[] = [
  {
    job: "Show a grid in a page",
    entries: ["@sheetwrite/core"],
    names: ["@sheetwrite/core:createGrid", "@sheetwrite/core:Grid", "@sheetwrite/core:GridOptions"],
  },
  {
    job: "Add the ribbon, formula bar and sheet tabs",
    entries: ["@sheetwrite/core/shell"],
    names: ["@sheetwrite/core/shell:createSpreadsheetShell"],
    pieces: ["@sheetwrite/core/shell:createFormulaBar", "@sheetwrite/core/shell:createRibbon"],
  },
  {
    job: "Use it from React, Vue or Svelte",
    entries: ["@sheetwrite/react", "@sheetwrite/vue", "@sheetwrite/svelte"],
    names: ["@sheetwrite/react:SheetwriteGrid", "@sheetwrite/react:Sheetwrite"],
  },
  {
    job: "Open and save Excel files",
    entries: ["@sheetwrite/xlsx"],
    names: ["@sheetwrite/xlsx:xlsxAddon", "@sheetwrite/core:Grid.exportXlsx"],
  },
  {
    job: "Draw charts",
    entries: ["@sheetwrite/charts"],
    names: ["@sheetwrite/charts:chartsAddon", "@sheetwrite/core:Grid.setChart"],
  },
  {
    job: "Add pivot tables, slicers and dashboards",
    entries: ["@sheetwrite/core/pivots", "@sheetwrite/core/dashboards"],
    names: ["@sheetwrite/core/pivots:pivotsAddon", "@sheetwrite/core/dashboards:dashboardsAddon"],
  },
  {
    job: "Bind the grid to your own rows",
    entries: ["@sheetwrite/core"],
    names: ["@sheetwrite/core:createRowBridge", "@sheetwrite/core:DataSource"],
  },
  {
    job: "Save edits to your server and edit together",
    entries: ["@sheetwrite/core/sync"],
    names: ["@sheetwrite/core/sync:SyncCoordinator", "@sheetwrite/core/sync:PresenceCoordinator"],
  },
  {
    job: "Keep versions and compare them",
    entries: ["@sheetwrite/core/history"],
    names: ["@sheetwrite/core/history:historyAddon", "@sheetwrite/core/history:HistoryArchive"],
  },
  {
    job: "Load CSV, JSON or your own data into tables",
    entries: ["@sheetwrite/queries"],
    names: ["@sheetwrite/queries:queriesAddon", "@sheetwrite/queries:QuerySession"],
  },
  {
    job: "Suggest the rest of a formula as people type",
    entries: ["@sheetwrite/formula-assist"],
    names: ["@sheetwrite/formula-assist:formulaAssistAddon"],
  },
  {
    job: "Add your own formula functions",
    entries: ["@sheetwrite/core/functions"],
    names: ["@sheetwrite/core/functions:functionsAddon"],
  },
  {
    job: "Draw the grid in a worker",
    entries: ["@sheetwrite/core/worker"],
    names: ["@sheetwrite/core/worker:createWorkerMessageHandler"],
  },
];

/** A package's row on the API front page. */
export interface ApiPackageGuide {
  /** The product glyph beside the package's name (docs/src/lib/glyphs.ts). */
  readonly glyph: GlyphName;
  /** What the package is for, in one line; inline code in backticks. */
  readonly purpose: string;
}

/** Every published package, in the order the front page lists them. */
export const API_PACKAGES: Readonly<Record<string, ApiPackageGuide>> = {
  "@sheetwrite/core": {
    glyph: "table",
    purpose: "The grid, its workbook model and everything you call from your app.",
  },
  "@sheetwrite/react": { glyph: "site:frameworks", purpose: "The grid as a React component." },
  "@sheetwrite/vue": { glyph: "site:frameworks", purpose: "The grid as a Vue component." },
  "@sheetwrite/svelte": { glyph: "site:frameworks", purpose: "The grid as a Svelte component." },
  "@sheetwrite/xlsx": { glyph: "importXlsx", purpose: "Read and write Excel files." },
  "@sheetwrite/charts": { glyph: "chart", purpose: "Draw charts over cell ranges." },
  "@sheetwrite/queries": {
    glyph: "queries",
    purpose: "Saved queries that load CSV, JSON or your own data into tables.",
  },
  "@sheetwrite/formula-assist": {
    glyph: "explainFormula",
    purpose: "Suggest the rest of a formula in the formula bar, accepted with Tab.",
  },
  "@sheetwrite/wasm": {
    glyph: "autoSum",
    purpose: "The formula engine and cell store. `createGrid` loads it; most apps never import it.",
  },
};

/**
 * What each other entry point apps import is for, in one line: its page's
 * opening sentence. A package's own entry opens with its purpose above.
 */
export const API_ENTRY_PURPOSES: Readonly<Record<string, string>> = {
  "@sheetwrite/core/adapter":
    "Build a grid component for your own framework: create the grid, wire its events, tear it down.",
  "@sheetwrite/core/browser":
    "Keep unsent edits in the browser's IndexedDB so they survive a reload.",
  "@sheetwrite/core/browser/history": "Keep version history in the browser's IndexedDB.",
  "@sheetwrite/core/dashboards": "Dashboard sheets with KPI cards, charts, pivots and slicers.",
  "@sheetwrite/core/engine-download":
    "Let a page download the engine beside its JavaScript, with any bundler.",
  "@sheetwrite/core/external-links":
    "Formulas that read other workbooks, and updating their values.",
  "@sheetwrite/core/functions":
    "Add your own formula functions, and read formulas to build your own formula help.",
  "@sheetwrite/core/history": "Version history: save, compare and restore versions of a workbook.",
  "@sheetwrite/core/pivots": "Pivot tables, with their field list and PivotCharts.",
  "@sheetwrite/core/shell": "The ribbon, name box, formula bar and sheet tabs around a grid.",
  "@sheetwrite/core/sync": "Save edits to your server, edit together, and resolve conflicts.",
  "@sheetwrite/core/vite":
    "The Vite plugin that lets pages download the engine beside their JavaScript.",
  "@sheetwrite/core/worker": "Draw the grid in a web worker.",
  "@sheetwrite/charts/svg": "Draw a chart as a standalone SVG element, outside a grid.",
  "@sheetwrite/wasm/modules":
    "The whole engine compiled in, so it loads without fetching a .wasm file.",
};

/** One "Start here" card on an entry point's page: a name of that entry and why to open it. */
interface ApiStartName {
  readonly name: string;
  readonly says: string;
}

/** One "By task" row on an entry point's page. */
interface ApiEntryTask {
  readonly job: string;
  /** Exports of the entry point. */
  readonly names: readonly string[];
  /** The guide page that explains the task. */
  readonly guide: { readonly label: string; readonly href: string };
}

export interface ApiEntryGuide {
  readonly start: readonly ApiStartName[];
  readonly tasks?: readonly ApiEntryTask[];
}

const FRAMEWORK_START: readonly ApiStartName[] = [
  {
    name: "SheetwriteGrid",
    says: "The grid as a component, over a workbook or a data source you own.",
  },
  { name: "Sheetwrite", says: "The quick way in: a grid over a plain array of row objects." },
  { name: "Grid", says: "The grid the component gives you once it is ready." },
];

/** Entry point pages that open with "Start here" (and "By task"), by import path. */
export const API_ENTRY_GUIDES: Readonly<Record<string, ApiEntryGuide>> = {
  "@sheetwrite/core": {
    start: [
      {
        name: "createGrid",
        says: "Load the engine and show a grid in an element. Await it to get the grid.",
      },
      {
        name: "Grid",
        says: "Everything you do to a grid on the page: cells, selection, sheets, events.",
      },
      {
        name: "initSheetwrite",
        says: "Load the engine without a grid: for stores, CSV, XLSX and formulas.",
      },
    ],
    tasks: [
      {
        job: "Describe a workbook",
        names: ["GridOptions", "Workbook", "Sheet", "ColumnarData"],
        guide: { label: "First grid", href: "/docs/start/first-grid/" },
      },
      {
        job: "Read and write cells",
        names: ["DocumentOp", "Transaction", "CellAddress", "Range"],
        guide: { label: "Document operations", href: "/docs/reference/document-operations/" },
      },
      {
        job: "Listen to edits",
        names: ["GridEvents", "ChangeEvent", "Selection"],
        guide: { label: "Events", href: "/docs/reference/events/" },
      },
      {
        job: "Style and format",
        names: ["Style", "ConditionalFormatRule", "Theme"],
        guide: { label: "Formatting", href: "/docs/features/formatting/" },
      },
      {
        job: "Analyse",
        names: ["PivotDefinition", "ChartDefinition", "Measure", "SheetSlicer"],
        guide: { label: "Analysis", href: "/docs/features/analysis/" },
      },
      {
        job: "Bring your own rows",
        names: ["DataSource", "createRowBridge", "RowBridge"],
        guide: { label: "Datasources", href: "/docs/features/data/datasources/" },
      },
      {
        job: "Save and restore",
        names: ["WorkbookSnapshot", "CreateGridOptions"],
        guide: { label: "Persistence", href: "/docs/features/data/persistence/" },
      },
      {
        job: "Handle failures",
        names: ["SheetwriteError", "isSheetwriteError"],
        guide: { label: "Errors", href: "/docs/reference/errors/" },
      },
    ],
  },
  "@sheetwrite/core/shell": {
    start: [
      {
        name: "createSpreadsheetShell",
        says: "The ribbon, formula bar, grid and sheet tabs in one call.",
      },
      { name: "createFormulaBar", says: "Only the formula bar, beside a grid you created." },
      { name: "createRibbon", says: "Only the ribbon, running the grid's commands." },
    ],
  },
  "@sheetwrite/core/history": {
    start: [
      { name: "historyAddon", says: "Add version history to every grid created after it." },
      { name: "HistoryArchive", says: "Save, list, compare and restore versions of one document." },
      {
        name: "HistoryStorageAdapter",
        says: "Where versions are kept: a local database or your own backend.",
      },
    ],
  },
  "@sheetwrite/core/sync": {
    start: [
      { name: "SyncCoordinator", says: "Send edits to your server and apply everyone else's." },
      { name: "PresenceCoordinator", says: "Show who else is in the workbook and where." },
      { name: "CommentCoordinator", says: "Keep comment threads in step across people." },
    ],
  },
  "@sheetwrite/core/functions": {
    start: [
      { name: "functionsAddon", says: "Add your own functions that formulas can call." },
      { name: "listFunctions", says: "Every function a formula can call, with its arguments." },
      { name: "analyzeFormula", says: "Read a formula's parts for your own formula help." },
    ],
  },
  "@sheetwrite/core/adapter": {
    start: [
      {
        name: "createGridController",
        says: "Create a grid and wire up its events and teardown, for your own framework.",
      },
      { name: "createRowBridge", says: "Connect your row objects to the grid." },
      { name: "GridReadyEvent", says: "What a component reports when its grid is ready." },
    ],
  },
  "@sheetwrite/react": { start: FRAMEWORK_START },
  "@sheetwrite/vue": { start: FRAMEWORK_START },
  "@sheetwrite/svelte": { start: FRAMEWORK_START },
  "@sheetwrite/xlsx": {
    start: [
      { name: "xlsxAddon", says: "Add opening and saving .xlsx files to every grid." },
      { name: "buildXlsxModel", says: "Build a sheet's table for an .xlsx file in memory." },
    ],
  },
  "@sheetwrite/charts": {
    start: [
      { name: "chartsAddon", says: "Draw the workbook's charts in every grid." },
      { name: "ChartDefinition", says: "What a chart is made of: its kind, series and axes." },
    ],
  },
  "@sheetwrite/queries": {
    start: [
      { name: "queriesAddon", says: "Add saved queries to every grid that has a data source." },
      { name: "QuerySession", says: "Define, refresh and remove one grid's saved queries." },
      { name: "QuerySource", says: "Bytes from your app, read against the columns you give." },
    ],
  },
};

/** What a field of a union's cases means wherever it stands without a comment, by export name. */
export const API_COMMON_FIELDS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  DocumentOp: {
    addr: "The cell.",
    range: "The cells.",
    sheet: "The sheet's id, not the name on its tab.",
    at: "The index of the first one, counting from 0.",
    count: "How many.",
    id: "The id it was added with.",
  },
};

/** One group of a symbol's members, by what they are for. */
export interface ApiMemberTask {
  readonly task: string;
  readonly members: readonly string[];
}

/**
 * Symbols whose members are listed by task rather than as properties and
 * methods, by export name. A symbol is grouped this way only when every one
 * of its members has a task; core's own export must have all of them.
 */
export const API_MEMBER_TASKS: Readonly<Record<string, readonly ApiMemberTask[]>> = {
  Grid: [
    {
      task: "Cells",
      members: [
        "store",
        "getCellInput",
        "getActiveCellInput",
        "getActiveSheetCell",
        "getCellText",
        "getCellMode",
        "getCircularReference",
        "getCellAtPoint",
        "aggregate",
        "setNote",
        "getNote",
        "setHyperlink",
        "removeHyperlink",
        "getHyperlink",
        "activateHyperlink",
      ],
    },
    {
      task: "Edits and undo",
      members: [
        "applyTransaction",
        "applyRemoteOperations",
        "beginEdit",
        "undo",
        "redo",
        "actions",
        "getCommandState",
        "setReadOnly",
        "setValidationRule",
        "removeValidationRule",
        "setProtectedRange",
        "removeProtectedRange",
        "setProtectionResolver",
      ],
    },
    {
      task: "Selection and scrolling",
      members: [
        "getSelection",
        "setSelection",
        "summarizeSelection",
        "goToCell",
        "scrollToCell",
        "dataEdge",
        "getScrollPosition",
        "setScrollPosition",
      ],
    },
    {
      task: "Find and replace",
      members: [
        "search",
        "findNext",
        "findPrev",
        "selectMatch",
        "clearSearch",
        "replaceCurrent",
        "replaceAll",
        "previewReplaceAll",
      ],
    },
    {
      task: "Sheets",
      members: [
        "getActiveSheet",
        "setActiveSheet",
        "addSheet",
        "removeSheet",
        "renameSheet",
        "moveSheet",
        "copySheet",
        "setSheetTabColor",
        "setSheetVisibility",
      ],
    },
    {
      task: "Rows and columns",
      members: [
        "insertRows",
        "removeRows",
        "insertColumns",
        "removeColumns",
        "hideRows",
        "showRows",
        "hiddenRows",
        "hideColumns",
        "showColumns",
        "hiddenColumns",
        "groupRows",
        "ungroupRows",
        "setGroupCollapsed",
        "rowGroups",
        "setRowHeight",
        "setColumnWidth",
        "autoFitRows",
        "autoFitColumns",
        "setFrozen",
        "getSelectedRows",
        "setSelectedRows",
        "selectAllRows",
        "clearRowSelection",
        "canPasteVisibleRows",
        "sheetRowOf",
        "viewRowOf",
      ],
    },
    {
      task: "Sort and filter",
      members: [
        "sortBy",
        "sortRange",
        "setViewSort",
        "filterBy",
        "setColumnFilter",
        "getColumnFilters",
        "setAutoFilter",
        "getAutoFilter",
        "reapplyFilter",
        "distinctValues",
        "clearView",
      ],
    },
    {
      task: "Styles and themes",
      members: [
        "styleRange",
        "setConditionalFormats",
        "getFocusCellStyle",
        "getTheme",
        "setTheme",
        "replaceTheme",
        "getEffectiveTheme",
      ],
    },
    {
      task: "Pivots, charts and pictures",
      members: [
        "getPivots",
        "setPivot",
        "removePivot",
        "getPivotFields",
        "getPivotResult",
        "getCharts",
        "setChart",
        "removeChart",
        "selectChart",
        "getSelectedChart",
        "getPictures",
        "insertPicture",
        "setPicture",
        "arrangePicture",
        "editPictureAltText",
        "removePicture",
        "selectPicture",
        "getSelectedPicture",
        "getSlicers",
        "setSlicer",
        "removeSlicer",
        "setSlicerSelection",
      ],
    },
    {
      task: "Files",
      members: [
        "importWorkbook",
        "exportXlsx",
        "confirmXlsxExport",
        "downloadCsv",
        "exportSnapshot",
      ],
    },
    {
      task: "Display and controls",
      members: [
        "setConfig",
        "openPanel",
        "openKeyboardSettings",
        "getShortcutLabel",
        "notify",
        "progress",
        "setZoom",
        "getZoom",
        "getViewState",
        "restoreViewState",
        "highlightCells",
        "defineCellRenderer",
        "setPresenceOverlays",
        "setOverscan",
        "setMinColumns",
        "rendererKind",
        "isLoading",
        "getLoadProblems",
      ],
    },
    {
      task: "Events and cleanup",
      members: ["on", "refresh", "trimMemory", "destroy", "getRuntimeResourceSnapshot"],
    },
  ],
  DocumentOp: [
    {
      task: "Cells",
      members: [
        "set",
        "setRange",
        "setBlock",
        "restoreBlock",
        "setRangeStyle",
        "clearRange",
        "moveCells",
        "permuteRows",
        "addMerge",
        "removeMerge",
        "setSpillHolders",
        "setNote",
        "setHyperlink",
        "removeHyperlink",
      ],
    },
    {
      task: "Rows and columns",
      members: [
        "addRows",
        "removeRows",
        "moveRows",
        "setRowMeta",
        "addColumns",
        "removeColumns",
        "moveColumns",
        "setColumn",
      ],
    },
    {
      task: "Sheets",
      members: [
        "addSheet",
        "removeSheet",
        "renameSheet",
        "moveSheet",
        "setSheetVisibility",
        "setSheetMeta",
      ],
    },
    {
      task: "Rules and locks",
      members: [
        "setValidationRule",
        "removeValidationRule",
        "setProtectedRange",
        "removeProtectedRange",
      ],
    },
    {
      task: "Tables, charts and pictures",
      members: [
        "addTable",
        "updateTable",
        "removeTable",
        "setChart",
        "removeChart",
        "setPivot",
        "removePivot",
        "setSlicer",
        "removeSlicer",
        "addMedia",
        "setPicture",
        "removePicture",
        "setDashboardItem",
        "removeDashboardItem",
      ],
    },
    {
      task: "Names and calculation",
      members: ["setNamedRange", "removeNamedRange", "setCalculation", "setExternalLinks"],
    },
    {
      task: "Data model and queries",
      members: [
        "setRelationship",
        "removeRelationship",
        "setMeasure",
        "removeMeasure",
        "setDateTable",
        "removeDateTable",
        "setCalculatedColumn",
        "removeCalculatedColumn",
        "setHierarchy",
        "removeHierarchy",
        "setQuery",
        "removeQuery",
      ],
    },
  ],
};
