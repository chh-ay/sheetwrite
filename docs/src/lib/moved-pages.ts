import { fragmentId } from "./fragment.js";

/**
 * Documentation pages that moved to a new URL. The server answers each old
 * URL with a permanent redirect to `to`. A server never sees the `#fragment`,
 * and a browser keeps it across the redirect, so `anchors` lets the new page
 * forward an old heading link to the page that holds that heading now. Every
 * heading of the old page is listed; `docs:check` proves each target page and
 * anchor exists.
 */
export interface MovedPage {
  readonly to: string;
  readonly anchors: Readonly<Record<string, string>>;
}

export const MOVED_PAGES: Readonly<Record<string, MovedPage>> = {
  "/docs/guides/accessibility/": {
    to: "/docs/features/accessibility/",
    anchors: {
      "limitation-the-mirror-reflects-the-visible-window":
        "/docs/features/accessibility/#limitation-the-mirror-reflects-the-visible-window",
      "the-host-grid": "/docs/features/accessibility/#the-host",
      "the-sr-only-mirror": "/docs/features/accessibility/#the-sr-only-mirror",
    },
  },
  "/docs/guides/analysis-formulas/": {
    to: "/docs/features/formulas/analysis-formulas/",
    anchors: {
      "clean-text-split-extract-and-regex":
        "/docs/features/formulas/analysis-formulas/#clean-text-split-extract-and-regex",
      "describe-statistics-and-ranking":
        "/docs/features/formulas/analysis-formulas/#describe-statistics-and-ranking",
      "estimate-risk-distributions":
        "/docs/features/formulas/analysis-formulas/#estimate-risk-distributions",
      "forecast-regression": "/docs/features/formulas/analysis-formulas/#forecast-regression",
      limits: "/docs/features/formulas/analysis-formulas/#limits",
      matrices: "/docs/features/formulas/analysis-formulas/#matrices",
      "plan-money-finance": "/docs/features/formulas/analysis-formulas/#plan-money-finance",
      "query-tables-database-functions":
        "/docs/features/formulas/analysis-formulas/#query-tables-database-functions",
      "reshape-arrays": "/docs/features/formulas/analysis-formulas/#reshape-arrays",
      "schedule-working-days-and-dates":
        "/docs/features/formulas/analysis-formulas/#schedule-working-days-and-dates",
      "select-the-engine": "/docs/features/formulas/analysis-formulas/#when-the-functions-load",
      "summarize-groupby-pivotby-percentof":
        "/docs/features/formulas/analysis-formulas/#summarize-groupby-pivotby-percentof",
      "the-example-data": "/docs/features/formulas/analysis-formulas/#the-example-data",
      "your-own-functions-lambda-map-reduce-scan-byrow":
        "/docs/features/formulas/analysis-formulas/#your-own-functions-lambda-map-reduce-scan-byrow",
    },
  },
  "/docs/guides/collaboration/": {
    to: "/docs/features/collaboration/",
    anchors: {
      comments: "/docs/features/collaboration/#comments",
      "concurrent-structural-editing-decision":
        "/docs/features/collaboration/#concurrent-structural-editing-decision",
      "conflict-and-snapshot-reload": "/docs/features/collaboration/#conflict-and-snapshot-reload",
      "database-neutral-server-model":
        "/docs/features/collaboration/#database-neutral-server-model",
      "durable-pending-commits": "/docs/features/collaboration/#durable-pending-commits",
      "large-undo-and-atomic-batches":
        "/docs/features/collaboration/#large-undo-and-atomic-batches",
      "load-mount-queue-and-acknowledge":
        "/docs/features/collaboration/#load-mount-queue-and-acknowledge",
      presence: "/docs/features/collaboration/#presence",
      "remote-operations-and-version-gaps":
        "/docs/features/collaboration/#remote-operations-and-version-gaps",
      revisions: "/docs/features/collaboration/#restoring-versions",
    },
  },
  "/docs/guides/configuration/": {
    to: "/docs/features/grid/options-and-presentation/",
    anchors: {
      "cells-that-visible-formulas-read":
        "/docs/features/data/datasources/#cells-that-visible-formulas-read",
      "context-menu-items": "/docs/features/grid/context-menu/#menu-items",
      "datasource-pages": "/docs/features/data/datasources/#requests-and-pages",
      "document-and-sheets": "/docs/features/grid/grid-methods/#document-and-sheets",
      events: "/docs/reference/events/",
      "feature-flags": "/docs/features/grid/toolbar-and-ribbon/#feature-flags",
      "grid-instance": "/docs/features/grid/grid-methods/",
      "gridconfig-toolbar": "/docs/features/grid/toolbar-and-ribbon/#command-flags",
      gridoptions: "/docs/features/grid/options-and-presentation/#gridoptions",
      "host-owned-command-state":
        "/docs/features/grid/toolbar-and-ribbon/#command-state-for-your-own-controls",
      "host-supplied-editors": "/docs/features/grid/custom-editors/",
      "layout-and-appearance": "/docs/features/grid/grid-methods/#layout-and-appearance",
      lifecycle: "/docs/features/grid/grid-methods/#lifecycle",
      ribbon: "/docs/features/grid/toolbar-and-ribbon/#ribbon",
      search: "/docs/features/grid/search/",
      "selection-editing-and-search":
        "/docs/features/grid/grid-methods/#selection-editing-and-search",
      "serializable-documents": "/docs/features/data/persistence/#serializable-documents",
      "spreadsheet-and-data-grid-presentation":
        "/docs/features/grid/options-and-presentation/#spreadsheet-and-data-grid-presentation",
      "views-sort-filter-hide-and-group":
        "/docs/features/grid/grid-methods/#views-sort-filter-hide-and-group",
    },
  },
  "/docs/guides/data-operations/": {
    to: "/docs/features/data/data-operations/",
    anchors: {
      aggregate: "/docs/features/data/data-operations/#aggregate",
      "display-views": "/docs/features/data/data-operations/#display-views",
      export: "/docs/import-export/xlsx-export/#errors-and-built-in-actions",
      "frozen-panes-and-zoom": "/docs/features/data/data-operations/#frozen-panes-and-zoom",
      "see-also": "/docs/features/data/data-operations/#see-also",
      "standalone-importexport-functions": "/docs/import-export/xlsx-import/#choose-how-to-import",
      "xlsx-backends": "/docs/import-export/xlsx-export/#xlsx-backends",
      "xlsx-compatibility": "/docs/import-export/xlsx-export/#workbook-interchange",
    },
  },
  "/docs/guides/formulas/": {
    to: "/docs/features/formulas/authoring-and-references/",
    anchors: {
      "3-d-references": "/docs/features/formulas/operators/#3-d-references",
      "array-arithmetic": "/docs/features/formulas/dynamic-arrays-and-spills/#array-arithmetic",
      "array-constants": "/docs/features/formulas/dynamic-arrays-and-spills/#array-constants",
      "authoring-formulas": "/docs/features/formulas/authoring-and-references/#authoring-formulas",
      "cell-information-functions":
        "/docs/features/formulas/authoring-and-references/#cell-information-functions",
      "criteria-semantics-and-shapes":
        "/docs/features/formulas/lookup-criteria-and-financial/#criteria-semantics-and-shapes",
      "datetime-semantics": "/docs/features/formulas/authoring-and-references/#datetime-semantics",
      "dynamic-arrays-and-spills":
        "/docs/features/formulas/dynamic-arrays-and-spills/#dynamic-arrays-and-spills",
      "dynamic-references": "/docs/features/formulas/offset-and-indirect/#dynamic-references",
      "financial-functions":
        "/docs/features/formulas/lookup-criteria-and-financial/#financial-functions",
      "full-formula-engine": "/docs/features/formulas/analysis-formulas/#function-families",
      intersection: "/docs/features/formulas/operators/#intersection",
      "let-bindings": "/docs/features/formulas/authoring-and-references/#let-bindings",
      "lookup-semantics": "/docs/features/formulas/lookup-criteria-and-financial/#lookup-semantics",
      operators: "/docs/features/formulas/operators/#precedence",
      "performance-evidence":
        "/docs/features/formulas/authoring-and-references/#performance-evidence",
      "point-mode-and-reference-rewriting":
        "/docs/features/formulas/authoring-and-references/#point-mode-and-reference-rewriting",
      "references-ranges-and-named-ranges":
        "/docs/features/formulas/authoring-and-references/#references-ranges-and-named-ranges",
      "scalars-coercion-and-errors":
        "/docs/features/formulas/authoring-and-references/#values-type-conversion-and-errors",
      "spill-references": "/docs/features/formulas/dynamic-arrays-and-spills/#spill-references",
      "sumproduct-and-subtotal":
        "/docs/features/formulas/lookup-criteria-and-financial/#sumproduct-and-subtotal",
      "supported-formulas": "/docs/features/formulas/authoring-and-references/#supported-formulas",
      union: "/docs/features/formulas/operators/#union",
      "unsupported-categories":
        "/docs/features/formulas/authoring-and-references/#unsupported-categories",
    },
  },
  "/docs/guides/host-owned-rows/": {
    to: "/docs/features/data/host-owned-rows/",
    anchors: {},
  },
  "/docs/guides/interaction/": {
    to: "/docs/features/grid/selection-and-keyboard/",
    anchors: {
      "add-a-shortcut-for-your-own-command":
        "/docs/features/grid/selection-and-keyboard/#add-a-shortcut-for-your-own-command",
      "clipboard-interoperability":
        "/docs/features/grid/editing-and-clipboard/#clipboard-interoperability",
      "context-menu": "/docs/features/grid/context-menu/",
      "drag-to-fill": "/docs/features/grid/resize-merge-and-fill/#drag-to-fill",
      "inline-editing": "/docs/features/grid/editing-and-clipboard/#inline-editing",
      "keyboard-navigation": "/docs/features/grid/selection-and-keyboard/#keyboard-navigation",
      "merged-cells": "/docs/features/grid/resize-merge-and-fill/#merged-cells",
      "rebind-an-action": "/docs/features/grid/selection-and-keyboard/#rebind-an-action",
      resizing: "/docs/features/grid/resize-merge-and-fill/#resizing",
      "selection-model": "/docs/features/grid/selection-and-keyboard/#selection-model",
      "temporary-highlights": "/docs/features/grid/context-menu/#temporary-highlights",
      "toolbar-actions": "/docs/features/grid/toolbar-and-ribbon/#custom-toolbar-items",
      touch: "/docs/features/grid/touch/",
      "undo-and-redo": "/docs/features/grid/editing-and-clipboard/#undo-and-redo",
      "validation-protection-and-notes": "/docs/features/data/validation-protection-and-notes/",
    },
  },
  "/docs/guides/iterative-calculation/": {
    to: "/docs/features/formulas/iterative-calculation/",
    anchors: {
      examples: "/docs/features/formulas/iterative-calculation/#examples",
      "how-a-cycle-calculates":
        "/docs/features/formulas/iterative-calculation/#how-a-cycle-calculates",
      limits: "/docs/features/formulas/iterative-calculation/#limits",
      "snapshots-and-xlsx-files":
        "/docs/features/formulas/iterative-calculation/#snapshots-and-xlsx-files",
      "turn-it-on": "/docs/features/formulas/iterative-calculation/#turn-it-on",
    },
  },
  "/docs/guides/performance-resources/": {
    to: "/docs/performance/",
    anchors: {
      "analysis-workloads": "/docs/performance/formula-engine/#engine-download",
      "bench-data-1000": "/docs/performance/data-engine/",
      "bench-data-10000": "/docs/performance/data-engine/",
      "bench-metric-memory": "/docs/performance/render/",
      "bench-metric-speed": "/docs/performance/render/",
      "bench-size-1000": "/docs/performance/render/",
      "bench-size-10000": "/docs/performance/render/",
      "bench-size-100000": "/docs/performance/render/",
      "bench-size-1000000": "/docs/performance/render/",
      capture: "/docs/performance/benchmark-protocol/#capture",
      "choose-a-formula-engine": "/docs/performance/formula-engine/#engine-download",
      "core-write-path": "/docs/performance/core-write-path/",
      "correctness-checkpoints": "/docs/performance/core-write-path/#correctness-checkpoints",
      counters: "/docs/performance/core-write-path/#counters",
      "data-engine-benchmark": "/docs/performance/data-engine/",
      "delivery-size": "/docs/performance/delivery-size/",
      "formula-engine-benchmark": "/docs/performance/formula-engine/",
      "matched-local-regression-check":
        "/docs/performance/benchmark-protocol/#matched-local-regression-check",
      "operation-time": "/docs/performance/xlsx-codec/#operation-time",
      "peak-resident-memory": "/docs/performance/xlsx-codec/#peak-resident-memory",
      "release-retained-engine-memory": "/docs/performance/memory/#release-retained-engine-memory",
      "render-benchmark": "/docs/performance/render/",
      "runtime-resource-ownership": "/docs/performance/memory/#release-retained-engine-memory",
      samples: "/docs/performance/core-write-path/#samples",
      scale: "/docs/performance/core-write-path/#scale",
      "xlsx-codec-benchmark": "/docs/performance/xlsx-codec/",
    },
  },
  "/docs/guides/persistence/": {
    to: "/docs/features/data/persistence/",
    anchors: {
      "large-undo": "/docs/features/data/persistence/#large-undo",
      "see-also": "/docs/features/data/persistence/#see-also",
      "what-your-host-implements": "/docs/features/data/persistence/#what-your-app-implements",
    },
  },
  "/docs/guides/styling/": {
    to: "/docs/features/formatting/styles/",
    anchors: {
      borders: "/docs/features/formatting/styles/#borders",
      cellstyle: "/docs/features/formatting/styles/#cell-styles",
      "css-custom-properties--the-stylesheet":
        "/docs/features/formatting/styles/#css-custom-properties-and-the-stylesheet",
      "number-formats": "/docs/features/formatting/number-formats/",
      "resolution-order": "/docs/features/formatting/styles/#resolution-order",
      "see-also": "/docs/features/formatting/styles/#see-also",
      theme: "/docs/features/formatting/styles/#theme",
      "widget-and-context-menu-styling":
        "/docs/features/formatting/styles/#widget-and-context-menu-styling",
    },
  },
  "/docs/guides/worker-rendering/": {
    to: "/docs/features/worker-rendering/",
    anchors: {
      "automatic-fallback": "/docs/features/worker-rendering/#automatic-fallback",
      "enabling-it": "/docs/features/worker-rendering/#enabling-it",
      "how-it-works": "/docs/features/worker-rendering/#how-it-works",
      "limitation-no-custom-renderers":
        "/docs/features/worker-rendering/#limitation-custom-renderers-draw-in-the-dom-only",
      "raw-string-ids-and-epochs": "/docs/features/worker-rendering/#raw-string-ids-and-epochs",
      "see-also": "/docs/features/worker-rendering/#see-also",
      "verify-it-actually-started": "/docs/features/worker-rendering/#verify-it-actually-started",
    },
  },
  "/docs/guides/xlsx-export/": {
    to: "/docs/import-export/xlsx-export/",
    anchors: {
      "parts-sheetwrite-does-not-model":
        "/docs/import-export/kept-parts-and-round-trips/#parts-sheetwrite-does-not-model",
      "resource-limits": "/docs/import-export/large-files-and-streaming/#resource-limits",
      streaming: "/docs/import-export/large-files-and-streaming/#streaming-functions",
      "table-interchange": "/docs/import-export/xlsx-export/#table-interchange",
      "workbook-interchange": "/docs/import-export/xlsx-export/#workbook-interchange",
    },
  },
  "/docs/reference/events-errors/": {
    to: "/docs/concepts/error-handling/",
    anchors: {
      "event-direction": "/docs/reference/events/#event-direction",
      "recovery-by-boundary": "/docs/concepts/error-handling/#recovery-by-boundary",
      "stable-failure-envelope": "/docs/concepts/error-handling/#stable-failure-envelope",
      "typed-error-index": "/docs/concepts/error-handling/#typed-error-index",
    },
  },
  "/docs/start/choose-an-engine/": {
    to: "/docs/start/engine-families/",
    anchors: {
      "call-the-engine-directly": "/docs/start/engine-families/#call-the-engine-directly",
      "compare-the-builds": "/docs/start/engine-families/#what-each-family-holds",
      "initialize-the-engine": "/docs/start/engine-families/#load-families-up-front",
      "see-also": "/docs/start/engine-families/#see-also",
      "selection-rules": "/docs/start/engine-families/#while-a-family-loads",
    },
  },
};

/**
 * Showcases that were merged into another showcase. The server answers each
 * old URL with a permanent redirect to the showcase that holds its story now,
 * with the fragment of its tab when it became one; `docs:check` proves each
 * target is a registered showcase and each fragment one of its tabs.
 */
export const MOVED_SHOWCASES: Readonly<Record<string, string>> = {
  "/showcases/dashboards/": "/showcases/analysis/#dashboards",
  "/showcases/database/": "/showcases/collaboration/#database",
  "/showcases/engine/": "/showcases/performance/#recalculation",
  "/showcases/functions/": "/showcases/formulas/#functions",
  "/showcases/recalculation/": "/showcases/performance/#recalculation",
  "/showcases/sort/": "/showcases/data-tools/#sort",
};

/**
 * API pages of exports that 0.7.0 removed, of the exports that 0.8.0 moved to
 * `@sheetwrite/core/sync` and `@sheetwrite/charts/svg`, of `@sheetwrite/formulas`,
 * which 0.8.0 merged into `@sheetwrite/wasm`, of `REF_CYCLE`, which 0.8.1
 * removed when circular references started showing 0, of the CSV functions that
 * `openCsv` and `exportCsv` replaced, and of the functions for typed text that
 * `parseCellEntry` replaced. The server answers each old URL with a
 * permanent redirect to the page of what replaces the export; the upgrade
 * guides map old calls to new ones. The map stays apart from `MOVED_PAGES` so
 * the page script, which forwards old headings, does not carry it; `docs:check`
 * proves each target page exists.
 */
export const REMOVED_API_PAGES: Readonly<Record<string, string>> = {
  "/docs/api/charts-register/": "/docs/api/charts/charts-addon/",
  "/docs/api/charts-register/register-charts-backend/": "/docs/api/charts/charts-addon/",
  "/docs/api/charts/register-charts-backend/": "/docs/api/charts/charts-addon/",
  "/docs/api/charts/chart-size/": "/docs/api/charts-svg/chart-size/",
  "/docs/api/charts/chart-svg-options/": "/docs/api/charts-svg/chart-svg-options/",
  "/docs/api/charts/create-chart-renderer/": "/docs/api/charts-svg/create-chart-renderer/",
  "/docs/api/charts/render-chart-svg/": "/docs/api/charts-svg/render-chart-svg/",
  "/docs/api/core-functions/register-function/": "/docs/api/core-functions/functions-addon/",
  "/docs/api/core-functions/unregister-function/": "/docs/api/core-functions/functions-addon/",
  "/docs/api/core/assert-workbook-tables/": "/docs/api/core/validate-workbook-snapshot/",
  "/docs/api/core/valid-workbook-table/": "/docs/api/core/validate-workbook-snapshot/",
  "/docs/api/core/workbook-table-resource-limits/":
    "/docs/api/core/default-workbook-table-resource-limits/",
  "/docs/api/core/cell-align/": "/docs/api/core/alignment/",
  "/docs/api/core/cell-border/": "/docs/api/core/border/",
  "/docs/api/core/cell-borders/": "/docs/api/core/borders/",
  "/docs/api/core/cell-format/": "/docs/api/core/column/",
  "/docs/api/core/cell-style/": "/docs/api/core/style/",
  "/docs/api/core/cell-vertical-align/": "/docs/api/core/alignment/",
  "/docs/api/core/create-grid-from-snapshot/": "/docs/api/core/create-grid/",
  "/docs/api/core/default-delimited-text-resource-limits/": "/docs/api/core/csv-limits/",
  "/docs/api/core/delimited-text-operation/": "/docs/api/core/csv-read-options/",
  "/docs/api/core/delimited-text-options-error/": "/docs/api/core/sheetwrite-error/",
  "/docs/api/core/delimited-text-options/": "/docs/api/core/csv-read-options/",
  "/docs/api/core/delimited-text-resource-error/": "/docs/api/core/sheetwrite-error/",
  "/docs/api/core/delimited-text-resource-limits/": "/docs/api/core/csv-limits/",
  "/docs/api/core/from-csv/": "/docs/api/core/open-csv/",
  "/docs/api/core/is-cell-font-family/": "/docs/api/core/font-style/",
  "/docs/api/core/legacy-full-width-data-source/": "/docs/api/core/data-source/",
  "/docs/api/core/legacy-row-loader/": "/docs/api/core/data-source/",
  "/docs/api/core/legacy-row-page/": "/docs/api/core/data-source-page/",
  "/docs/api/core/parse-cell-input/": "/docs/api/core/parse-cell-entry/",
  "/docs/api/core/parse-cell-literal-input/": "/docs/api/core/parse-cell-entry/",
  "/docs/api/core/parse-csv/": "/docs/api/core/preview-csv/",
  "/docs/api/core/parse-currency-input/": "/docs/api/core/parse-cell-entry/",
  "/docs/api/core/parse-date-input/": "/docs/api/core/parse-cell-entry/",
  "/docs/api/core/ref-cycle/": "/docs/api/core/store/",
  "/docs/api/core/revision-adapter/": "/docs/api/core-history/history-storage-adapter/",
  "/docs/api/core/revision-coordinator-event/": "/docs/api/core-history/history-archive/",
  "/docs/api/core/revision-coordinator-options/": "/docs/api/core-history/history-archive-options/",
  "/docs/api/core/revision-coordinator/": "/docs/api/core-history/history-archive/",
  "/docs/api/core/revision-restore-request/": "/docs/api/core-history/history-archive/",
  "/docs/api/core/revision-restore-response/": "/docs/api/core-history/history-archive/",
  "/docs/api/core/revision-summary/": "/docs/api/core-history/history-version/",
  "/docs/api/core/sanitize-hyperlink-style/": "/docs/api/core/style/",
  "/docs/api/core/set-chart-renderer-factory/": "/docs/api/core/sheetwrite-addon-context/",
  "/docs/api/core/set-chart-view-provider-factory/": "/docs/api/core/sheetwrite-addon-context/",
  "/docs/api/core/set-xlsx-table-export-backend/": "/docs/api/core/sheetwrite-addon-context/",
  "/docs/api/core/set-xlsx-table-import-backend/": "/docs/api/core/sheetwrite-addon-context/",
  "/docs/api/core/set-xlsx-workbook-backend/": "/docs/api/core/sheetwrite-addon-context/",
  "/docs/api/core/sheetwrite-engine/": "/docs/api/core/engine-options/",
  "/docs/api/core/snapshot-grid-options/": "/docs/api/core/create-grid-options/",
  "/docs/api/core/to-csv-stream/": "/docs/api/core/export-csv/",
  "/docs/api/core/to-csv/": "/docs/api/core/export-csv/",
  "/docs/api/core/to-tsv-stream/": "/docs/api/core/export-csv/",
  "/docs/api/core/to-tsv/": "/docs/api/core/export-csv/",
  "/docs/api/formulas/": "/docs/api/wasm/",
  "/docs/api/formulas/cell-out/": "/docs/api/wasm/cell-out/",
  "/docs/api/formulas/cell-snapshot/": "/docs/api/wasm/cell-snapshot/",
  "/docs/api/formulas/cell-store/": "/docs/api/wasm/cell-store/",
  "/docs/api/formulas/check-formula-syntax/": "/docs/api/wasm/check-formula-syntax/",
  "/docs/api/formulas/create-engine/": "/docs/api/wasm/create-engine/",
  "/docs/api/formulas/distinct-column/": "/docs/api/wasm/distinct-column/",
  "/docs/api/formulas/engine-instance/": "/docs/api/wasm/engine-instance/",
  "/docs/api/formulas/formula-syntax-error/": "/docs/api/wasm/formula-syntax-error/",
  "/docs/api/formulas/formula-tokens/": "/docs/api/wasm/formula-tokens/",
  "/docs/api/formulas/function-names/": "/docs/api/wasm/function-names/",
  "/docs/api/formulas/init-input/": "/docs/api/wasm/init-input/",
  "/docs/api/formulas/init-output/": "/docs/api/wasm/init-output/",
  "/docs/api/formulas/init-sync/": "/docs/api/wasm/init-sync/",
  "/docs/api/formulas/is-loaded/": "/docs/api/wasm/is-loaded/",
  "/docs/api/formulas/load/": "/docs/api/wasm/load/",
  "/docs/api/formulas/move-formula-axis/": "/docs/api/wasm/formula-after-edit/",
  "/docs/api/formulas/pivot-fields/": "/docs/api/wasm/pivot-fields/",
  "/docs/api/formulas/range-snapshot/": "/docs/api/wasm/range-snapshot/",
  "/docs/api/formulas/shift-formula-axis/": "/docs/api/wasm/formula-after-edit/",
  "/docs/api/formulas/source-snapshot/": "/docs/api/wasm/source-snapshot/",
  "/docs/api/formulas/sync-init-input/": "/docs/api/wasm/sync-init-input/",
  "/docs/api/formulas/translate-formula/": "/docs/api/wasm/translate-formula/",
  "/docs/api/formulas/window-view/": "/docs/api/wasm/window-view/",
  "/docs/api/formulas-wasm/": "/docs/api/wasm-engine-wasm/",
  "/docs/api/wasm/move-formula-axis/": "/docs/api/wasm/formula-after-edit/",
  "/docs/api/wasm/shift-formula-axis/": "/docs/api/wasm/formula-after-edit/",
  "/docs/api/wasm-wasm/": "/docs/api/wasm-engine-wasm/",
  "/docs/api/xlsx-register/": "/docs/api/xlsx/xlsx-addon/",
  "/docs/api/xlsx-register/register-xlsx-backends/": "/docs/api/xlsx/xlsx-addon/",
  "/docs/api/xlsx/register-xlsx-backends/": "/docs/api/xlsx/xlsx-addon/",
  "/docs/api/core/comment-adapter/": "/docs/api/core-sync/comment-adapter/",
  "/docs/api/core/comment-anchor/": "/docs/api/core-sync/comment-anchor/",
  "/docs/api/core/comment-author-ref/": "/docs/api/core-sync/comment-author-ref/",
  "/docs/api/core/comment-coordinator-event/": "/docs/api/core-sync/comment-coordinator-event/",
  "/docs/api/core/comment-coordinator/": "/docs/api/core-sync/comment-coordinator/",
  "/docs/api/core/comment-coordinator-options/": "/docs/api/core-sync/comment-coordinator-options/",
  "/docs/api/core/comment-list-result/": "/docs/api/core-sync/comment-list-result/",
  "/docs/api/core/comment-message/": "/docs/api/core-sync/comment-message/",
  "/docs/api/core/comment-mutation/": "/docs/api/core-sync/comment-mutation/",
  "/docs/api/core/comment-mutation-request/": "/docs/api/core-sync/comment-mutation-request/",
  "/docs/api/core/comment-mutation-response/": "/docs/api/core-sync/comment-mutation-response/",
  "/docs/api/core/comment-thread/": "/docs/api/core-sync/comment-thread/",
  "/docs/api/core/default-sync-coordinator-limits/":
    "/docs/api/core-sync/default-sync-coordinator-limits/",
  "/docs/api/core/document-rebase-result/": "/docs/api/core-sync/document-rebase-result/",
  "/docs/api/core/pending-commit-load-options/": "/docs/api/core-sync/pending-commit-load-options/",
  "/docs/api/core/pending-commit-storage/": "/docs/api/core-sync/pending-commit-storage/",
  "/docs/api/core/presence-actor/": "/docs/api/core-sync/presence-actor/",
  "/docs/api/core/presence-coordinator-event/": "/docs/api/core-sync/presence-coordinator-event/",
  "/docs/api/core/presence-coordinator/": "/docs/api/core-sync/presence-coordinator/",
  "/docs/api/core/presence-coordinator-options/":
    "/docs/api/core-sync/presence-coordinator-options/",
  "/docs/api/core/presence-message/": "/docs/api/core-sync/presence-message/",
  "/docs/api/core/presence-privacy-options/": "/docs/api/core-sync/presence-privacy-options/",
  "/docs/api/core/presence-transport/": "/docs/api/core-sync/presence-transport/",
  "/docs/api/core/rebase-conflict-code/": "/docs/api/core-sync/rebase-conflict-code/",
  "/docs/api/core/rebase-conflict/": "/docs/api/core-sync/rebase-conflict/",
  "/docs/api/core/rebase-document-operations/": "/docs/api/core-sync/rebase-document-operations/",
  "/docs/api/core/sync-activity-state/": "/docs/api/core-sync/sync-activity-state/",
  "/docs/api/core/sync-conflict-recovery/": "/docs/api/core-sync/sync-conflict-recovery/",
  "/docs/api/core/sync-conflict-reload-reason/": "/docs/api/core-sync/sync-conflict-reload-reason/",
  "/docs/api/core/sync-connection-state/": "/docs/api/core-sync/sync-connection-state/",
  "/docs/api/core/sync-coordinator-event/": "/docs/api/core-sync/sync-coordinator-event/",
  "/docs/api/core/sync-coordinator-limits/": "/docs/api/core-sync/sync-coordinator-limits/",
  "/docs/api/core/sync-coordinator/": "/docs/api/core-sync/sync-coordinator/",
  "/docs/api/core/sync-coordinator-options/": "/docs/api/core-sync/sync-coordinator-options/",
  "/docs/api/core/sync-pending-capacity-error/": "/docs/api/core-sync/sync-pending-capacity-error/",
  "/docs/api/core/sync-pending-capacity-state/": "/docs/api/core-sync/sync-pending-capacity-state/",
  "/docs/api/core/sync-pending-queue-limits/": "/docs/api/core-sync/sync-pending-queue-limits/",
  "/docs/api/core/sync-protocol-error-code/": "/docs/api/core-sync/sync-protocol-error-code/",
  "/docs/api/core/sync-protocol-error/": "/docs/api/core-sync/sync-protocol-error/",
  "/docs/api/core/sync-state-snapshot/": "/docs/api/core-sync/sync-state-snapshot/",
  "/docs/api/core/sync-version-gap-request/": "/docs/api/core-sync/sync-version-gap-request/",
  "/docs/api/core/versioned-comment-event/": "/docs/api/core-sync/versioned-comment-event/",
  "/docs/api/core/assert-runtime-resource-snapshot/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/boundary-direction/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/boundary-operation-stats/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/boundary-transfer-kind/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/create-runtime-resource-snapshot/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/decode-store-memory-stats/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/diff-runtime-resource-phases/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/empty-store-memory-stats/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/observe-runtime-memory/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/resource-owner-bytes/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/runtime-memory-observation/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/runtime-resource-operation/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/runtime-resource-phase-delta/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/runtime-resource-phase/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/runtime-resource-schema-version/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/runtime-resource-snapshot/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/store-memory-breakdown/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/store-memory-hash-estimate-version/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/store-memory-protocol-version/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/wasm-memory-owner/": "/docs/api/core/engine-memory-bytes/",
  "/docs/api/core/wasm-memory-owners/": "/docs/api/core/engine-memory-bytes/",
};

/** The URL that replaces an old page and fragment, or undefined for a page that did not move. */
export function movedPageTarget(
  href: string,
  hash = "",
  movedPages: Readonly<Record<string, MovedPage>> = MOVED_PAGES,
): string | undefined {
  const page = movedPages[href];
  if (page === undefined) return undefined;
  const anchor = fragmentId(hash);
  if (anchor.length === 0) return page.to;
  return page.anchors[anchor] ?? `${page.to}#${anchor}`;
}
