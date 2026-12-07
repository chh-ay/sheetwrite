// Insert › Filters › Slicer and Timeline on a worksheet, and Excel's
// contextual Slicer and Timeline tabs, which show while a slicer or timeline
// is selected; all with the pivots add-on. Each change saves the selected
// object as one undo step.

import { dialogHostOf, selectedSlicerOf } from "../grid-dialogs.js";
import { loadPanels } from "../panels/panel-loader.js";
import { selectedPivot } from "../panels/selected-pivot.js";
import { pivotsInstalled } from "../pivot-ui.js";
import { applySlicerStyle } from "../slicer-style.js";
import type { Grid } from "../types/grid.js";
import type { SheetSlicer, Slicer, Timeline } from "../types/slicer.js";
import type { ApplyTransactionResult } from "../types/transaction.js";
import type {
  RibbonButtonSpec,
  RibbonCheckSpec,
  RibbonFieldSpec,
  RibbonGallerySpec,
  RibbonTabSpec,
} from "./command-spec.js";

/** CSS pixels per inch: Excel's ribbon measures slicers in inches. */
const PIXELS_PER_INCH = 96;
/** Excel's default button height, 0.26 inch. */
const DEFAULT_BUTTON_HEIGHT = 25;
/** Excel's Columns range. */
const MAX_COLUMNS = 20_000;
const BAD_NUMBER = "The value you entered is not valid.";

/** Insert › Filters › Slicer or Timeline: the panel of the PivotTable at the active cell. */
const insert = (kind: SheetSlicer["kind"]) => async (grid: Grid) =>
  (await loadPanels(grid)).openSlicerPanel(grid, kind);

/** Insert › Filters › Timeline, on a worksheet whose active cell is in a PivotTable. */
export const INSERT_TIMELINE: RibbonButtonSpec = {
  kind: "button",
  id: "insertTimeline",
  label: "Timeline",
  icon: "timeline",
  availability: "edit",
  large: true,
  run: insert("timeline"),
  available: (grid) => pivotsInstalled() && selectedPivot(grid) !== null,
};

/**
 * Excel's PivotTable Analyze › Filter, for the PivotTable at the active cell:
 * Insert Slicer and Insert Timeline open the same lists as Insert › Filters,
 * and Filter Connections the slicers and timelines that may filter it.
 */
export const PIVOT_FILTER_CONTROLS: readonly RibbonButtonSpec[] = [
  {
    kind: "button",
    id: "pivotInsertSlicer",
    label: "Insert Slicer",
    icon: "slicer",
    availability: "edit",
    large: true,
    run: insert("slicer"),
  },
  {
    kind: "button",
    id: "pivotInsertTimeline",
    label: "Insert Timeline",
    icon: "timeline",
    availability: "edit",
    large: true,
    run: insert("timeline"),
  },
  {
    kind: "button",
    id: "filterConnections",
    label: "Filter Connections",
    icon: "filterConnections",
    availability: "edit",
    large: true,
    run: async (grid) => (await loadPanels(grid)).openFilterConnections(grid),
  },
];

/** Save the selected slicer or timeline with `change`; null when none is selected. */
function save(
  grid: Grid,
  change: (slicer: SheetSlicer) => SheetSlicer,
): ApplyTransactionResult | null {
  const slicer = selectedSlicerOf(grid);
  return slicer === null ? null : grid.setSlicer(change(slicer));
}

/** A length in inches, as Excel's ribbon shows it, to two places; the box shows the `"` after it. */
const inches = (pixels: number): string => (pixels / PIXELS_PER_INCH).toFixed(2);

/** Excel's spin buttons move a length by a hundredth of an inch. */
const INCH_SPIN = { step: 0.01, unit: '"' } as const;

/** Typed inches (with or without the `"`), as CSS pixels; null when not a positive number. */
function pixels_of(text: string): number | null {
  const value = Number(text.trim().replace(/"$/, ""));
  return Number.isFinite(value) && value > 0 ? Math.round(value * PIXELS_PER_INCH) : null;
}

/** A field over one length of the selected object, in inches. */
function length_field(
  id: string,
  label: string,
  read: (slicer: SheetSlicer, grid: Grid) => number | undefined,
  write: (slicer: SheetSlicer, pixels: number) => SheetSlicer,
): RibbonFieldSpec {
  return {
    kind: "field",
    id,
    label,
    chars: 6,
    availability: "edit",
    spin: INCH_SPIN,
    read: (grid) => {
      const slicer = selectedSlicerOf(grid);
      const value = slicer === null ? undefined : read(slicer, grid);
      return value === undefined ? "" : inches(value);
    },
    apply: (grid, value) => {
      const pixels = pixels_of(value);
      if (pixels === null) return BAD_NUMBER;
      return save(grid, (slicer) => write(slicer, pixels))?.status === "rejected"
        ? BAD_NUMBER
        : null;
    },
  };
}

/** The Caption box of the Slicer and Timeline tabs. */
const caption_field = (id: string, label: string): RibbonFieldSpec => ({
  kind: "field",
  id,
  label,
  chars: 12,
  availability: "edit",
  read: (grid) => {
    const slicer = selectedSlicerOf(grid);
    return slicer?.caption ?? slicer?.name ?? "";
  },
  apply: (grid, value) => {
    save(grid, (slicer) => ({ ...slicer, caption: value }));
    return null;
  },
});

const command = (
  id: string,
  label: string,
  icon: "reportConnections" | "slicerSettings",
  open: (grid: Grid, slicer: SheetSlicer) => Promise<void>,
): RibbonButtonSpec => ({
  kind: "button",
  id,
  label,
  icon,
  availability: "edit",
  large: true,
  run: (grid) => {
    const slicer = selectedSlicerOf(grid);
    return slicer === null ? undefined : open(grid, slicer);
  },
});

const report_connections = (id: string) =>
  command(id, "Report Connections", "reportConnections", async (grid, slicer) =>
    (await loadPanels(grid)).openReportConnections(grid, slicer),
  );

/** Excel's style gallery of `prefix` (`Slicer` or `TimeSlicer`): Light, Other and Dark. */
function style_gallery(id: string, label: string, prefix: string): RibbonGallerySpec {
  const sections = (
    [
      ["Light", 6],
      ["Other", 2],
      ["Dark", 6],
    ] as const
  ).map(([family, count]) => ({
    label: family,
    items: Array.from({ length: count }, (_, index) => ({
      value: `${prefix}Style${family}${index + 1}`,
      label: `${family} ${index + 1}`,
    })),
  }));
  return {
    kind: "gallery",
    id,
    label,
    icon: prefix === "Slicer" ? "slicer" : "timeline",
    availability: "edit",
    sections,
    thumbnail: (_grid, value) => {
      // The slicer's own drawing, small: a header over two buttons.
      const picture = document.createElement("span");
      picture.className = "sheetwrite-slicer-thumbnail";
      applySlicerStyle(picture, value);
      picture.setAttribute("aria-hidden", "true");
      for (let part = 0; part < 3; part++) picture.appendChild(document.createElement("span"));
      return picture;
    },
    selected: (grid) => {
      const slicer = selectedSlicerOf(grid);
      return slicer === null ? null : (slicer.style ?? `${prefix}StyleLight1`);
    },
    apply: (grid, style) => save(grid, (slicer) => ({ ...slicer, style })),
  };
}

const size_fields = (prefix: string): RibbonFieldSpec[] => [
  length_field(
    `${prefix}Height`,
    "Height",
    (slicer) => slicer.anchor.height,
    (slicer, height) => ({
      ...slicer,
      anchor: { ...slicer.anchor, height },
    }),
  ),
  length_field(
    `${prefix}Width`,
    "Width",
    (slicer) => slicer.anchor.width,
    (slicer, width) => ({
      ...slicer,
      anchor: { ...slicer.anchor, width },
    }),
  ),
];

/** A slicer's own field, of the selected one when it is a slicer. */
function slicer_field(
  id: string,
  label: string,
  read: (slicer: Slicer, grid: Grid) => number | undefined,
  write: (slicer: Slicer, pixels: number) => Slicer,
): RibbonFieldSpec {
  return length_field(
    id,
    label,
    (slicer, grid) => (slicer.kind === "slicer" ? read(slicer, grid) : undefined),
    (slicer, pixels) => (slicer.kind === "slicer" ? write(slicer, pixels) : slicer),
  );
}

/**
 * The width `slicer`'s buttons are drawn at while their width is automatic,
 * which Excel's Buttons › Width shows; undefined before the slicer is drawn.
 */
function drawn_button_width(grid: Grid, slicer: Slicer): number | undefined {
  const button = dialogHostOf(grid)?.host.querySelector(
    `[data-slicer-id="${CSS.escape(slicer.id)}"] .sheetwrite-slicer-item`,
  );
  return button === null || button === undefined
    ? undefined
    : button.getBoundingClientRect().width / grid.getZoom();
}

/** Slicer › Buttons › Columns: how many columns of buttons the slicer shows. */
const columns_field: RibbonFieldSpec = {
  kind: "field",
  id: "slicerColumns",
  label: "Columns",
  chars: 4,
  availability: "edit",
  spin: { step: 1 },
  read: (grid) => {
    const slicer = selectedSlicerOf(grid);
    return slicer?.kind === "slicer" ? String(slicer.columns ?? 1) : "";
  },
  apply: (grid, value) => {
    const columns = Number(value.trim());
    if (!Number.isInteger(columns) || columns < 1 || columns > MAX_COLUMNS) return BAD_NUMBER;
    save(grid, (slicer) => (slicer.kind === "slicer" ? { ...slicer, columns } : slicer));
    return null;
  },
};

/**
 * Excel's contextual Slicer tab: the selected slicer's caption, settings and
 * connections, its style, its buttons and its size.
 */
export const SLICER_TAB: RibbonTabSpec = {
  label: "Slicer",
  keyTip: "JS",
  contextual: (grid) => pivotsInstalled() && selectedSlicerOf(grid)?.kind === "slicer",
  reduceOrder: ["slicerSize", "slicerButtons", "slicerStyles", "slicerProperties"],
  groups: [
    {
      id: "slicerProperties",
      label: "Slicer",
      icon: "slicer",
      layout: "flow",
      controls: [
        caption_field("slicerCaption", "Slicer Caption"),
        report_connections("slicerReportConnections"),
        command("slicerSettings", "Slicer Settings", "slicerSettings", async (grid, slicer) =>
          (await loadPanels(grid)).openSlicerSettings(grid, slicer),
        ),
      ],
    },
    {
      id: "slicerStyles",
      label: "Slicer Styles",
      icon: "slicer",
      layout: "flow",
      controls: [style_gallery("slicerQuickStyles", "Slicer Styles", "Slicer")],
    },
    {
      id: "slicerButtons",
      label: "Buttons",
      icon: "slicer",
      layout: "rows",
      rows: [
        [columns_field],
        [
          slicer_field(
            "slicerButtonHeight",
            "Height",
            (slicer) => slicer.buttonHeight ?? DEFAULT_BUTTON_HEIGHT,
            (slicer, height) => ({ ...slicer, buttonHeight: height }),
          ),
        ],
        [
          // Automatic until a width is typed; the box shows the buttons' width.
          slicer_field(
            "slicerButtonWidth",
            "Width",
            (slicer, grid) => slicer.buttonWidth ?? drawn_button_width(grid, slicer),
            (slicer, width) => ({ ...slicer, buttonWidth: width }),
          ),
        ],
      ],
    },
    {
      id: "slicerSize",
      label: "Size",
      icon: "slicer",
      layout: "rows",
      rows: size_fields("slicer").map((field) => [field]),
    },
  ],
};

/** A Timeline › Show option. */
const show_option = (
  id: string,
  label: string,
  key: "showHeader" | "showSelectionLabel" | "showScrollbar" | "showTimeLevel",
): RibbonCheckSpec => ({
  kind: "check",
  id,
  label,
  availability: "edit",
  read: (grid) => {
    const slicer = selectedSlicerOf(grid);
    return slicer?.kind === "timeline" && slicer[key] !== false;
  },
  apply: (grid, checked) =>
    save(grid, (slicer): Timeline | SheetSlicer =>
      slicer.kind === "timeline" ? { ...slicer, [key]: checked } : slicer,
    ),
});

/**
 * Excel's contextual Timeline tab: the selected timeline's caption and
 * connections, its style, what it shows and its size.
 */
export const TIMELINE_TAB: RibbonTabSpec = {
  label: "Timeline",
  keyTip: "JL",
  contextual: (grid) => pivotsInstalled() && selectedSlicerOf(grid)?.kind === "timeline",
  reduceOrder: ["timelineSize", "timelineShow", "timelineStyles", "timelineProperties"],
  groups: [
    {
      id: "timelineProperties",
      label: "Timeline",
      icon: "timeline",
      layout: "flow",
      controls: [
        caption_field("timelineCaption", "Timeline Caption"),
        report_connections("timelineReportConnections"),
      ],
    },
    {
      id: "timelineStyles",
      label: "Timeline Styles",
      icon: "timeline",
      layout: "flow",
      controls: [style_gallery("timelineQuickStyles", "Timeline Styles", "TimeSlicer")],
    },
    {
      id: "timelineShow",
      label: "Show",
      icon: "timeline",
      layout: "rows",
      rows: [
        [
          show_option("timelineHeader", "Header", "showHeader"),
          show_option("timelineSelectionLabel", "Selection Label", "showSelectionLabel"),
        ],
        [
          show_option("timelineScrollbar", "Scrollbar", "showScrollbar"),
          show_option("timelineTimeLevel", "Time Level", "showTimeLevel"),
        ],
      ],
    },
    {
      id: "timelineSize",
      label: "Size",
      icon: "timeline",
      layout: "rows",
      rows: size_fields("timeline").map((field) => [field]),
    },
  ],
};
