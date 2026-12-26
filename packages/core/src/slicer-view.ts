// What a worksheet slicer or timeline shows inside its object frame. A slicer
// is Excel's item buttons under a header with Multi-Select and Clear Filter;
// a timeline is a band of years, quarters, months or days whose selected
// span filters its PivotTables. Both read their state from the PivotTables'
// filters and change it through `select`, so a click is one undo step.

import { applyPivotViews, slicerItemsOf, timelineDatesOf } from "./dashboard/dashboard-engine.js";
import { dateToSerial, serialToDate } from "./date-serial.js";
import { h } from "./dom.js";
import { dropdown, type DropdownOption } from "./dropdown.js";
import { iconNode } from "./icons/resolve.js";
import { formatNumber } from "./number-texts.js";
import { scalarLabel } from "./panels/pivot-model.js";
import { chosenItems, everyItem, namedItems, takesAll, tickedItems } from "./pivot-item-choice.js";
import { markScrollEnds } from "./scroll-ends.js";
import { applySlicerStyle } from "./slicer-style.js";
import { type SlicerChoice, slicerPivots, slicerSelection, timelineSelection } from "./slicers.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellScalar } from "./types/cell.js";
import type { SheetId } from "./types/coordinates.js";
import type { IconOverrides } from "./types/grid.js";
import type { PivotItemChoice } from "./types/pivot.js";
import type { SheetSlicer, Slicer, Timeline, TimelineLevel } from "./types/slicer.js";
import type { Store } from "./types/store.js";

/** A slicer's new selection: the items or days to keep, or null for Clear Filter. */
export type SlicerSelection = SlicerChoice | null;

export interface SlicerViewContext {
  readonly store: Store;
  readonly sheet: SheetId;
  readonly readOnly: () => boolean;
  readonly icons: () => IconOverrides | undefined;
  /** Filter the slicer's PivotTables; one undo step. */
  readonly select: (slicer: SheetSlicer, selection: SlicerSelection) => void;
  /** Save a changed slicer, such as a timeline's level; one undo step. */
  readonly save: (slicer: SheetSlicer) => void;
}

export interface MountedSlicer {
  /** Draw `slicer` again from the workbook's current filters and items. */
  update(slicer: SheetSlicer): void;
  dispose(): void;
}

/** Excel's default button height, 0.26 inch at 96 pixels per inch. */
const DEFAULT_BUTTON_HEIGHT = 25;
/** The slicer's caption: its own, else the name of its field on its first PivotTable. */
function caption_of(context: SlicerViewContext, slicer: SheetSlicer): string {
  if (slicer.caption !== undefined) return slicer.caption;
  const first = slicerPivots(context.store.getWorkbook().sheets, slicer)[0];
  const field = first
    ? storeEngine(context.store)?.getPivotFields(first.sheet, first.pivot.id)[slicer.field]
    : undefined;
  return field?.header ?? slicer.name;
}

/** The number format of the slicer's field, from its first PivotTable's source. */
function field_format(context: SlicerViewContext, slicer: SheetSlicer): string | undefined {
  const first = slicerPivots(context.store.getWorkbook().sheets, slicer)[0]?.pivot;
  if (first === undefined) return undefined;
  const probe = { ...first, rows: [slicer.field], columns: [] };
  return storeEngine(context.store)?.pivotAxisFormats(probe)?.rows[0];
}

function item_label(value: CellScalar, format: string | undefined): string {
  return typeof value === "number" && format !== undefined
    ? formatNumber(value, format)
    : scalarLabel(value);
}

/** A tool button of a header: Multi-Select or Clear Filter. */
function tool(
  context: SlicerViewContext,
  icon: "multiSelect" | "clearFilter",
  label: string,
  run: () => void,
): HTMLButtonElement {
  const button = h(
    "button",
    { type: "button", class: "sheetwrite-slicer-tool", title: label, "aria-label": label },
    iconNode(icon, context.icons()),
  );
  button.addEventListener("click", run);
  return button;
}

/** The header of a slicer or timeline: its caption, then its tools. */
function header(caption: string, tools: readonly HTMLElement[]): HTMLElement {
  return h(
    "div",
    "sheetwrite-slicer-header",
    h("span", "sheetwrite-slicer-caption", caption),
    ...tools,
  );
}

/** The choice after a click on `value`; undefined keeps every item. */
function next_selection(
  items: readonly CellScalar[],
  current: PivotItemChoice | undefined,
  value: CellScalar,
  adds: boolean,
): PivotItemChoice | undefined {
  if (!adds) return namedItems(current, items, [value]);
  const kept = chosenItems(current, items);
  const next = kept.includes(value) ? kept.filter((entry) => entry !== value) : [...kept, value];
  // Excel keeps at least one item.
  return next.length === 0 ? current : tickedItems(current, items, next);
}

function mount_item_slicer(host: HTMLElement, context: SlicerViewContext): MountedSlicer {
  let multi_select = false;
  let slicer: Slicer | null = null;
  const draw = (): void => {
    if (slicer === null) return;
    const current = slicer;
    const sheets = context.store.getWorkbook().sheets;
    const kept = slicerSelection(sheets, current);
    const items = slicerItemsOf(context.store, context.sheet, current) ?? [];
    const values = items.map((item) => item.value);
    const selected = new Set(chosenItems(kept, values));
    const shown = items.filter((item) => item.hasData || current.itemsWithNoData !== "hide");
    const format = field_format(context, current);
    const choose = (selection: PivotItemChoice | undefined): void => {
      if (!context.readOnly()) context.select(current, selection ?? null);
    };

    const multi = tool(context, "multiSelect", "Multi-Select (Alt+S)", () => {
      multi_select = !multi_select;
      draw();
    });
    multi.setAttribute("aria-pressed", String(multi_select));
    const clear = tool(context, "clearFilter", "Clear Filter (Alt+C)", () =>
      choose(everyItem(kept)),
    );
    clear.disabled = takesAll(kept);

    const list = h("div", {
      class: "sheetwrite-slicer-items",
      role: "listbox",
      "aria-multiselectable": "true",
    });
    list.style.gridTemplateColumns = `repeat(${current.columns ?? 1}, minmax(0, ${
      current.buttonWidth === undefined ? "1fr" : `${current.buttonWidth}px`
    }))`;
    list.style.setProperty(
      "--sheetwrite-slicer-button-height",
      `${current.buttonHeight ?? DEFAULT_BUTTON_HEIGHT}px`,
    );
    for (const item of shown) {
      // Excel dims an item no row has under the other filters; it stays selectable.
      const button = h(
        "button",
        {
          type: "button",
          class: "sheetwrite-slicer-item",
          role: "option",
          "aria-selected": String(selected.has(item.value)),
          "data-empty": item.hasData ? null : "",
        },
        item_label(item.value, format),
      );
      button.addEventListener("click", (event) =>
        choose(
          next_selection(values, kept, item.value, multi_select || event.ctrlKey || event.metaKey),
        ),
      );
      list.appendChild(button);
    }
    host.replaceChildren(
      ...(current.showHeader === false
        ? []
        : [header(caption_of(context, current), [multi, clear])]),
      list,
    );
  };
  host.addEventListener("keydown", (event) => {
    if (!event.altKey || slicer === null) return;
    // Excel's slicer shortcuts: Alt+S turns Multi-Select on or off, Alt+C clears.
    if (event.code === "KeyS") multi_select = !multi_select;
    else if (event.code === "KeyC" && slicer.kind === "slicer") {
      const kept = slicerSelection(context.store.getWorkbook().sheets, slicer);
      context.select(slicer, everyItem(kept) ?? null);
    } else return;
    event.preventDefault();
    draw();
  });
  return {
    update(next) {
      if (next.kind !== "slicer") return;
      slicer = next;
      draw();
    },
    dispose: () => host.replaceChildren(),
  };
}

/** One period of a timeline band: its first and last day, and its labels. */
interface TimelinePeriod {
  readonly start: number;
  readonly end: number;
  /** The period's own label, such as `JAN`, `Q1`, `2024` or `15`. */
  readonly label: string;
  /** The label of the period above it, such as `2024` above months, when it starts one. */
  readonly group: string | null;
}

const MONTHS = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
const LONG_MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];
const MONTHS_PER_LEVEL: Readonly<Record<Exclude<TimelineLevel, "days">, number>> = {
  years: 12,
  quarters: 3,
  months: 1,
};

/** The serial of the first day of the month `month` months after January of `year`. */
function month_serial(year: number, month: number): number {
  return Math.floor(dateToSerial(new Date(Date.UTC(year, month, 1))));
}

/**
 * The periods of a timeline from the day `first` through the day `last`,
 * whole periods of `level`, as Excel's band shows them.
 */
function timeline_periods(first: number, last: number, level: TimelineLevel): TimelinePeriod[] {
  const periods: TimelinePeriod[] = [];
  if (level === "days") {
    for (let day = Math.floor(first); day <= Math.floor(last); day++) {
      const date = serialToDate(day);
      const starts_month = date.getUTCDate() === 1 || day === Math.floor(first);
      periods.push({
        start: day,
        end: day,
        label: String(date.getUTCDate()),
        group: starts_month ? `${MONTHS[date.getUTCMonth()]} ${date.getUTCFullYear()}` : null,
      });
    }
    return periods;
  }
  const step = MONTHS_PER_LEVEL[level];
  const start_date = serialToDate(first);
  const end_date = serialToDate(last);
  let year = start_date.getUTCFullYear();
  let month = Math.floor(start_date.getUTCMonth() / step) * step;
  const end_index = end_date.getUTCFullYear() * 12 + end_date.getUTCMonth();
  while (year * 12 + month <= end_index) {
    const label =
      level === "years"
        ? String(year)
        : level === "quarters"
          ? `Q${month / step + 1}`
          : (MONTHS[month] ?? "");
    periods.push({
      start: month_serial(year, month),
      end: month_serial(year, month + step) - 1,
      label,
      group: level !== "years" && (month === 0 || periods.length === 0) ? String(year) : null,
    });
    month += step;
    if (month >= 12) {
      month -= 12;
      year += 1;
    }
  }
  return periods;
}

/** Excel's selection label: the first and last period of the span, or All Periods. */
function span_label(
  span: { start: number; end: number } | undefined,
  level: TimelineLevel,
): string {
  if (span === undefined) return "All Periods";
  const from = serialToDate(span.start);
  const to = serialToDate(span.end);
  const day = (date: Date) =>
    `${LONG_MONTHS[date.getUTCMonth()]?.slice(0, 3)} ${date.getUTCDate()}, ${date.getUTCFullYear()}`;
  const month = (date: Date) =>
    `${LONG_MONTHS[date.getUTCMonth()]?.slice(0, 3)} ${date.getUTCFullYear()}`;
  const quarter = (date: Date) =>
    `Q${Math.floor(date.getUTCMonth() / 3) + 1} ${date.getUTCFullYear()}`;
  const year = (date: Date) => String(date.getUTCFullYear());
  const name = { days: day, months: month, quarters: quarter, years: year }[level];
  const first = name(from);
  const last = name(to);
  return first === last ? first : `${first} - ${last}`;
}

const LEVELS: readonly DropdownOption[] = [
  ["years", "YEARS"],
  ["quarters", "QUARTERS"],
  ["months", "MONTHS"],
  ["days", "DAYS"],
];

function mount_timeline(host: HTMLElement, context: SlicerViewContext): MountedSlicer {
  let timeline: Timeline | null = null;
  let band_scroll = 0;
  const picker = dropdown(LEVELS, "months");
  picker.classList.add("sheetwrite-timeline-level");
  picker.setAttribute("aria-label", "Time Level");
  picker.addEventListener("change", () => {
    if (timeline) context.save({ ...timeline, level: picker.value as TimelineLevel });
  });
  const draw = (): void => {
    if (timeline === null) return;
    const current = timeline;
    const level = current.level ?? "months";
    const span = timelineSelection(context.store.getWorkbook().sheets, current);
    const dates = timelineDatesOf(context.store, context.sheet, current);
    const choose = (selection: SlicerSelection): void => {
      if (!context.readOnly()) context.select(current, selection);
    };

    const clear = tool(context, "clearFilter", "Clear Filter (Alt+C)", () => choose(null));
    clear.disabled = span === undefined;
    const parts: HTMLElement[] = [];
    if (current.showHeader !== false) parts.push(header(caption_of(context, current), [clear]));

    // The chosen level draws the timeline again; its list keeps the keyboard.
    const had_focus = picker === document.activeElement;
    const bar = h("div", "sheetwrite-timeline-bar");
    if (current.showSelectionLabel !== false) {
      bar.append(h("span", "sheetwrite-timeline-label", span_label(span, level)));
    }
    if (current.showTimeLevel !== false) {
      picker.value = level;
      picker.disabled = context.readOnly();
      bar.appendChild(picker);
    }
    parts.push(bar);

    const band = h("div", {
      class: "sheetwrite-timeline-band sheetwrite-scroll-fade",
      "data-scrollbar": String(current.showScrollbar !== false),
      role: "listbox",
      "aria-label": caption_of(context, current),
    });
    const periods = dates === null ? [] : timeline_periods(dates.first, dates.last, level);
    let anchor: TimelinePeriod | null = null;
    const pick = (period: TimelinePeriod, extend: boolean): void => {
      const from = extend && anchor !== null ? anchor : period;
      anchor = from;
      choose({ start: Math.min(from.start, period.start), end: Math.max(from.end, period.end) });
    };
    for (const period of periods) {
      const cell = h(
        "button",
        {
          type: "button",
          class: "sheetwrite-timeline-period",
          role: "option",
          "aria-selected": String(
            span !== undefined && period.start <= span.end && period.end >= span.start,
          ),
          "data-group": period.group,
        },
        period.label,
      );
      // A drag across the band selects every period it passes, as Excel's
      // selection handles do; Shift with a click extends the span.
      cell.addEventListener("pointerdown", (event) => {
        if (event.button !== 0 || context.readOnly()) return;
        event.stopPropagation();
        if (!event.shiftKey) anchor = period;
        const start = anchor ?? period;
        const end_drag = (up: PointerEvent): void => {
          document.removeEventListener("pointerup", end_drag);
          const target = up.target instanceof Element ? up.target.closest("button") : null;
          const index = target === null ? -1 : [...band.children].indexOf(target);
          const last = periods[index] ?? period;
          choose({ start: Math.min(start.start, last.start), end: Math.max(start.end, last.end) });
        };
        document.addEventListener("pointerup", end_drag);
      });
      cell.addEventListener("keydown", (event) => {
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        pick(period, event.shiftKey);
      });
      band.appendChild(cell);
    }
    band.addEventListener("scroll", () => {
      band_scroll = band.scrollLeft;
    });
    // On a phone the band's scroll bar is hidden, so its cut ends fade.
    markScrollEnds(band);
    parts.push(band);
    host.replaceChildren(...parts);
    if (had_focus) picker.focus({ preventScroll: true });
    band.scrollLeft = band_scroll;
  };
  return {
    update(next) {
      if (next.kind !== "timeline") return;
      timeline = next;
      draw();
    },
    dispose: () => host.replaceChildren(),
  };
}

/** Pivot views are installed once per store; later slicers reuse them. */
const viewed = new WeakSet<Store>();

/** Draw `slicer` into `host`, the inside of its object frame. */
export function mountSlicer(
  host: HTMLElement,
  context: SlicerViewContext,
  slicer: SheetSlicer,
): MountedSlicer {
  // The items and dates come from hidden pivots of the slicer's sheet.
  if (!viewed.has(context.store)) {
    viewed.add(context.store);
    applyPivotViews(context.store, []);
  }
  host.classList.add(slicer.kind === "slicer" ? "sheetwrite-slicer" : "sheetwrite-timeline");
  applySlicerStyle(host, slicer.style);
  const mounted =
    slicer.kind === "slicer" ? mount_item_slicer(host, context) : mount_timeline(host, context);
  mounted.update(slicer);
  return {
    update(next) {
      applySlicerStyle(host, next.style);
      mounted.update(next);
    },
    dispose: () => mounted.dispose(),
  };
}
