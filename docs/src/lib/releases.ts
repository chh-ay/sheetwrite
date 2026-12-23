/**
 * Releases with a release post, newest first. The release pull request adds
 * one entry together with its `releases/<version>.md` post; the header
 * version link, the sidebar, the version strip on each post and the release
 * figures read this list, so a new version shows everywhere at once. The next
 * release may be listed ahead of its publication with `unreleased: true`: its
 * post and the release list show it as "(next)", while the header, the
 * latest-release card and the landing keep the newest published release.
 */

/** One highlight in a post's summary figure: its number or one-word change, its title and up to two short lines. */
type ReleaseTile = readonly [lead: string, title: string, lines: readonly string[]];

/**
 * A release's figures, drawn by `art/docs-release-art.tsx`. Every number and
 * claim comes from the post's Highlights and Changes sections.
 */
interface ReleaseFigure {
  /** Its card on the Releases index: a title and up to two lines that read without the post. */
  readonly headline: readonly [title: string, lines: readonly string[]];
  /** The post's summary figure: one tile per highlight. */
  readonly tiles: readonly ReleaseTile[];
  /** The heading id the summary follows; the lead paragraph when absent. */
  readonly after?: string;
}

interface PublishedRelease {
  readonly version: string;
  readonly unreleased?: false;
  /** Publication date on npm, `YYYY-MM-DD`. */
  readonly date: string;
  /** One line for the sidebar card and the release list. */
  readonly summary: string;
  /** The changes a minor release leads with; the landing lists the newest set. */
  readonly highlights?: readonly string[];
  readonly figure: ReleaseFigure;
}

/** The next release, before the release pull request dates it. */
interface UnreleasedRelease {
  readonly version: string;
  readonly unreleased: true;
  readonly summary: string;
  readonly highlights?: readonly string[];
  readonly figure: ReleaseFigure;
}

type Release = PublishedRelease | UnreleasedRelease;

const RELEASES: readonly Release[] = [
  {
    version: "0.9.0",
    unreleased: true,
    summary:
      "Saved workbooks that open again, undo that keeps your work, more formulas with Excel's results, CSV files and Insert Function.",
    highlights: [
      "Workbooks that 0.8.1 saved and could not open again open now",
      "Undo that brings back every step, and leaves alone what others have written since",
      "Excel files with hidden columns, overlapping merges or unreadable formulas open",
      "Running balances of any length, lists as criteria, and many more results as in Excel",
      "Insert Function with its arguments, and rows and columns that can be dragged",
      "CSV files with a preview, and PivotCharts from Excel",
    ],
    figure: {
      headline: ["Saved work stays", ["Workbooks open again, and", "undo keeps every step"]],
      tiles: [
        ["Opens again", "Saved workbooks", ["Merges, tables and sizes", "no longer lock you out"]],
        ["Every step", "Undo", ["Also beside other", "people's edits"]],
        ["Any length", "Running balances", ["Were #NUM! after", "256 rows"]],
        ["Step by step", "Insert Function", ["Each argument explained,", "with its value"]],
        ["CSV", "Files", ["Open with a preview,", "correct what was guessed"]],
      ],
      after: "highlights",
    },
  },
  {
    version: "0.8.1",
    date: "2026-12-19",
    summary:
      "Circular references and text read as in Excel, six more Excel functions, a faster start, Node 26.15.1 for a security fix, and one spacing scale for the grid's UI.",
    highlights: [
      "Node 26.15.1 is the oldest supported Node, for a critical flaw in JSON.parse",
      "Circular references show 0 as in Excel, with the status bar's cell and Excel's warning",
      "RANDARRAY, ENCODEURL, FILTERXML, PHONETIC, EUROCONVERT and USDOLLAR",
      "VALUE, DATEVALUE, TIMEVALUE, CHAR, CODE and wildcards that read text as Excel does",
      "Spills down a whole column, matrices up to 1,024 × 1,024, and LAMBDA recursion 226 calls deep",
      "A sheet that looks ready sooner, and faster writes of many cells in one transaction",
      "Menus, dialogs and panes on one 4-point spacing scale, with motion as they open and close",
    ],
    figure: {
      headline: ["Excel's results", ["Circular references, text", "and six more functions"]],
      tiles: [
        ["0", "Circular references", ["A loop shows 0, and the", "status bar names its cell"]],
        ["6 functions", "Formulas", ["RANDARRAY, FILTERXML,", "EUROCONVERT and more"]],
        ["133 ms", "Start", ["The sheet looks ready,", "instead of 284 ms"]],
        ["26.15.1", "Node", ["The oldest supported Node,", "for a JSON.parse flaw"]],
      ],
    },
  },
  {
    version: "0.8.0",
    date: "2026-12-16",
    summary:
      "Every function and pivot in one engine that loads by family, Excel's PivotTables, a DAX data model, conditional formatting and chart types.",
    highlights: [
      "Every function, LAMBDA, pivot table and data model in one engine that loads its function families on first use",
      "PivotTables as in Excel: Show Values As, grouping, calculated fields, report layouts, slicers and timelines, kept in XLSX",
      "Power Pivot's data model: DAX measures, calculated columns and hierarchies, in Excel's own data model in XLSX, with Excel's model-only tables and Data Model PivotTables",
      "Excel's conditional formatting: every rule type, data bars, colour scales, icon sets, the Rules Manager and a live preview",
      "Stacked, combo and radar charts, chart formatting, table styles, Excel's alignment options and the ribbon's KeyTips",
      "Typed error values, Excel's coercion and lookups, the range operator and trim references, View › Split, zoom from 10 % to 400 % and right-to-left sheets",
      "Faster File > Open and XLSX save, dashboards, charts and pivot UI as add-ons, and grid UI that loads on first use",
    ],
    figure: {
      headline: ["One engine", ["Every function and pivot,", "loaded by family"]],
      tiles: [
        ["15 families", "Engine", ["Every function and pivot,", "each family on first use"]],
        [
          "Show Values As",
          "PivotTables",
          ["Grouping, calculated fields", "and layouts, kept in XLSX"],
        ],
        ["DAX", "Data model", ["Measures, calculated columns", "and hierarchies, as Excel's"]],
        [
          "Rules Manager",
          "Conditional formatting",
          ["Every rule type, data bars,", "scales and icon sets"],
        ],
        ["Combo, radar", "Charts", ["Stacked, combo and radar,", "formatted as in Excel"]],
        ["#N/A", "Excel's values", ["Typed errors, coercion", "and lookups as in Excel"]],
        ["−34%", "File > Open", ["A million-cell workbook", "in Bun, 1.2 s from 1.8 s"]],
        ["35 files", "Node import", ["Instead of 157 for", "a fresh import of core"]],
      ],
      after: "highlights",
    },
  },
  {
    version: "0.7.4",
    date: "2026-12-01",
    summary:
      "Excel's chart split and name box, colour pickers inside Format Cells, and dashboard slicers that show every value.",
    highlights: [
      "Insert › Chart splits and places the selection as Excel does, including multi-range selections",
      "A name box that takes unions, goes to and defines names, and shows the name of a selected range",
      "Presence flags that keep a collaborator's name off cell text",
      "Format Cells colour pickers that open inside the dialog",
      "Dashboard slicers that show every value, and PIVOTBY and GROUPBY blanks as in Excel",
    ],
    figure: {
      headline: ["Excel's behaviour", ["Charts and the name box", "work as Excel's do"]],
      tiles: [
        ["Categories", "Charts", ["Leading date or text columns", "label the categories"]],
        ["Names", "Name box", ["Go to and define names,", "Excel's invalid-reference alert"]],
        ["Inside", "Format Cells", ["Colour pickers open under", "the Color box, in the dialog"]],
        ["Every value", "Slicers", ["Values beside Clear,", "no row cut off"]],
      ],
    },
  },
  {
    version: "0.7.3",
    date: "2026-11-30",
    summary:
      "Fixes for two 0.7.2 regressions, a usable phone layout, and Excel's menu names and alerts.",
    highlights: [
      "The formula bar and name box keep their one-line size outside the shell again",
      "Format Cells' Alignment, Font, Border and Fill tabs laid out as Excel's, with a live preview",
      "A ribbon, find bar, menus, sheet tabs, AutoFilter and Format Cells that fit a phone screen",
      "Formula assist that keeps its suggestion when you type before it has loaded",
      "A glyph and Excel's name for every menu command, and Excel's merged-sort and delete-sheet alerts",
    ],
    figure: {
      headline: [
        "Fixes and phones",
        ["Two 0.7.2 regressions fixed,", "and a layout that fits phones"],
      ],
      tiles: [
        ["Fixed", "Formula bar", ["One line again when mounted", "outside the shell"]],
        [
          "Excel's layout",
          "Format Cells",
          ["Alignment, Font, Border and", "Fill, with a live preview"],
        ],
        ["Touch", "Phones", ["Ribbon, menus, find bar and", "Format Cells fit the screen"]],
        ["Excel's names", "Menus", ["A glyph for every command,", "and Excel's alerts"]],
      ],
    },
  },
  {
    version: "0.7.2",
    date: "2026-11-29",
    summary:
      "One design system for every control, redesigned dialogs, and skeletons on slow devices.",
    highlights: [
      "Dialogs on one layout, each with a header, a close button and one primary button",
      "A redesigned Find & Replace bar with the match count in the field and Find All results in a table",
      "Skeletons and loading states, so slow devices show no blank screen",
      "One set of CSS tokens that sizes and colors every control, and a Theme accent color",
    ],
    figure: {
      headline: ["One design system", ["Every control from a few", "CSS tokens, with an accent"]],
      tiles: [
        [
          "1 layout",
          "Dialogs",
          ["Scrim, header and one primary", "button; new Keyboard shortcuts"],
        ],
        ["Icons", "Find & Replace", ["Match count in the field,", "Find all in a table"]],
        ["94 s → 2 s", "Skeletons", ["Blank time of a 1 MB XLSX", "import at 6× CPU slowdown"]],
        ["py · px · accent", "CSS tokens", ["A few inputs size and", "colour every control"]],
      ],
    },
  },
  {
    version: "0.7.1",
    date: "2026-11-29",
    summary: "Redesigned side panels, Version History in plain words, and resizable panels.",
    highlights: [
      "One layout for every side panel, with a header, titled sections and cards",
      "Version History that names sheet settings in words and shows values in the cell's number format",
      "Side panels you can resize, and full-width panels on phones",
      "A taller name box and formula bar: 32 px, and 44 px on touch screens",
    ],
    figure: {
      headline: ["Side panels", ["One layout, resizable,", "full width on phones"]],
      tiles: [
        ["1 layout", "Side panels", ["Header, sections and cards,", "in both themes"]],
        [
          "Plain words",
          "Version History",
          ["Settings by name, values", "in the cell's number format"],
        ],
        ["280–720 px", "Resizable panels", ["Drag the inner edge,", "or use the keyboard"]],
        ["Full width", "Panels on phones", ["A panel covers a grid", "narrower than 600 px"]],
      ],
    },
  },
  {
    version: "0.7.0",
    date: "2026-11-28",
    summary:
      "Dashboards, a data model with measures, in-place sort, linked workbooks and version history.",
    highlights: [
      "Dashboards with pivots, slicers, PivotCharts and KPI cards over a data model with measures",
      "Sort that moves the cells, linked workbooks, saved queries and version history",
      "Excel's editing: AutoFilter, cut and paste that moves cells, Paste Special and Data Validation",
      "Formula assist, which suggests the rest of a formula from the workbook",
    ],
    figure: {
      headline: ["Dashboards", ["Pivots, slicers, PivotCharts and", "KPI cards on one sheet"]],
      tiles: [
        [
          "12 columns",
          "Dashboards",
          ["Pivots, slicers, PivotCharts and", "KPI cards on one sheet"],
        ],
        ["CALCULATE", "Data model", ["Related tables, and", "measures in pivots"]],
        ["In place", "Sort", ["Moves the cells, as", "Excel's Sort does"]],
        ["[Budget.xlsx]", "Linked workbooks", ["Formulas read the", "values a link saved"]],
        ["Power Query M", "Saved queries", ["Refresh tables from", "CSV, JSON or your data"]],
        ["Restore", "Version history", ["Save, compare and", "restore versions"]],
      ],
      after: "highlights",
    },
  },
  {
    version: "0.6.1",
    date: "2026-10-30",
    summary: "Faster data-grid edits, paged scrolling, text lookups and XLSX rejects.",
    figure: {
      headline: ["Data-grid edits", ["As fast as 0.5.4 again"]],
      tiles: [
        ["0.79×", "Data-grid edits", ["The time of 0.6.0,", "the same as 0.5.4"]],
        ["0.60×", "Paged scrolling", ["Back to evicted pages,", "the time of 0.6.0"]],
        ["9–17%", "Faster text lookups", ["Over 1,000 text cells,", "against 0.5.4"]],
        [
          "0.84×",
          "XLSX safety rejects",
          ["Too much expansion is rejected", "before any part is read"],
        ],
      ],
    },
  },
  {
    version: "0.6.0",
    date: "2026-10-30",
    summary:
      "Charts, pivot tables, reference operators, iterative calculation and an Excel-style ribbon.",
    highlights: [
      "Charts that follow their cells, with an optional SVG renderer",
      "Pivot tables that the full engine updates after each edit",
      "Reference operators, OFFSET and INDIRECT, and iterative calculation",
      "An Excel-style ribbon, and XLSX files that keep the parts Sheetwrite does not model",
    ],
    figure: {
      headline: ["Charts", ["Column, bar, line, area, pie,", "doughnut and scatter"]],
      tiles: [
        ["7", "Chart types", ["Column, bar, line, area, pie,", "doughnut and scatter"]],
        ["Pivots", "Pivot tables", ["Insert and edit from the ribbon;", "kept in XLSX files"]],
        ["3-D", "More formulas", ["Intersection, union, 3-D", "references, OFFSET, INDIRECT"]],
        ["Cycles", "Iterative calculation", ["Circular references", "with Excel's settings"]],
        ["Ribbon", "Excel-style ribbon", ["A grouped context menu, notes,", "status line totals"]],
        ["Kept", "XLSX parts", ["Charts, pivots, images and VBA", "written back unchanged"]],
      ],
    },
  },
  {
    version: "0.5.4",
    date: "2026-10-24",
    summary: "No more references to unpublished source maps.",
    figure: {
      headline: ["Source maps", ["No references to source map", "files the packages don't ship"]],
      tiles: [
        ["0", "Missing source maps", ["No .map references to files", "the packages don't ship"]],
        ["Bars", "Size charts", ["Before and after bars", "for each package"]],
      ],
    },
  },
  {
    version: "0.5.3",
    date: "2026-10-24",
    summary: "Readable published JavaScript and package READMEs for every package manager.",
    figure: {
      headline: ["Readable package code", ["Stack traces point", "to real lines"]],
      tiles: [
        ["Readable", "Package code", ["Stack traces point", "to real lines"]],
        ["4", "Install commands", ["npm, pnpm, Yarn and Bun on", "every package README"]],
      ],
    },
  },
  {
    version: "0.5.2",
    date: "2026-10-23",
    summary: "Smaller packages, lower CSV import memory and shifted shortcuts.",
    figure: {
      headline: ["Smaller packages", ["Downloads 4.5% smaller,", "installs 13.2% smaller"]],
      tiles: [
        ["4.5%", "Smaller downloads", ["Installs are 13.2% smaller too"]],
        ["21 MiB", "Less CSV memory", ["Peak for a 1,000,000-row import,", "9.6% lower"]],
        ["Fixed", "Shifted shortcuts", ["Mod+Shift+1 runs when the", "browser reports !"]],
        ["Patched", "Build runtimes", ["Bun 1.4.4 and Node 26.12.1", "fix a Brotli vulnerability"]],
      ],
    },
  },
  {
    version: "0.5.1",
    date: "2026-10-18",
    summary: "Typed shortcuts, command feedback and faster column sums.",
    figure: {
      headline: ["Typed shortcuts", ["Platform-aware labels", "in menus and toolbars"]],
      tiles: [
        ["⌘⇧K", "Typed shortcuts", ["Platform-aware labels", "in menus and toolbars"]],
        ["Busy", "Command feedback", ["Busy states and visible errors", "on built-in buttons"]],
        ["2×", "Faster column sums", ["About twice as fast as 0.5.0"]],
        ["Docs", "Redesigned docs", ["A task-focused home", "and grouped navigation"]],
      ],
    },
  },
  {
    version: "0.5.0",
    date: "2026-10-17",
    summary: "Full formula engine, spill references, large undo and conflict recovery.",
    highlights: [
      "Array arithmetic and spill references in both engines",
      "Large undo through compressed restores and atomic sync batches",
      "Host-owned rows with stable IDs and per-record deltas",
      "Faster formula kernels, bulk loading, and streamed CSV and XLSX imports",
    ],
    figure: {
      headline: [
        "Full formula engine",
        ["Grouping, pivots, stats, finance,", "regex and reshaping functions"],
      ],
      tiles: [
        [
          "LAMBDA",
          "Full formula engine",
          ["Grouping, pivots, stats, finance,", "regex and reshaping functions"],
        ],
        ["A1#", "Spill references", ["=SUM(A1#) and ={1,2;3,4}", "in both engines"]],
        ["1 step", "Large undo", ["A very large clear undoes", "as one history step"]],
        [
          "No reload",
          "Conflict recovery",
          ["recoverConflict() recovers a", "conflict on the live Grid"],
        ],
        ["38 MiB", "Engine memory", ["Down from 173 MiB once a", "million-row sheet is cleared"]],
        ["52%", "Faster CSV import", ["XLSX import 38% faster;", "loading 26–35% faster"]],
      ],
    },
  },
];

/** Dates read as "Oct 18, 2026"; the registry keeps ISO dates for `<time>`. */
function releaseDate(release: PublishedRelease): string {
  return new Date(`${release.date}T00:00:00Z`).toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    year: "numeric",
    timeZone: "UTC",
  });
}

/** A release's name in lists: its date when published, "(next)" before. */
function releaseLabel(release: Release): string {
  return release.unreleased === true
    ? `${release.version} (next)`
    : `${release.version} · ${releaseDate(release)}`;
}

const PUBLISHED_RELEASES = RELEASES.filter(
  (release): release is PublishedRelease => release.unreleased !== true,
);

/**
 * The newest published release: the header, the release card and the landing
 * name it, and the landing lists its highlights.
 */
const LATEST_RELEASE = PUBLISHED_RELEASES[0] as PublishedRelease;

if (LATEST_RELEASE.highlights === undefined) {
  throw new Error(
    `Release ${LATEST_RELEASE.version} needs highlights: the landing lists the newest release's highlights.`,
  );
}
const LATEST_HIGHLIGHTS: readonly string[] = LATEST_RELEASE.highlights;

const RELEASES_HREF: string = "/docs/releases/";

function releaseHref(version: string): string {
  return `${RELEASES_HREF}${version}/`;
}

/** The major and minor version; patch releases share the same feature set. */
function minorVersion(version: string): string {
  return version.replace(/\.\d+$/, "");
}

interface ReleaseContext {
  readonly release: Release;
  readonly newer?: Release;
  readonly older?: Release;
}

/** The release a docs path belongs to, with its neighbours in time. */
function releaseContext(active_href: string | undefined): ReleaseContext | undefined {
  const index = RELEASES.findIndex((release) => releaseHref(release.version) === active_href);
  if (index === -1) return undefined;
  return {
    release: RELEASES[index] as Release,
    newer: RELEASES[index - 1],
    older: RELEASES[index + 1],
  };
}

/**
 * What the site's pages show of the registry, resolved when the docs are
 * generated (`generated/release-facts.json`): the header version, the
 * latest-release card, the landing's highlights and the sidebar's release
 * links. Pages read these strings, so the registry and its helpers stay out
 * of the browser bundles.
 */
function releaseFacts() {
  return {
    releasesHref: RELEASES_HREF,
    latest: {
      version: LATEST_RELEASE.version,
      date: LATEST_RELEASE.date,
      dateLabel: releaseDate(LATEST_RELEASE),
      summary: LATEST_RELEASE.summary,
      href: releaseHref(LATEST_RELEASE.version),
    },
    highlighted: {
      version: LATEST_RELEASE.version,
      highlights: LATEST_HIGHLIGHTS,
      href: releaseHref(LATEST_RELEASE.version),
    },
    links: [
      { label: "All releases", href: RELEASES_HREF },
      ...RELEASES.map((release) => ({
        label: releaseLabel(release),
        href: releaseHref(release.version),
      })),
    ],
  };
}

export {
  LATEST_RELEASE,
  RELEASES,
  RELEASES_HREF,
  minorVersion,
  releaseContext,
  releaseDate,
  releaseFacts,
  releaseHref,
  releaseLabel,
  type PublishedRelease,
  type Release,
  type ReleaseContext,
};
