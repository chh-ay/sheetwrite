// Diagrams for the showcases' "how it works" sections, one per page, each
// beside the section it explains, drawn with the blueprint kit
// (art/blueprint-layouts.tsx). Every label comes from the section's text.
import { FanFigure, FlowFigure, MergeFigure, TileFigure } from "./blueprint-layouts.js";

/** Analysis: the PivotChart plots the items its pivot keeps, which a filter or an edit can change. */
export function PivotChartDiagram() {
  return (
    <MergeFigure
      sources={[
        { title: "Pivot table", lines: ["Its fields and filters"] },
        { title: "Your edit", lines: ["Change any order"] },
      ]}
      steps={[
        { title: "The pivot's items", lines: ["Each month it keeps"], tone: "accent" },
        { title: "PivotChart", lines: ["Never plots a total"] },
      ]}
      text={{
        title: "The chart is the pivot's PivotChart",
        description:
          "The chart reads the pivot, not its cells. It plots each month that the pivot's filters keep, one line per region, and never a subtotal or a grand total. A filter or your own edit redraws it, as either redraws an Excel PivotChart.",
      }}
    />
  );
}

/** Dashboards: one slicer filters every pivot, chart and card that reaches its column. */
export function DashboardDiagram() {
  return (
    <FanFigure
      note="The pivots compute from the Orders table; the slicer's selection is saved and undone."
      source={{
        title: "Slicer: Region",
        lines: ["Filters each item whose table", "reaches the Region column"],
      }}
      text={{
        title: "How a dashboard filters together",
        description:
          "A dashboard sheet's pivots compute from the Orders table without writing output cells. One slicer on Region filters every pivot, PivotChart and KPI card whose table reaches its column, and its selection is saved and undone. A KPI card shows a data model measure in the slicers' filter context.",
      }}
      tiles={[
        { title: "Pivot", lines: ["Computes from Orders,", "no output cells"], tone: "accent" },
        { title: "PivotChart", lines: ["Filtered with its pivot"], tone: "accent" },
        {
          title: "KPI card",
          lines: ["A measure in the", "slicers' filter context"],
          tone: "accent",
        },
      ]}
    />
  );
}

/** Queries: a refresh loads through the host, runs the steps and writes the table. */
export function QueriesRefreshDiagram() {
  return (
    <FlowFigure
      note="Undo and redo restore the written values with no new source load."
      outcome={{
        from: 3,
        kind: "fail",
        step: {
          title: "Blocked",
          lines: ["A refresh that would grow over", "other cells writes nothing"],
          tone: "danger",
        },
      }}
      steps={[
        {
          title: "Your fetchSource",
          lines: ["Your credentials and network rules"],
          tone: "muted",
        },
        { title: "Source", lines: ["The CSV feed"] },
        { title: "Steps", lines: ["Large orders: keep $1,500 or more"], tone: "accent" },
        { title: "Table", lines: ["Written on the sheet"] },
      ]}
      text={{
        title: "What a refresh does",
        description:
          "A refresh loads the source only through your fetchSource callback, with your credentials and network rules, runs the saved steps, such as Large orders keeping orders of $1,500 or more, and writes the table. Undo and redo restore the written values without another source load. A refresh that would grow a table over other cells writes nothing.",
      }}
    />
  );
}

/** Sort: sorting the cells moves rows; sorting the view only changes the order shown. */
export function SortModesDiagram() {
  return (
    <TileFigure
      columns={2}
      text={{
        title: "Sorting the cells versus sorting only the view",
        description:
          "Sorting the cells moves values, formulas, styles and notes with their row; a formula that reads its own row keeps reading it, formulas outside the range read the new order, and collaborators receive the sort as one transaction. Sorting only the view leaves the cells in place; the view sort is saved with the sheet and exports to Excel as its sort state.",
      }}
      tiles={[
        {
          title: "Sort the cells",
          lines: ["Each row moves with all it holds;", "other formulas read the new order"],
          tone: "accent",
        },
        {
          title: "Sort the view only",
          lines: ["The cells stay where they are.", "Saved and exported with the sheet"],
        },
      ]}
    />
  );
}

/** Functions: which run in the primary module, and which load with a family. */
export function FunctionFamiliesDiagram() {
  return (
    <TileFigure
      columns={2}
      note="A formula whose family is still loading shows `#GETTING_DATA`, then calculates."
      text={{
        title: "Where the functions run",
        description:
          "Every function runs in @sheetwrite/wasm. LOOKUP and the information functions are in its primary module. The engineering and financial functions, the Excel 2007 statistics names, byte text, the new math functions and GETPIVOTDATA are in the engineering, finance, stats, text, math and pivot families, which load the first time a formula calls them.",
      }}
      tiles={[
        {
          eyebrow: "Primary module",
          title: "@sheetwrite/wasm",
          lines: ["LOOKUP, information"],
        },
        {
          eyebrow: "Engine families",
          title: "On first use",
          lines: ["Engineering, finance, Excel 2007", "statistics, byte text, GETPIVOTDATA"],
          tone: "accent",
        },
      ]}
    />
  );
}

/** Version history: committed edits become versions; a restore is one more edit. */
export function VersionsDiagram() {
  return (
    <FlowFigure
      note="The first compare loads a small WebAssembly module."
      outcome={{
        from: 0,
        kind: "fail",
        step: { title: "Not committed", lines: ["Never reaches a version"], tone: "muted" },
      }}
      steps={[
        { title: "Committed edits", lines: ["Each with its author"] },
        { title: "Authority", lines: ["Journals each change", "in the archive"], tone: "accent" },
        { title: "Chunks", lines: ["Content-addressed;", "unchanged cells shared"] },
        { title: "Restore", lines: ["One undoable change,", "one synced transaction"] },
      ]}
      text={{
        title: "How versions are kept",
        description:
          "The document authority journals each committed change in the archive with its author; edits that are not committed never reach a version. Versions are stored in content-addressed chunks, so unchanged cells are shared between versions. A restore is one undoable change and one synced transaction, so a collaborator's client receives it like any other edit.",
      }}
    />
  );
}

/** Formulas: one engine, its families loading on first use, then the grid calculates. */
export function EngineApiDiagram() {
  return (
    <MergeFigure
      sources={[
        { title: "@sheetwrite/wasm", lines: ["Primary module"] },
        { title: "Engine families", lines: ["Load on first use"] },
      ]}
      steps={[
        {
          title: "Initialize",
          code: ["initSheetwrite()"],
          lines: ["Once, before the first grid"],
          tone: "accent",
        },
        {
          title: "Create the grid",
          code: ["createGrid(host, { workbook })"],
          lines: ["Every function calculates"],
        },
      ]}
      text={{
        title: "One engine, loaded by family",
        description:
          "@sheetwrite/wasm is the one formula engine. initSheetwrite loads its primary module once, before you create a grid; each family of functions loads the first time a formula needs it, and the grid then calculates every function.",
      }}
    />
  );
}

/** Browser database: what IndexedDB keeps, and what comes back on reopen. */
export function StorageDiagram() {
  return (
    <MergeFigure
      note="Crossing either bound of the operation tail folds it into one compacted snapshot record."
      sources={[
        { eyebrow: "IndexedDB", title: "Snapshot", lines: ["Compacted state"] },
        { title: "Operation tail", lines: ["Capped by records and bytes"] },
        { title: "Pending queue", lines: ["Unacknowledged commits,", "kept durably"] },
      ]}
      steps={[
        {
          title: "Reopen or reload",
          lines: ["Committed state and pending", "queue come back exactly once"],
          tone: "accent",
        },
      ]}
      text={{
        title: "What the browser database keeps",
        description:
          "IndexedDB holds a snapshot record and an operation tail capped by record count and bytes; crossing either bound folds the tail into one compacted snapshot record. Unacknowledged local commits wait in a durable pending queue. Closing and reopening the session brings back committed state and the pending queue exactly once.",
      }}
    />
  );
}

/** Host-owned rows: the insert is one commit; the values follow in bounded batches. */
export function HostImportDiagram() {
  return (
    <FlowFigure
      note="One Grid transaction accepts a bounded number of operations."
      steps={[
        { title: "Insert 10,000 rows", lines: ["One commit"], tone: "accent" },
        { title: "50,000 values", lines: ["In batches of 1,800 rows"] },
        { title: "Six batches", lines: ["Five of 1,800 rows, then 1,000"] },
      ]}
      text={{
        title: "How the 10,000-row import loads",
        description:
          "Inserting the 10,000 rows is one commit. Their 50,000 cell values then load in batches of 1,800 rows, because one Grid transaction accepts a bounded number of operations.",
      }}
    />
  );
}

/** Data tools: what each guarded column does with an edit that breaks its rule. */
export function DataGuardsDiagram() {
  return (
    <FanFigure
      source={{ title: "An edit to a guarded column", lines: ["Checked before it is stored"] }}
      text={{
        title: "What the guarded columns do with an edit",
        description:
          "Each edit to a guarded column is checked before it is stored. Status takes a value from its list; Lost is saved with a note. Units takes a whole number from 1 to 250, so −5 is rejected. Freight above $200 is saved, with a warning to review it, so $350 lands with a warning. Order ID is locked: only a manager can change it.",
      }}
      tiles={[
        { eyebrow: "Status", title: "Lost saved", lines: ["With a note: not on the list"] },
        {
          eyebrow: "Units",
          title: "−5 rejected",
          lines: ["A whole number from 1 to 250"],
          tone: "danger",
        },
        { eyebrow: "Freight", title: "$350 saved", lines: ["With a warning to review it"] },
        {
          eyebrow: "Order ID",
          title: "Locked",
          lines: ["Only a manager can change it"],
          tone: "muted",
        },
      ]}
    />
  );
}
