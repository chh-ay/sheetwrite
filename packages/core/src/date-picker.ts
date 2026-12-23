import { cellEditText, parseCellEntry } from "./cell-input.js";
import type { DateEntry } from "./date-entry.js";
import {
  componentsToSerial,
  FICTIONAL_LEAP_DAY_SERIAL,
  serialToDate,
  serialToWeekdayDate,
} from "./date-serial.js";
import { h } from "./dom.js";
import { EDIT_SURFACE_ATTRIBUTE } from "./editor-textarea.js";

/**
 * Where a commit from the picker moves the active cell, as Enter does in
 * the editor: down, up with Shift, or nowhere with Ctrl (one of the
 * editor's `EditNavigate` moves, named here so the picker needs nothing
 * from the editor).
 */
type PickerNavigate = "down" | "up" | "stay";

/** The editor's box in the viewport's coordinates, as the editor's `EditRect`. */
interface PickerRect {
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

/** The first serial a date cell holds: 1 January 1900. */
const FIRST_SERIAL = 1;
/** Excel's last date, 31 December 9999. */
const LAST_SERIAL = 2_958_465;
const FIRST_YEAR = 1900;
/** The first week shown in January 1900 can count for the year before. */
const DAYS_IN_1899 = 365;
const LAST_YEAR = 9999;
const DAYS_IN_WEEK = 7;
/** Six weeks hold every month, whatever weekday it starts on, so the grid never changes height. */
const WEEKS_SHOWN = 6;
/** The days the first week needs in the new year for ISO 8601, and in `FOUR_DAY_REGIONS`. */
const FOUR_DAYS = 4;
/**
 * The regions whose first week of the year needs four days; elsewhere the week
 * with January 1 is the first. From CLDR 49's `weekData.minDays`: a browser
 * tells a locale's first day of the week, but not this.
 */
const FOUR_DAY_REGIONS =
  "AD AN AT AX BE BG CH CZ DE DK EE ES FI FJ FO FR GB GF GG GI GP GR HU IE IM IS IT JE LI LT LU MC MQ NL NO PL PT RE RU SE SJ SK SM VA".split(
    " ",
  );
const MONTHS = 12;
const MONTH_COLUMNS = 3;
const SECONDS_PER_DAY = 86_400;
const MINUTES_PER_HOUR = 60;
const HOURS_PER_DAY = 24;
const HALF_DAY_HOURS = 12;
/** Space between the editor and the picker, and the least between the picker and the viewport's edge. */
const GAP = 2;
const EDGE = 1;

export interface DatePickerRequest {
  readonly entry: DateEntry;
  /** The editor's text, which the picker shows as its chosen day and time. */
  readonly text: string;
  /** The editor's box, in the viewport's coordinates. */
  readonly rect: PickerRect;
  /** Move the focus into the calendar (Alt+Down); otherwise it stays in the editor. */
  readonly focus: boolean;
  /** A touch screen: the picker offers Type, which brings the keyboard up for typed entry. */
  readonly touch: boolean;
  readonly rightToLeft: boolean;
  /** A day or time was chosen: the editor shows `text`. */
  readonly onPick: (text: string) => void;
  /** Commit the editor's text and move by `navigate`, as Enter does in the editor. */
  readonly onCommit: (navigate: PickerNavigate) => void;
  readonly onCancel: () => void;
  /** Back to the editor's text: Alt+Up, or Type on a touch screen (`type` true). */
  readonly onReturn: (type: boolean) => void;
  /** The focus left the picker for `next`, which may be the editor or another edit surface. */
  readonly onLeave: (next: EventTarget | null) => void;
}

/** A time of day in whole seconds, split for the time row. */
interface Clock {
  hour: number;
  minute: number;
  second: number;
}

function clock_of(serial: number | null): Clock {
  const seconds =
    serial === null
      ? 0
      : Math.round((serial - Math.floor(serial)) * SECONDS_PER_DAY) % SECONDS_PER_DAY;
  return {
    hour: Math.floor(seconds / 3600),
    minute: Math.floor(seconds / 60) % MINUTES_PER_HOUR,
    second: seconds % 60,
  };
}

/** The serial of today's date on the user's clock, with no time. */
function today_serial(): number {
  const now = new Date();
  return (
    componentsToSerial(now.getFullYear(), now.getMonth() + 1, now.getDate(), 0, 0, 0) ??
    FIRST_SERIAL
  );
}

/** Year and 1-based month of a whole serial; serial 60 is Excel's 29 February 1900. */
function month_of(day: number): { year: number; month: number } {
  if (day === FICTIONAL_LEAP_DAY_SERIAL) return { year: FIRST_YEAR, month: 2 };
  const date = serialToDate(day);
  return { year: date.getUTCFullYear(), month: date.getUTCMonth() + 1 };
}

/** How many days `day` lies after the first of its month. */
function day_in_month(day: number): number {
  const { year, month } = month_of(day);
  return day - first_of(year, month);
}

/** The serial of a month's first day; the month after December 9999 ends past the last serial. */
function first_of(year: number, month: number): number {
  if (year > LAST_YEAR) return LAST_SERIAL + 1;
  return componentsToSerial(year, month, 1, 0, 0, 0) ?? FIRST_SERIAL;
}

function next_month(year: number, month: number): { year: number; month: number } {
  return month === MONTHS ? { year: year + 1, month: 1 } : { year, month: month + 1 };
}

/**
 * The first day of the week in `locale`, 0 for Sunday, from `Intl.Locale`'s
 * week info: a method in current browsers, a getter in older Chromium.
 * Sunday where the browser has neither (Firefox).
 */
function week_start(locale: string): number {
  const intl_locale = new Intl.Locale(locale);
  let info: unknown;
  if ("getWeekInfo" in intl_locale && typeof intl_locale.getWeekInfo === "function") {
    info = intl_locale.getWeekInfo();
  } else if ("weekInfo" in intl_locale) {
    info = intl_locale.weekInfo;
  }
  const first_day =
    typeof info === "object" &&
    info !== null &&
    "firstDay" in info &&
    typeof info.firstDay === "number"
      ? info.firstDay
      : DAYS_IN_WEEK;
  return first_day % DAYS_IN_WEEK;
}

/** How the calendar's weeks lie, and how many days the first one needs; null shows no numbers. */
interface WeekRule {
  /** 0 for Sunday. */
  readonly firstDay: number;
  readonly firstWeekDays: number | null;
}

function week_rule({ locale = "en-US", weekNumbers: week_numbers }: DateEntry): WeekRule {
  if (week_numbers === "iso") return { firstDay: 1, firstWeekDays: FOUR_DAYS };

  const first_day = week_start(locale);
  if (week_numbers === undefined) return { firstDay: first_day, firstWeekDays: null };

  const region = new Intl.Locale(locale).maximize().region ?? "";
  return { firstDay: first_day, firstWeekDays: FOUR_DAY_REGIONS.includes(region) ? FOUR_DAYS : 1 };
}

/**
 * The number of the week that starts on `day`. The week counts for the year
 * that holds at least `first_week_days` of its days, so for the year of the
 * day that many before its end; whole weeks since January 1 give the number.
 */
function week_number(day: number, first_week_days: number): number {
  const counted = day + DAYS_IN_WEEK - first_week_days;
  let new_year = LAST_SERIAL + 1;
  if (counted < FIRST_SERIAL) new_year = FIRST_SERIAL - DAYS_IN_1899;
  else if (counted <= LAST_SERIAL) new_year = first_of(month_of(counted).year, 1);

  return Math.floor((counted - new_year) / DAYS_IN_WEEK) + 1;
}

function pad(value: number): string {
  return String(value).padStart(2, "0");
}

let picker_count = 0;

/**
 * The date and time picker under the cell editor of a date or time cell.
 * The editor keeps the text and the focus: a day or time chosen here is
 * written into the editor as the text Excel's formula bar shows for it, so
 * Enter, Tab and a click away commit it through the editor exactly as typed
 * text, and typing in the editor moves the chosen day here. Alt+Down moves
 * the focus into the calendar, whose keys are the date grid's: arrows move a
 * day or a week, Page Up and Page Down a month (with Shift a year), Home and
 * End the week's ends, Enter commits and Escape cancels the edit.
 */
export class DatePicker {
  private readonly host: HTMLElement;
  private readonly id = `sheetwrite-date-picker-${++picker_count}`;
  private root: HTMLElement | null = null;
  private options: DatePickerRequest | null = null;
  /** The chosen value as a serial, or null while the editor's text is no date. */
  private value: number | null = null;
  /** The day the calendar's focus is on, which is the chosen day once one is chosen. */
  private active = FIRST_SERIAL;
  private shown_year = FIRST_YEAR;
  private shown_month = 1;
  private view: "days" | "months" = "days";
  private weeks: WeekRule = { firstDay: 0, firstWeekDays: null };
  private formats: {
    readonly title: Intl.DateTimeFormat;
    readonly day: Intl.DateTimeFormat;
    readonly weekday: Intl.DateTimeFormat;
    readonly weekday_long: Intl.DateTimeFormat;
    readonly month: Intl.DateTimeFormat;
  } | null = null;
  private title: HTMLButtonElement | null = null;
  private body: HTMLElement | null = null;
  private time_fields: {
    hour: HTMLInputElement;
    minute: HTMLInputElement;
    second: HTMLInputElement | null;
  } | null = null;
  private meridiem: { am: HTMLButtonElement; pm: HTMLButtonElement } | null = null;
  /** The time field being typed into, which a redraw leaves as typed. */
  private typing: HTMLInputElement | null = null;
  /** A redraw replaces the focused day: the focus it loses does not leave the picker. */
  private rendering = false;
  /**
   * The picker is a bottom sheet across the screen: the grid is too narrow
   * for the popover with its padding and whole-target days, or too short
   * for it above or below the editor.
   */
  private is_sheet = false;

  constructor(host: HTMLElement) {
    this.host = host;
  }

  get isOpen(): boolean {
    return this.root !== null;
  }

  /** Whether the picker is the phone's bottom sheet, which would sit over the editor above the keyboard. */
  get isSheet(): boolean {
    return this.is_sheet;
  }

  open(options: DatePickerRequest): void {
    this.close();
    this.options = options;
    const locale = options.entry.locale ?? "en-US";
    this.weeks = week_rule(options.entry);
    this.formats = {
      title: new Intl.DateTimeFormat(locale, { timeZone: "UTC", month: "long", year: "numeric" }),
      day: new Intl.DateTimeFormat(locale, { timeZone: "UTC", dateStyle: "full" }),
      weekday: new Intl.DateTimeFormat(locale, { timeZone: "UTC", weekday: "narrow" }),
      weekday_long: new Intl.DateTimeFormat(locale, { timeZone: "UTC", weekday: "long" }),
      month: new Intl.DateTimeFormat(locale, { timeZone: "UTC", month: "short" }),
    };
    this.value = this.parse(options.text);
    this.active = this.value === null ? today_serial() : Math.floor(this.value);
    this.show_month_of(this.active);
    this.view = "days";

    const root = h("div", {
      class: "sheetwrite-popover sheetwrite-date-picker",
      id: this.id,
      role: "dialog",
      "aria-label": options.entry.kind === "time" ? "Choose time" : "Choose date",
      "data-weeks": this.weeks.firstWeekDays === null ? null : "",
      [EDIT_SURFACE_ATTRIBUTE]: "",
      on: {
        keydown: this.on_key_down,
        pointerdown: this.on_pointer_down,
        focusout: this.on_focus_out,
      },
    });
    if (options.entry.kind !== "time") root.append(this.calendar());
    if (options.entry.kind !== "date") root.append(this.time_row());
    root.append(this.footer(options));
    this.root = root;
    this.host.append(root);
    this.render();
    // The popover needs the width, and the height above or below the editor.
    const { rect } = options;
    const height = root.offsetHeight + GAP;
    const fits =
      root.offsetWidth + 2 * EDGE <= this.host.clientWidth &&
      (rect.y + rect.h + height <= this.host.clientHeight || rect.y - height >= 0);
    if (fits) this.position(rect);
    else this.open_sheet(root);
    if (options.focus) this.focus();
  }

  /**
   * Show the picker as a bottom sheet in the page's top layer, outside the
   * grid's box, over the screen's whole width and above the on-screen
   * keyboard, which the visual viewport leaves out when it is up.
   */
  private open_sheet(root: HTMLElement): void {
    this.is_sheet = true;
    root.dataset.sheet = "";
    root.popover = "manual";
    root.showPopover();
    this.follow_keyboard();
    visualViewport?.addEventListener("resize", this.follow_keyboard);
    visualViewport?.addEventListener("scroll", this.follow_keyboard);
  }

  private readonly follow_keyboard = (): void => {
    const view = visualViewport;
    if (view === null || this.root === null) return;
    const keyboard = Math.max(0, innerHeight - view.offsetTop - view.height);
    this.root.style.setProperty("--sheetwrite-date-keyboard", `${keyboard}px`);
  };

  /** The editor's text changed: show the day and time it reads as. */
  sync(text: string): void {
    if (this.options === null) return;
    this.value = this.parse(text);
    if (this.value !== null) {
      this.active = Math.floor(this.value);
      this.show_month_of(this.active);
    }
    this.view = "days";
    this.render();
  }

  /**
   * Follow the editor: under it, or over it where there is no room below,
   * inside the viewport. A bottom sheet stays where it is.
   */
  position(rect: PickerRect): void {
    const root = this.root;
    const options = this.options;
    if (root === null || options === null || this.is_sheet) return;
    this.options = { ...options, rect };
    const room_width = this.host.clientWidth;
    const room_height = this.host.clientHeight;
    const width = root.offsetWidth;
    const height = root.offsetHeight;
    let top = rect.y + rect.h + GAP;
    if (top + height > room_height && rect.y - GAP - height >= 0) top = rect.y - GAP - height;
    top = Math.max(0, Math.min(top, room_height - height));
    const start = options.rightToLeft ? rect.x + rect.w - width : rect.x;
    const left = Math.max(EDGE, Math.min(start, room_width - width - EDGE));
    root.style.left = `${left}px`;
    root.style.top = `${top}px`;
  }

  /** Move the focus to the calendar's active day, or to the first time field of a time picker. */
  focus(): void {
    if (this.root === null) return;
    const target =
      this.body?.querySelector<HTMLElement>('[tabindex="0"]') ?? this.time_fields?.hour ?? null;
    target?.focus({ preventScroll: true });
  }

  /** Whether `node` is inside the picker. */
  contains(node: Node | null): boolean {
    return node !== null && this.root?.contains(node) === true;
  }

  close(): void {
    const root = this.root;
    this.root = null;
    this.options = null;
    this.title = null;
    this.body = null;
    this.time_fields = null;
    this.meridiem = null;
    if (this.is_sheet) {
      this.is_sheet = false;
      visualViewport?.removeEventListener("resize", this.follow_keyboard);
      visualViewport?.removeEventListener("scroll", this.follow_keyboard);
    }
    root?.remove();
  }

  private parse(text: string): number | null {
    const entry = this.options?.entry;
    if (entry === undefined || text.trim() === "" || text.trimStart().startsWith("=")) return null;
    const { value } = parseCellEntry(text, entry.type, entry.format, entry.locale);
    return value.kind === "literal" &&
      typeof value.value === "number" &&
      value.value >= 0 &&
      value.value < LAST_SERIAL + 1
      ? value.value
      : null;
  }

  private show_month_of(day: number): void {
    const { year, month } = month_of(Math.min(Math.max(day, FIRST_SERIAL), LAST_SERIAL));
    this.shown_year = year;
    this.shown_month = month;
  }

  private calendar(): DocumentFragment {
    const fragment = document.createDocumentFragment();
    this.title = h("button", {
      type: "button",
      class: "sheetwrite-button sheetwrite-date-picker-title",
      "data-variant": "ghost",
      on: { click: () => this.toggle_view() },
    });
    const step = (direction: -1 | 1, label: string): HTMLButtonElement =>
      h(
        "button",
        {
          type: "button",
          class: "sheetwrite-icon-button sheetwrite-date-picker-step",
          "data-variant": "ghost",
          "aria-label": label,
          on: { click: () => this.step(direction) },
        },
        h("span", {
          class: "sheetwrite-chevron",
          "data-direction": direction < 0 ? "start" : "end",
          "aria-hidden": "true",
        }),
      );
    fragment.append(
      h("div", "sheetwrite-date-picker-head", this.title, step(-1, "Previous"), step(1, "Next")),
    );
    this.body = h("div", {
      class: "sheetwrite-date-picker-body",
      on: { click: this.on_body_click },
    });
    fragment.append(this.body);
    return fragment;
  }

  private time_row(): HTMLElement {
    const entry = this.options?.entry;
    const field = (label: string, max: number): HTMLInputElement =>
      h("input", {
        type: "text",
        class: "sheetwrite-input sheetwrite-date-picker-time-field",
        inputMode: "numeric",
        autocomplete: "off",
        maxLength: 2,
        role: "spinbutton",
        "aria-label": label,
        "aria-valuemin": entry?.twelveHour && label === "Hour" ? "1" : "0",
        "aria-valuemax": String(max),
        on: {
          keydown: this.on_time_key,
          input: this.on_time_input,
          focus: this.on_time_focus,
          blur: () => this.render_time(),
        },
      });
    const hour = field("Hour", entry?.twelveHour ? HALF_DAY_HOURS : HOURS_PER_DAY - 1);
    const minute = field("Minute", MINUTES_PER_HOUR - 1);
    const second = entry?.seconds ? field("Second", MINUTES_PER_HOUR - 1) : null;
    this.time_fields = { hour, minute, second };
    const colon = (): HTMLElement =>
      h("span", { class: "sheetwrite-date-picker-colon", "aria-hidden": "true" }, ":");
    const fields = h("div", "sheetwrite-date-picker-time-fields", hour, colon(), minute);
    if (second !== null) fields.append(colon(), second);
    if (entry?.twelveHour) {
      const half = (label: "AM" | "PM"): HTMLButtonElement =>
        h(
          "button",
          {
            type: "button",
            class: "sheetwrite-segment",
            on: { click: () => this.set_half(label === "PM") },
          },
          label,
        );
      this.meridiem = { am: half("AM"), pm: half("PM") };
      fields.append(
        h(
          "div",
          { class: "sheetwrite-segmented", role: "group", "aria-label": "AM or PM" },
          this.meridiem.am,
          this.meridiem.pm,
        ),
      );
    }
    return h(
      "div",
      { class: "sheetwrite-date-picker-time", role: "group", "aria-label": "Time" },
      h("span", { class: "sheetwrite-date-picker-time-label", "aria-hidden": "true" }, "Time"),
      fields,
    );
  }

  private footer(options: DatePickerRequest): HTMLElement {
    const is_time = options.entry.kind === "time";
    const foot = h(
      "div",
      "sheetwrite-date-picker-foot",
      h(
        "button",
        {
          type: "button",
          class: "sheetwrite-button sheetwrite-date-picker-action",
          "data-variant": "ghost",
          on: { click: () => (is_time ? this.now() : this.pick_day(today_serial(), true)) },
        },
        is_time ? "Now" : "Today",
      ),
    );
    if (options.touch) {
      foot.append(
        h(
          "button",
          {
            type: "button",
            class: "sheetwrite-button sheetwrite-date-picker-action",
            "data-variant": "ghost",
            on: { click: () => this.options?.onReturn(true) },
          },
          "Type",
        ),
      );
    }
    return foot;
  }

  /**
   * Draw the shown month, or the year's months, and the time row from the
   * chosen value. A focused day or month is redrawn too, so the focus moves
   * to the new active one.
   */
  private render(): void {
    const body = this.body;
    const title = this.title;
    if (body !== null && title !== null) {
      const had_focus = body.contains(document.activeElement);
      this.rendering = true;
      try {
        if (this.view === "days") this.render_days(body, title);
        else this.render_months(body, title);
      } finally {
        this.rendering = false;
      }
      if (had_focus) this.focus();
    }
    this.render_time();
  }

  private render_days(body: HTMLElement, title: HTMLButtonElement): void {
    const formats = this.formats;
    if (formats === null) return;
    const { firstDay: week_first, firstWeekDays: first_week_days } = this.weeks;
    const year = this.shown_year;
    const month = this.shown_month;
    const first = first_of(year, month);
    const after = next_month(year, month);
    const end = first_of(after.year, after.month);
    title.textContent = formats.title.format(new Date(Date.UTC(year, month - 1, 1)));
    title.append(h("span", { class: "sheetwrite-chevron", "aria-hidden": "true" }));
    title.setAttribute("aria-label", `${title.textContent}, choose month`);

    const leading =
      (serialToWeekdayDate(first).getUTCDay() - week_first + DAYS_IN_WEEK) % DAYS_IN_WEEK;
    const today = today_serial();
    const chosen = this.value === null ? null : Math.floor(this.value);
    const grid = h("div", {
      class: "sheetwrite-date-picker-days",
      role: "grid",
      "aria-label": title.textContent,
    });
    const heading = h("div", { class: "sheetwrite-date-picker-week", role: "row" });
    if (first_week_days !== null) {
      const label = { class: "sheetwrite-date-picker-week-number", role: "columnheader" };
      heading.append(h("span", { ...label, "aria-label": "Week" }, "Wk"));
    }
    for (let column = 0; column < DAYS_IN_WEEK; column++) {
      // 7 January 1900 (serial 7) is a Sunday by Excel's weekdays, and a real Sunday too.
      const weekday = new Date(Date.UTC(FIRST_YEAR, 0, 7 + ((week_first + column) % DAYS_IN_WEEK)));
      heading.append(
        h(
          "span",
          {
            class: "sheetwrite-date-picker-weekday",
            role: "columnheader",
            "aria-label": formats.weekday_long.format(weekday),
          },
          formats.weekday.format(weekday),
        ),
      );
    }
    grid.append(heading);
    for (let week = 0; week < WEEKS_SHOWN; week++) {
      const row = h("div", { class: "sheetwrite-date-picker-week", role: "row" });
      const week_first_day = first - leading + week * DAYS_IN_WEEK;
      if (first_week_days !== null) {
        const number = String(week_number(week_first_day, first_week_days));
        const label = { class: "sheetwrite-date-picker-week-number", role: "rowheader" };
        // The last rows of December 9999 hold no day, so no week either.
        const is_week = week_first_day <= LAST_SERIAL;
        row.append(
          is_week
            ? h("span", { ...label, "aria-label": `Week ${number}` }, number)
            : h("span", label),
        );
      }

      for (let column = 0; column < DAYS_IN_WEEK; column++) {
        const day = week_first_day + column;
        if (day < FIRST_SERIAL || day > LAST_SERIAL) {
          row.append(h("span", { role: "gridcell" }));
          continue;
        }
        const outside = day < first || day >= end;
        row.append(
          h(
            "span",
            { role: "gridcell" },
            h(
              "button",
              {
                type: "button",
                class: "sheetwrite-date-picker-day",
                tabIndex: day === this.active ? 0 : -1,
                "data-day": String(day),
                "data-outside": outside ? "" : null,
                "aria-selected": day === chosen ? "true" : "false",
                "aria-current": day === today ? "date" : null,
                "aria-label": this.day_label(day),
              },
              this.day_number(day),
            ),
          ),
        );
      }
      grid.append(row);
    }
    body.replaceChildren(grid);
  }

  private render_months(body: HTMLElement, title: HTMLButtonElement): void {
    const formats = this.formats;
    if (formats === null) return;
    title.textContent = String(this.shown_year);
    title.append(h("span", { class: "sheetwrite-chevron", "aria-hidden": "true" }));
    title.setAttribute("aria-label", `${this.shown_year}, choose day`);
    const grid = h("div", {
      class: "sheetwrite-date-picker-months",
      role: "grid",
      "aria-label": String(this.shown_year),
    });
    for (let start = 1; start <= MONTHS; start += MONTH_COLUMNS) {
      const row = h("div", { class: "sheetwrite-date-picker-week", role: "row" });
      for (let month = start; month < start + MONTH_COLUMNS; month++) {
        const date = new Date(Date.UTC(this.shown_year, month - 1, 1));
        row.append(
          h(
            "span",
            { role: "gridcell" },
            h(
              "button",
              {
                type: "button",
                class: "sheetwrite-date-picker-month",
                tabIndex: month === this.shown_month ? 0 : -1,
                "data-month": String(month),
                "aria-selected": month === this.shown_month ? "true" : "false",
                "aria-label": formats.title.format(date),
              },
              formats.month.format(date),
            ),
          ),
        );
      }
      grid.append(row);
    }
    body.replaceChildren(grid);
  }

  private render_time(): void {
    const fields = this.time_fields;
    if (fields === null) return;
    const entry = this.options?.entry;
    const { hour, minute, second } = clock_of(this.value);
    const shown_hour = entry?.twelveHour
      ? ((hour + HALF_DAY_HOURS - 1) % HALF_DAY_HOURS) + 1
      : hour;
    const write = (input: HTMLInputElement, value: number): void => {
      const text = pad(value);
      if (input.value !== text && input !== this.typing) input.value = text;
      input.setAttribute("aria-valuenow", String(value));
    };
    write(fields.hour, shown_hour);
    write(fields.minute, minute);
    if (fields.second !== null) write(fields.second, second);
    if (this.meridiem !== null) {
      this.meridiem.am.setAttribute("aria-pressed", String(hour < HALF_DAY_HOURS));
      this.meridiem.pm.setAttribute("aria-pressed", String(hour >= HALF_DAY_HOURS));
    }
  }

  /** The day of the month a whole serial shows; serial 60 is the 29th. */
  private day_number(day: number): number {
    return day === FICTIONAL_LEAP_DAY_SERIAL ? 29 : serialToDate(day).getUTCDate();
  }

  private day_label(day: number): string {
    const formats = this.formats;
    if (formats === null) return "";
    if (day !== FICTIONAL_LEAP_DAY_SERIAL) return formats.day.format(serialToDate(day));
    // A Date cannot hold Excel's 29 February 1900: name the 28th's month and year with the 29th.
    return `29 ${formats.title.format(serialToDate(day))}`;
  }

  /** The chosen value with its day set to `day`, keeping its time; a `time` picker keeps its day. */
  private with_day(day: number): number {
    const value = this.value ?? 0;
    return day + (value - Math.floor(value));
  }

  /** Choose `day`; `commit` closes the edit at once when the picker edits only a date. */
  private pick_day(day: number, commit: boolean): void {
    const bounded = Math.min(Math.max(day, FIRST_SERIAL), LAST_SERIAL);
    this.active = bounded;
    this.show_month_of(bounded);
    this.choose(this.with_day(bounded));
    if (commit && this.options?.entry.kind === "date") this.options.onCommit("down");
  }

  private now(): void {
    const now = new Date();
    const second = this.options?.entry.seconds ? now.getSeconds() : 0;
    this.set_clock({ hour: now.getHours(), minute: now.getMinutes(), second });
  }

  /** Write `value` into the editor as its text and redraw. */
  private choose(value: number): void {
    const options = this.options;
    if (options === null) return;
    this.value = value;
    const { entry } = options;
    this.render();
    options.onPick(cellEditText(value, entry.type, entry.format, entry.locale));
  }

  private set_clock(clock: Clock): void {
    const seconds = clock.hour * 3600 + clock.minute * 60 + clock.second;
    this.choose(Math.floor(this.value ?? this.default_day()) + seconds / SECONDS_PER_DAY);
  }

  /** The day a time typed into an empty date-and-time cell goes on: the calendar's active day. */
  private default_day(): number {
    return this.options?.entry.kind === "datetime" ? this.active : 0;
  }

  private set_half(pm: boolean): void {
    const clock = clock_of(this.value);
    const is_pm = clock.hour >= HALF_DAY_HOURS;
    if (is_pm === pm) return;
    this.set_clock({ ...clock, hour: clock.hour + (pm ? HALF_DAY_HOURS : -HALF_DAY_HOURS) });
  }

  private step(direction: -1 | 1): void {
    if (this.view === "months") {
      this.shown_year = Math.min(Math.max(this.shown_year + direction, FIRST_YEAR), LAST_YEAR);
      this.render();
      return;
    }
    this.move_months(direction, false);
  }

  /** Show the month `count` months away; with `pick`, the same day in it is chosen, as Page Up and Page Down do. */
  private move_months(count: number, pick: boolean): void {
    const index = this.shown_year * MONTHS + this.shown_month - 1 + count;
    const year = Math.floor(index / MONTHS);
    if (year < FIRST_YEAR || year > LAST_YEAR) return;
    const month = (index % MONTHS) + 1;
    const after = next_month(year, month);
    const first = first_of(year, month);
    const last = first_of(after.year, after.month) - 1;
    const offset = this.active - first_of(this.shown_year, this.shown_month);
    const day = Math.max(FIRST_SERIAL, Math.min(first + offset, last));
    this.shown_year = year;
    this.shown_month = month;
    if (pick) {
      this.pick_day(day, false);
      return;
    }
    this.active = day;
    this.render();
  }

  private toggle_view(): void {
    this.view = this.view === "days" ? "months" : "days";
    this.render();
  }

  private readonly on_body_click = (event: MouseEvent): void => {
    if (!(event.target instanceof Element)) return;
    const button = event.target.closest<HTMLButtonElement>("button");
    if (button === null) return;
    const day = button.dataset.day;
    if (day !== undefined) {
      this.pick_day(Number(day), true);
      return;
    }
    const month = button.dataset.month;
    if (month !== undefined) {
      const offset = day_in_month(this.active);
      this.shown_month = Number(month);
      this.view = "days";
      const after = next_month(this.shown_year, this.shown_month);
      this.active = Math.min(
        first_of(this.shown_year, this.shown_month) + offset,
        first_of(after.year, after.month) - 1,
      );
      this.render();
      this.focus();
    }
  };

  /**
   * The calendar's keys, and Tab kept inside the picker. Every key stops
   * here, so the grid's navigation never sees one.
   */
  private readonly on_key_down = (event: KeyboardEvent): void => {
    event.stopPropagation();
    const options = this.options;
    if (options === null || event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      options.onCancel();
      return;
    }
    if (event.key === "ArrowUp" && event.altKey) {
      event.preventDefault();
      options.onReturn(false);
      return;
    }
    if (event.key === "Tab") {
      this.trap_tab(event);
      return;
    }
    const on_day = event.target instanceof HTMLElement && event.target.dataset.day !== undefined;
    const on_month =
      event.target instanceof HTMLElement && event.target.dataset.month !== undefined;
    if (on_day) this.day_key(event);
    else if (on_month) this.month_key(event);
    else if (event.key === "Enter" && !(event.target instanceof HTMLButtonElement)) {
      event.preventDefault();
      this.commit(event);
    }
  };

  /** Enter commits the editor's text: Shift+Enter moves up and Ctrl+Enter stays, as in the editor. */
  private commit(event: KeyboardEvent): void {
    this.options?.onCommit(
      event.ctrlKey || event.metaKey ? "stay" : event.shiftKey ? "up" : "down",
    );
  }

  private day_key(event: KeyboardEvent): void {
    const backward = this.options?.rightToLeft ? 1 : -1;
    const steps: Record<string, number> = {
      ArrowLeft: backward,
      ArrowRight: -backward,
      ArrowUp: -DAYS_IN_WEEK,
      ArrowDown: DAYS_IN_WEEK,
    };
    const step = steps[event.key];
    const weekday =
      (serialToWeekdayDate(this.active).getUTCDay() - this.weeks.firstDay + DAYS_IN_WEEK) %
      DAYS_IN_WEEK;
    if (step !== undefined && !event.altKey) {
      this.pick_day(this.active + step, false);
    } else if (event.key === "Home") {
      this.pick_day(this.active - weekday, false);
    } else if (event.key === "End") {
      this.pick_day(this.active + DAYS_IN_WEEK - 1 - weekday, false);
    } else if (event.key === "PageUp" || event.key === "PageDown") {
      const direction = event.key === "PageUp" ? -1 : 1;
      this.move_months(event.shiftKey ? direction * MONTHS : direction, true);
    } else if (event.key === "Enter") {
      if (this.value === null || Math.floor(this.value) !== this.active)
        this.pick_day(this.active, false);
      this.commit(event);
    } else if (event.key === " ") {
      this.pick_day(this.active, false);
    } else {
      return;
    }
    event.preventDefault();
    this.focus();
  }

  private month_key(event: KeyboardEvent): void {
    const backward = this.options?.rightToLeft ? 1 : -1;
    const steps: Record<string, number> = {
      ArrowLeft: backward,
      ArrowRight: -backward,
      ArrowUp: -MONTH_COLUMNS,
      ArrowDown: MONTH_COLUMNS,
    };
    const step = steps[event.key];
    if (step !== undefined) {
      this.shown_month = ((this.shown_month - 1 + step + MONTHS) % MONTHS) + 1;
    } else if (event.key === "PageUp" || event.key === "PageDown") {
      this.step(event.key === "PageUp" ? -1 : 1);
      return;
    } else if (event.key === "Enter" || event.key === " ") {
      const button = event.target instanceof HTMLButtonElement ? event.target : null;
      event.preventDefault();
      button?.click();
      return;
    } else {
      return;
    }
    event.preventDefault();
    this.render();
    this.focus();
  }

  /** Tab and Shift+Tab go round the picker's controls, as in a dialog. */
  private trap_tab(event: KeyboardEvent): void {
    const root = this.root;
    if (root === null) return;
    const controls = [...root.querySelectorAll<HTMLElement>("button, input")].filter(
      (control) => control.tabIndex >= 0,
    );
    const first = controls[0];
    const last = controls.at(-1);
    if (first === undefined || last === undefined) return;
    if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    } else if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    }
  }

  private readonly on_time_key = (event: KeyboardEvent): void => {
    const input = event.currentTarget;
    if (
      !(input instanceof HTMLInputElement) ||
      (event.key !== "ArrowUp" && event.key !== "ArrowDown")
    )
      return;
    if (event.altKey) return;
    event.preventDefault();
    const clock = clock_of(this.value);
    const step = event.key === "ArrowUp" ? 1 : -1;
    const fields = this.time_fields;
    if (input === fields?.hour) clock.hour = (clock.hour + step + HOURS_PER_DAY) % HOURS_PER_DAY;
    else if (input === fields?.minute)
      clock.minute = (clock.minute + step + MINUTES_PER_HOUR) % MINUTES_PER_HOUR;
    else clock.second = (clock.second + step + MINUTES_PER_HOUR) % MINUTES_PER_HOUR;
    this.set_clock(clock);
    input.select();
  };

  private readonly on_time_focus = (event: FocusEvent): void => {
    if (event.currentTarget instanceof HTMLInputElement) event.currentTarget.select();
  };

  /** Digits typed into a time field set it once they make a valid number; others are dropped. */
  private readonly on_time_input = (event: Event): void => {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) return;
    const digits = input.value.replace(/\D/g, "");
    if (digits !== input.value) input.value = digits;
    if (digits === "") return;
    const typed = Number(digits);
    const clock = clock_of(this.value);
    const fields = this.time_fields;
    if (input === fields?.hour) {
      if (this.options?.entry.twelveHour) {
        if (typed < 1 || typed > HALF_DAY_HOURS) return;
        clock.hour = (typed % HALF_DAY_HOURS) + (clock.hour >= HALF_DAY_HOURS ? HALF_DAY_HOURS : 0);
      } else {
        if (typed >= HOURS_PER_DAY) return;
        clock.hour = typed;
      }
    } else {
      if (typed >= MINUTES_PER_HOUR) return;
      if (input === fields?.minute) clock.minute = typed;
      else clock.second = typed;
    }
    this.typing = input;
    try {
      this.set_clock(clock);
    } finally {
      this.typing = null;
    }
  };

  /**
   * Keep the focus where it is on a press inside the picker, so choosing a
   * day leaves the editor's caret and keyboard as they were. A time field
   * takes the focus, to be typed into.
   */
  private readonly on_pointer_down = (event: PointerEvent): void => {
    if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
  };

  private readonly on_focus_out = (event: FocusEvent): void => {
    const next = event.relatedTarget;
    if (this.rendering || (next instanceof Node && this.root?.contains(next) === true)) return;
    this.options?.onLeave(next);
  };
}
