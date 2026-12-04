/**
 * Excel's Format Cells dialog (Ctrl+1): Number, Alignment, Font, Border and
 * Fill tabs over the grid's style actions. It loads on first use, with
 * the dialog shell it uses.
 */

import { type BorderEdits, selectionBorderEditPatches } from "./border-edits.js";
import { patternTileUrl } from "./cell-fill-paint.js";
import {
  isCellAlign,
  isCellVerticalAlign,
  MAX_CELL_INDENT,
  MAX_TEXT_ROTATION,
} from "./cell-style-fields.js";
import { colorButton, colorName, colorPalette, hexColor } from "./color-palette.js";
import {
  dialogCheckbox as checkbox,
  dialogField as field,
  type DialogListbox,
  dialogListbox,
  dialogTabs,
} from "./dialog-fields.js";
import { type DialogHost, openDialog } from "./dialog.js";
import { dropdown, type DropdownOption } from "./dropdown.js";
import { fillEffectsDialog, gradientCss } from "./fill-effects.js";
import {
  DATE_TYPES,
  FONT_FAMILIES,
  FONT_SIZES_PT,
  FRACTION_TYPES,
  fontShorthandParts,
  MAX_DECIMALS,
  type NumberCategory,
  type NumberFormatParts,
  numberFormatCode,
  numberFormatParts,
  pixelsToPoints,
  pointsToPixels,
  SPECIAL_TYPES,
  TIME_TYPES,
} from "./format-presets.js";
import { formatPreview } from "./format-preview.js";
import type { IconName } from "./icons/icon-names.js";
import { iconNode } from "./icons/resolve.js";
import { formatNumber, numberFormatColor } from "./number-format.js";
import type { PaintedWindowTransform } from "./read-window-controller.js";
import type { SelRect } from "./selection.js";
import type { StyleActionsDeps } from "./style-actions.js";
import type {
  CellBorder,
  CellDiagonalBorder,
  CellGradientFill,
  CellPatternStyle,
  CellScalar,
  CellStyle,
  CellTextRotation,
  CellUnderline,
} from "./types/cell.js";
import type { DocumentOp } from "./types/document.js";
import type { FormatCellsTab } from "./types/grid.js";

/** A line the Border tab draws: an outer edge of the selection, or its inside lines. */
type BorderLine = Exclude<keyof BorderEdits, "diagonal">;

/** What the dialog starts from: the active cell. */
export interface FormatCellsInput {
  /** The active cell's style, with its column's number format when it has none of its own. */
  readonly style: CellStyle;
  /** The active cell's value, shown in the Number tab's sample. */
  readonly sample: CellScalar;
  /** The theme's font shorthand, for the size and family an unstyled cell shows. */
  readonly font: string;
  /** The colour of an Automatic border line: the theme's text colour. */
  readonly lineColor: string;
  /** The selection's lines the Border tab shows at first. */
  readonly borders?: { readonly [Line in BorderLine]?: CellBorder };
  /** The diagonal lines of the selection's first cell. */
  readonly diagonal?: CellDiagonalBorder;
  /** Whether the selection has lines between rows and between columns. */
  readonly inside?: { readonly rows: boolean; readonly columns: boolean };
  /** Called with what OK would change each time the user changes a setting. */
  readonly onChange?: (change: FormatCellsChange) => void;
  /** The tab the dialog opens on; Number by default. */
  readonly tab?: FormatCellsTab;
  /** Show only the Number tab's settings, as Excel's Value Field Settings › Number Format does. */
  readonly numberOnly?: boolean;
}

/** What OK changes: only the properties and the border lines the user changed. */
export interface FormatCellsChange {
  readonly style: Partial<CellStyle>;
  readonly borders: BorderEdits | null;
}

/** The Number tab's categories, in Excel's order. */
const CATEGORIES: readonly NumberCategory[] = [
  "General",
  "Number",
  "Currency",
  "Accounting",
  "Date",
  "Time",
  "Percentage",
  "Fraction",
  "Scientific",
  "Text",
  "Special",
  "Custom",
];

/** The value the Negative numbers choices show, as Excel's list does. */
const NEGATIVE_EXAMPLE = -1234.1;
/** March 14 2026, 1:30:55 PM: the date and time the types show for a cell without a number. */
const EXAMPLE_DATE_TIME = 46095.5631365741;

/** Excel's Font style list: each entry's bold and italic. */
const FONT_STYLES = [
  ["regular", "Regular", false, false],
  ["italic", "Italic", false, true],
  ["bold", "Bold", true, false],
  ["boldItalic", "Bold Italic", true, true],
] as const;

/** Excel's Underline list. */
const UNDERLINES = [
  ["none", "None"],
  ["single", "Single"],
  ["double", "Double"],
  ["singleAccounting", "Single Accounting"],
  ["doubleAccounting", "Double Accounting"],
] as const;

/** Excel's Pattern Style list: Solid, then each pattern by its name in Excel. */
const PATTERN_STYLES: readonly (readonly [CellPatternStyle | "none" | "solid", string])[] = [
  ["none", "None"],
  ["solid", "Solid"],
  ["darkGray", "75% Gray"],
  ["mediumGray", "50% Gray"],
  ["lightGray", "25% Gray"],
  ["gray125", "12.5% Gray"],
  ["gray0625", "6.25% Gray"],
  ["darkHorizontal", "Horizontal Stripe"],
  ["darkVertical", "Vertical Stripe"],
  ["darkDown", "Reverse Diagonal Stripe"],
  ["darkUp", "Diagonal Stripe"],
  ["darkGrid", "Diagonal Crosshatch"],
  ["darkTrellis", "Thick Diagonal Crosshatch"],
  ["lightHorizontal", "Thin Horizontal Stripe"],
  ["lightVertical", "Thin Vertical Stripe"],
  ["lightDown", "Thin Reverse Diagonal Stripe"],
  ["lightUp", "Thin Diagonal Stripe"],
  ["lightGrid", "Thin Horizontal Crosshatch"],
  ["lightTrellis", "Thin Diagonal Crosshatch"],
];

/** The Border tab's line styles, thinnest first: those a cell border and XLSX both keep. */
const LINE_STYLES = [
  ["dotted", "Dotted", { width: 1, style: "dotted" }],
  ["dashed", "Dashed", { width: 1, style: "dashed" }],
  ["thin", "Thin", { width: 1, style: "solid" }],
  ["mediumDashed", "Medium dashed", { width: 2, style: "dashed" }],
  ["medium", "Medium", { width: 2, style: "solid" }],
] as const;

/** Each line's button glyph and name. */
const BORDER_LINES: Readonly<Record<BorderLine, readonly [IconName, string]>> = {
  top: ["borderTop", "Top border"],
  insideHorizontal: ["borderInsideHorizontal", "Inside horizontal border"],
  bottom: ["borderBottom", "Bottom border"],
  left: ["borderLeft", "Left border"],
  insideVertical: ["borderInsideVertical", "Inside vertical border"],
  right: ["borderRight", "Right border"],
};

const OUTLINE: readonly BorderLine[] = ["top", "bottom", "left", "right"];
const INSIDE: readonly BorderLine[] = ["insideHorizontal", "insideVertical"];
const BORDER_LINE_NAMES: readonly BorderLine[] = [...OUTLINE, ...INSIDE];

/** The dialog's tabs, in the order it shows them. */
const FORMAT_CELLS_TABS: readonly FormatCellsTab[] = [
  "number",
  "alignment",
  "font",
  "border",
  "fill",
];

/** Excel's Horizontal list. */
const HORIZONTAL_ALIGNMENTS: readonly DropdownOption[] = [
  ["general", "General"],
  ["left", "Left (Indent)"],
  ["center", "Center"],
  ["right", "Right (Indent)"],
  ["fill", "Fill"],
  ["justify", "Justify"],
  ["centerAcrossSelection", "Center Across Selection"],
  ["distributed", "Distributed (Indent)"],
];

/** Excel's Vertical list. */
const VERTICAL_ALIGNMENTS: readonly DropdownOption[] = [
  ["top", "Top"],
  ["middle", "Center"],
  ["bottom", "Bottom"],
  ["justify", "Justify"],
  ["distributed", "Distributed"],
];

/** The horizontal alignments Excel's Indent box applies to. */
const INDENTED_ALIGNMENTS: Readonly<Record<string, true>> = {
  left: true,
  right: true,
  distributed: true,
};

const SVG_NS = "http://www.w3.org/2000/svg";
/** The Orientation dial: a half circle opening right, its centre on the left edge. */
const DIAL_RADIUS = 52;
const DIAL_CENTER_X = 4;
const DIAL_HEIGHT = 120;
const DIAL_WIDTH = DIAL_CENTER_X + DIAL_RADIUS + 4;
const DIAL_CENTER_Y = DIAL_HEIGHT / 2;
/** The dial marks every 15 degrees, as Excel's does. */
const DIAL_MARK_DEGREES = 15;
const RADIANS_PER_DEGREE = Math.PI / 180;

/** A whole-number box from `min` to `max`. */
function number_box(min: number, max: number, value: number): HTMLInputElement {
  const input = document.createElement("input");
  input.type = "number";
  input.min = String(min);
  input.max = String(max);
  input.step = "1";
  input.className = "sheetwrite-dialog-control sheetwrite-input";
  input.value = String(value);
  return input;
}

/** A point of the dial `length` units from its centre at `degrees`. */
function dial_point(degrees: number, length: number): string {
  const radians = degrees * RADIANS_PER_DEGREE;
  const x = DIAL_CENTER_X + length * Math.cos(radians);
  const y = DIAL_CENTER_Y - length * Math.sin(radians);
  return `${Math.round(x * 100) / 100} ${Math.round(y * 100) / 100}`;
}

/**
 * Excel's Orientation box: the Vertical Text button, the dial that turns the
 * text where it is clicked or dragged, and the Degrees box, from -90 to 90.
 * The dial is a pointer shortcut for the Degrees box, so assistive
 * technology reads only the box and the button. `changed` runs after each
 * change the button or the dial makes; the box fires its own input events.
 */
function orientation_control(
  start: CellTextRotation,
  changed: () => void,
): { readonly element: HTMLElement; value(): CellTextRotation } {
  const stacked = document.createElement("button");
  stacked.type = "button";
  stacked.className = "sheetwrite-button sheetwrite-format-cells-stacked";
  stacked.textContent = "Text";
  stacked.setAttribute("aria-label", "Vertical text");
  stacked.setAttribute("aria-pressed", String(start === "vertical"));
  const degrees = number_box(
    -MAX_TEXT_ROTATION,
    MAX_TEXT_ROTATION,
    start === "vertical" ? 0 : start,
  );

  const dial = document.createElementNS(SVG_NS, "svg");
  dial.setAttribute("viewBox", `0 0 ${DIAL_WIDTH} ${DIAL_HEIGHT}`);
  dial.setAttribute("class", "sheetwrite-format-cells-dial");
  dial.setAttribute("aria-hidden", "true");
  const arc = document.createElementNS(SVG_NS, "path");
  arc.setAttribute(
    "d",
    `M${dial_point(90, DIAL_RADIUS)}A${DIAL_RADIUS} ${DIAL_RADIUS} 0 0 1 ${dial_point(-90, DIAL_RADIUS)}`,
  );
  arc.setAttribute("class", "sheetwrite-format-cells-dial-arc");
  dial.append(arc);
  for (let mark = -MAX_TEXT_ROTATION; mark <= MAX_TEXT_ROTATION; mark += DIAL_MARK_DEGREES) {
    const dot = document.createElementNS(SVG_NS, "circle");
    const [cx = "0", cy = "0"] = dial_point(mark, DIAL_RADIUS).split(" ");
    dot.setAttribute("cx", cx);
    dot.setAttribute("cy", cy);
    dot.setAttribute("r", mark % 45 === 0 ? "2.5" : "1.5");
    dial.append(dot);
  }
  const pointer = document.createElementNS(SVG_NS, "g");
  pointer.setAttribute("class", "sheetwrite-format-cells-dial-pointer");
  const label = document.createElementNS(SVG_NS, "text");
  label.setAttribute("x", String(DIAL_CENTER_X + 6));
  label.setAttribute("y", String(DIAL_CENTER_Y));
  label.setAttribute("dominant-baseline", "middle");
  label.textContent = "Text";
  const line = document.createElementNS(SVG_NS, "path");
  line.setAttribute(
    "d",
    `M${DIAL_CENTER_X + 32} ${DIAL_CENTER_Y}H${DIAL_CENTER_X + DIAL_RADIUS - 6}`,
  );
  pointer.append(label, line);
  dial.append(pointer);

  const angle = (): number =>
    Math.min(
      MAX_TEXT_ROTATION,
      Math.max(-MAX_TEXT_ROTATION, Math.trunc(Number(degrees.value) || 0)),
    );
  const is_stacked = (): boolean => stacked.getAttribute("aria-pressed") === "true";
  const show = (): void => {
    degrees.disabled = is_stacked();
    dial.setAttribute("data-off", String(is_stacked()));
    pointer.setAttribute("transform", `rotate(${-angle()} ${DIAL_CENTER_X} ${DIAL_CENTER_Y})`);
  };
  const turn_to = (event: PointerEvent): void => {
    const box = dial.getBoundingClientRect();
    if (box.width === 0) return;
    const scale = DIAL_HEIGHT / box.height;
    const across = Math.max(0, (event.clientX - box.left) * scale - DIAL_CENTER_X);
    const up = DIAL_CENTER_Y - (event.clientY - box.top) * scale;
    degrees.value = String(Math.round(Math.atan2(up, across) / RADIANS_PER_DEGREE));
    stacked.setAttribute("aria-pressed", "false");
    show();
    changed();
  };
  stacked.addEventListener("click", () => {
    stacked.setAttribute("aria-pressed", String(!is_stacked()));
    show();
    changed();
  });
  degrees.addEventListener("input", show);
  dial.addEventListener("pointerdown", (event) => {
    dial.setPointerCapture(event.pointerId);
    turn_to(event);
  });
  dial.addEventListener("pointermove", (event) => {
    if (dial.hasPointerCapture(event.pointerId)) turn_to(event);
  });
  show();

  const element = document.createElement("div");
  element.className = "sheetwrite-format-cells-orientation";
  element.append(stacked, dial, field("Degrees", degrees));
  return { element, value: () => (is_stacked() ? "vertical" : angle()) };
}

/** Whether two lines look the same: style, weight and colour. */
function same_line(a: CellBorder | null | undefined, b: CellBorder): boolean {
  return (
    a != null &&
    (a.width ?? 1) === (b.width ?? 1) &&
    (a.style ?? "solid") === (b.style ?? "solid") &&
    hexColor(a.color) === hexColor(b.color)
  );
}

/** A titled group of settings, as Excel's Text alignment or Effects. */
function group(title: string, ...children: Node[]): HTMLFieldSetElement {
  const element = document.createElement("fieldset");
  element.className = "sheetwrite-dialog-group";
  const legend = document.createElement("legend");
  legend.className = "sheetwrite-dialog-heading sheetwrite-heading";
  legend.textContent = title;
  element.append(legend, ...children);
  return element;
}

/** What OK applies to the selection: the style changes, then the Border tab's lines. */
export interface FormatSelection {
  readonly style: Partial<CellStyle>;
  /** The patches that draw the Border tab's lines; they read the cells' borders at OK. */
  readonly borders: readonly DocumentOp[];
}

let dialog_count = 0;

/**
 * Open Format Cells for the selection behind `deps` on `tab`, showing its
 * active cell's format, with its column's number format when it has none of
 * its own. Resolves to what OK applies, or to `null`. While it is open,
 * `preview` receives a transform of the painted windows that shows the
 * selected cells as OK would format them; it receives `null` when the dialog
 * closes, before the result resolves.
 */
export function formatSelectionDialog(
  grid: DialogHost,
  deps: StyleActionsDeps,
  font: string,
  tab: FormatCellsTab | undefined,
  preview?: (transform: PaintedWindowTransform | null) => void,
): Promise<FormatSelection | null> {
  const focus = deps.selection().focusCell;
  if (focus === null) return Promise.resolve(null);
  const sheet = deps.activeSheet();
  const cell_at = (row: number, col: number) => {
    const anchor = deps.anchorCell(row, col);
    return deps.store.getCell({ sheet, row: deps.toDataRow(anchor.row), col: anchor.col });
  };
  const anchor = deps.anchorCell(focus.row, focus.col);
  const cell = cell_at(focus.row, focus.col);
  const number_format = cell.style.numberFormat ?? deps.sheet().columns[anchor.col]?.numberFormat;
  const rects: SelRect[] = [];
  deps.selection().forEachRect((rect) => rects.push(rect));
  // The Border tab shows the lines of the first rectangle's corner cells, as a
  // sample of the selection's; only the lines the user changes are applied.
  const first = rects[0] ?? { r0: focus.row, c0: focus.col, r1: focus.row, c1: focus.col };
  const line = (row: number, col: number, edge: "top" | "bottom" | "left" | "right") => {
    const border = cell_at(row, col).style.border;
    return border?.[edge] ?? border?.all;
  };
  const spans = (row: number, col: number) => {
    const start = deps.anchorCell(first.r0, first.c0);
    const end = deps.anchorCell(row, col);
    return start.row !== end.row || start.col !== end.col;
  };
  const inside = {
    rows: first.r1 > first.r0 && spans(first.r1, first.c0),
    columns: first.c1 > first.c0 && spans(first.r0, first.c1),
  };
  const input: FormatCellsInput = {
    style: { ...cell.style, numberFormat: number_format },
    sample: cell.resolved,
    font,
    lineColor: deps.theme().fg,
    borders: {
      top: line(first.r0, first.c0, "top"),
      bottom: line(first.r1, first.c0, "bottom"),
      left: line(first.r0, first.c0, "left"),
      right: line(first.r0, first.c1, "right"),
      insideHorizontal: inside.rows ? line(first.r0, first.c0, "bottom") : undefined,
      insideVertical: inside.columns ? line(first.r0, first.c0, "right") : undefined,
    },
    diagonal: cell_at(first.r0, first.c0).style.border?.diagonal,
    inside,
    tab,
    onChange: preview && ((change) => preview(formatPreview(rects, change))),
  };
  return formatCellsDialog(grid, input).result.then((change) => {
    preview?.(null);
    if (change === null) return null;
    const borders =
      change.borders === null ? [] : selectionBorderEditPatches(deps, rects, change.borders);
    return { style: change.style, borders };
  });
}

/**
 * Open Format Cells over `host`. `result` resolves to the changes on OK, or
 * to `null` on Cancel, Escape or close. The tabs follow the ARIA tabs
 * pattern: arrow keys move between them, Tab enters the shown panel.
 */
export function formatCellsDialog(
  grid: DialogHost,
  input: FormatCellsInput,
): { readonly result: Promise<FormatCellsChange | null>; close(): void } {
  const id = `sheetwrite-format-cells-${++dialog_count}`;
  const { style } = input;
  const body = document.createElement("div");
  body.className = "sheetwrite-format-cells";
  const tabs = dialogTabs(id, "Format Cells");
  // The tabs are added in this order below.
  const start_tab = Math.max(0, FORMAT_CELLS_TABS.indexOf(input.tab ?? "number"));

  const number_panel = tabs.add("Number");
  const start_parts = numberFormatParts(style.numberFormat);
  const start_code = numberFormatCode(start_parts);
  // Each setting the user changes previews at once, as OK would apply it;
  // `change` is defined below, once every control exists.
  const notify = (): void => input.onChange?.(change());
  // Every list and box calls this when it changes; it is defined below, once they all exist.
  const changed = (): void => {
    refresh_number();
    notify();
  };
  const category = dialogListbox(
    `${id}-category`,
    "Category",
    CATEGORIES.map((name) => [name, name] as const),
    start_parts.category,
    () => {
      // Choosing Custom starts from the code the other settings made, as Excel does.
      if (category.value() === "Custom" && custom.value.trim() === "") custom.value = start_code;
      changed();
    },
  );
  category.list.style.setProperty("--sheetwrite-rows", String(CATEGORIES.length));
  const decimals = number_box(0, MAX_DECIMALS, start_parts.decimals);
  const thousands = checkbox("Use 1000 Separator (,)", start_parts.thousands);
  const negative = dropdown(
    [
      ["minus", "-1,234.10"],
      ["parentheses", "(1,234.10)"],
    ],
    start_parts.parentheses ? "parentheses" : "minus",
  );
  // Excel lists each date and time type as a value in it: the cell's own, or its example.
  const example = typeof input.sample === "number" ? input.sample : EXAMPLE_DATE_TIME;
  const type_list = (
    name: NumberCategory,
    types: readonly (readonly [string, string])[],
  ): DialogListbox =>
    dialogListbox(
      `${id}-${name.toLowerCase()}-type`,
      "Type",
      types,
      start_parts.category === name ? start_parts.code : (types[0]?.[0] ?? ""),
      changed,
    );
  const date_type = type_list(
    "Date",
    DATE_TYPES.map((code) => [code, formatNumber(example, code)] as const),
  );
  const time_type = type_list(
    "Time",
    TIME_TYPES.map((code) => [code, formatNumber(example, code)] as const),
  );
  const fraction_type = type_list("Fraction", FRACTION_TYPES);
  const special_type = type_list("Special", SPECIAL_TYPES);
  const custom = document.createElement("input");
  custom.type = "text";
  custom.className = "sheetwrite-dialog-control sheetwrite-input";
  custom.maxLength = 255;
  custom.value = start_code;
  const custom_error = document.createElement("span");
  custom_error.id = `${id}-custom-error`;
  custom_error.className = "sheetwrite-dialog-error";
  custom_error.textContent = "Enter a format code.";
  custom_error.hidden = true;
  const sample = document.createElement("output");
  sample.className = "sheetwrite-dialog-preview sheetwrite-format-cells-sample";
  sample.setAttribute("aria-live", "polite");
  const decimals_field = field("Decimal places", decimals);
  const negative_field = field("Negative numbers", negative);
  const custom_field = field("Type", custom);
  custom_field.append(custom_error);
  const type_lists: ReadonlyArray<readonly [NumberCategory, DialogListbox]> = [
    ["Date", date_type],
    ["Time", time_type],
    ["Fraction", fraction_type],
    ["Special", special_type],
  ];
  const parts = (): NumberFormatParts => {
    const name = category.value() as NumberCategory;
    const count = Math.min(MAX_DECIMALS, Math.max(0, Math.trunc(Number(decimals.value) || 0)));
    const typed = type_lists.find(([list_category]) => list_category === name)?.[1];
    return {
      category: name,
      decimals: count,
      thousands: thousands.input.checked,
      parentheses: negative.value === "parentheses",
      code: typed?.value() ?? custom.value.trim(),
    };
  };
  const refresh_number = (): void => {
    const name = category.value() as NumberCategory;
    decimals_field.hidden = ![
      "Number",
      "Currency",
      "Accounting",
      "Percentage",
      "Scientific",
    ].includes(name);
    thousands.wrapper.hidden = name !== "Number";
    negative_field.hidden = name !== "Number" && name !== "Currency";
    for (const [list_category, list] of type_lists) list.element.hidden = name !== list_category;
    custom_field.hidden = name !== "Custom";
    // The negative choices show -1234.10 in the format each would make, as Excel's list does.
    negative.setOptions(
      (["minus", "parentheses"] as const).map((choice): DropdownOption => {
        const code = numberFormatCode({ ...parts(), parentheses: choice === "parentheses" });
        return [choice, formatNumber(NEGATIVE_EXAMPLE, code)];
      }),
    );
    const code = numberFormatCode(parts());
    const missing = name === "Custom" && code === "";
    custom.setAttribute("aria-invalid", String(missing));
    if (missing) custom.setAttribute("aria-describedby", custom_error.id);
    else custom.removeAttribute("aria-describedby");
    custom_error.hidden = !missing;
    let shown = "";
    if (input.sample !== null && input.sample !== "" && code !== "") {
      try {
        shown =
          typeof input.sample === "number" || typeof input.sample === "string"
            ? formatNumber(input.sample, code)
            : String(input.sample).toUpperCase();
      } catch {
        shown = "";
      }
    }
    sample.textContent = shown;
    // Excel's sample shows the number in its section's color, such as `[Red]`.
    sample.style.color =
      typeof input.sample === "number" ? (numberFormatColor(input.sample, code) ?? "") : "";
  };
  for (const control of [decimals, thousands.input, negative, custom]) {
    control.addEventListener("input", changed);
    control.addEventListener("change", changed);
  }
  // Excel's Number tab: the categories on the left; the sample and the
  // category's settings on the right.
  const settings = document.createElement("div");
  settings.className = "sheetwrite-dialog-section";
  settings.append(
    field("Sample", sample),
    decimals_field,
    thousands.wrapper,
    negative_field,
    ...type_lists.map(([, list]) => list.element),
    custom_field,
  );
  const columns = document.createElement("div");
  columns.className = "sheetwrite-dialog-columns";
  columns.append(category.element, settings);
  number_panel.append(columns);
  refresh_number();

  const alignment_panel = tabs.add("Alignment");
  const start_align = style.align ?? "general";
  const start_vertical = style.verticalAlign ?? "middle";
  const start_indent = style.indent ?? 0;
  const start_rotation = style.textRotation ?? 0;
  const horizontal = dropdown(HORIZONTAL_ALIGNMENTS, start_align);
  const vertical = dropdown(VERTICAL_ALIGNMENTS, start_vertical);
  const indent = number_box(0, MAX_CELL_INDENT, start_indent);
  const wrap = checkbox("Wrap text", style.wrap === true);
  const shrink = checkbox("Shrink to fit", style.shrinkToFit === true);
  const orientation = orientation_control(start_rotation, notify);
  const refresh_alignment = (): void => {
    // Excel offers an indent only to the alignments that start from an edge,
    // and Shrink to fit only to text that stays on one line.
    const indented = INDENTED_ALIGNMENTS[horizontal.value] === true;
    indent.disabled = !indented;
    if (!indented) indent.value = "0";
    shrink.input.disabled =
      wrap.input.checked || horizontal.value === "justify" || horizontal.value === "distributed";
  };
  for (const control of [horizontal, wrap.input])
    control.addEventListener("change", refresh_alignment);
  refresh_alignment();
  // Excel's Alignment tab: Text alignment and Text control, and beside them
  // Orientation; on a phone, one over the other.
  const text_settings = document.createElement("div");
  text_settings.className = "sheetwrite-dialog-section";
  const horizontal_row = document.createElement("div");
  horizontal_row.className = "sheetwrite-dialog-row";
  horizontal_row.append(field("Horizontal", horizontal), field("Indent", indent));
  text_settings.append(
    group("Text alignment", horizontal_row, field("Vertical", vertical)),
    group("Text control", wrap.wrapper, shrink.wrapper),
  );
  const alignment = document.createElement("div");
  alignment.className = "sheetwrite-dialog-columns";
  alignment.dataset.columns = "even";
  alignment.append(text_settings, group("Orientation", orientation.element));
  alignment_panel.append(alignment);

  const font_panel = tabs.add("Font");
  const theme_font = fontShorthandParts(input.font);
  const start_family = style.fontFamily ?? "";
  const family = dialogListbox(
    `${id}-font`,
    "Font",
    [
      ["", `${theme_font.family ?? "Theme font"} (default)`],
      ...FONT_FAMILIES.filter((name) => name !== theme_font.family).map(
        (name) => [name, name] as const,
      ),
      ...(start_family !== "" && !FONT_FAMILIES.includes(start_family)
        ? [[start_family, start_family] as const]
        : []),
    ],
    start_family,
    () => changed_font(),
  );
  const start_face = FONT_STYLES.find(
    ([, , bold, italic]) => bold === (style.bold === true) && italic === (style.italic === true),
  )![0];
  const face = dialogListbox(
    `${id}-font-style`,
    "Font style",
    FONT_STYLES.map(([value, label]) => [value, label] as const),
    start_face,
    () => changed_font(),
  );
  const start_points = pixelsToPoints(style.fontSize ?? theme_font.px ?? pointsToPixels(11));
  const sizes = [...new Set([...FONT_SIZES_PT, start_points])].sort((a, b) => a - b);
  const size = dialogListbox(
    `${id}-size`,
    "Size",
    sizes.map((points) => [String(points), String(points)] as const),
    String(start_points),
    () => changed_font(),
  );
  for (const list of [family, face, size]) list.list.style.setProperty("--sheetwrite-rows", "7");
  const start_underline =
    style.underline === true
      ? "single"
      : typeof style.underline === "string"
        ? style.underline
        : "none";
  const underline = dropdown(UNDERLINES, start_underline);
  const strikethrough = checkbox("Strikethrough", style.strikethrough === true);
  const start_color = style.color === undefined ? null : hexColor(style.color);
  const font_color = colorButton(
    `${id}-font-color`,
    "Color",
    "Automatic",
    "var(--sheetwrite-color-ink)",
    start_color,
    () => changed_font(),
  );
  const font_preview = document.createElement("div");
  font_preview.className = "sheetwrite-dialog-preview sheetwrite-format-cells-font-preview";
  font_preview.textContent = "AaBbCcYyZz";
  const font_lists = document.createElement("div");
  font_lists.className = "sheetwrite-format-cells-font";
  font_lists.append(family.element, face.element, size.element);
  // Excel's Font tab: Font, Font style and Size lists; then Underline and
  // Color; then Effects and the Preview.
  const font_details = document.createElement("div");
  font_details.className = "sheetwrite-dialog-columns";
  font_details.dataset.columns = "even";
  font_details.append(
    field("Underline", underline),
    font_color.element,
    group("Effects", strikethrough.wrapper),
    field("Preview", font_preview),
  );
  font_panel.append(font_lists, font_details);

  const border_panel = tabs.add("Border");
  const edits: { -readonly [Line in BorderLine]?: CellBorder | null } = {};
  const shown_line = (line: BorderLine): CellBorder | null =>
    line in edits ? (edits[line] ?? null) : (input.borders?.[line] ?? null);
  const line_style = dialogListbox(
    `${id}-line-style`,
    "Style",
    LINE_STYLES.map(([value, label, line]) => {
      const sample = document.createElement("span");
      sample.className = "sheetwrite-format-cells-line";
      sample.style.borderTop = `${line.width}px ${line.style} currentColor`;
      const name = document.createElement("span");
      name.textContent = label;
      const option = document.createDocumentFragment();
      option.append(sample, name);
      return [value, option] as const;
    }),
    "thin",
    () => {},
  );
  line_style.list.style.setProperty("--sheetwrite-rows", String(LINE_STYLES.length));
  const line_color = colorButton(
    `${id}-line-color`,
    "Color",
    "Automatic",
    input.lineColor,
    null,
    () => {},
  );
  /** The line the Style and Color choices make, which presets and buttons apply. */
  const chosen_line = (): CellBorder => {
    const [, , line] = LINE_STYLES.find(([value]) => value === line_style.value())!;
    return { ...line, color: line_color.value() ?? input.lineColor };
  };
  const inside = input.inside ?? { rows: false, columns: false };
  const line_buttons = new Map<BorderLine, HTMLButtonElement>();
  const icon_button = (icon: IconName, label: string): HTMLButtonElement => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "sheetwrite-icon-button";
    button.title = label;
    button.setAttribute("aria-label", label);
    button.append(iconNode(icon, grid.icons()));
    return button;
  };
  /** Whether the selection has the line: inside lines need two rows or two columns. */
  const has_line = (line: BorderLine): boolean =>
    (line !== "insideHorizontal" || inside.rows) && (line !== "insideVertical" || inside.columns);
  const line_button = (line: BorderLine): HTMLButtonElement => {
    const [icon, label] = BORDER_LINES[line];
    const button = icon_button(icon, label);
    button.disabled = !has_line(line);
    button.addEventListener("click", () => {
      // As Excel: a line already drawn in the chosen style comes off; otherwise it is drawn.
      const next = chosen_line();
      edits[line] = same_line(shown_line(line), next) ? null : next;
      changed_border();
    });
    line_buttons.set(line, button);
    return button;
  };
  let diagonal_edit: CellDiagonalBorder | null | undefined;
  const shown_diagonal = (): CellDiagonalBorder | null =>
    diagonal_edit === undefined ? (input.diagonal ?? null) : diagonal_edit;
  const diagonal_buttons = new Map<"up" | "down", HTMLButtonElement>();
  const diagonal_button = (corner: "up" | "down"): HTMLButtonElement => {
    const button =
      corner === "up"
        ? icon_button("borderDiagonalUp", "Diagonal up border")
        : icon_button("borderDiagonalDown", "Diagonal down border");
    button.addEventListener("click", () => {
      // As a line button: a diagonal already drawn in the chosen style comes off.
      // Excel keeps one line for both diagonals, so drawing one restyles the other.
      const shown = shown_diagonal();
      const next = chosen_line();
      const off = shown?.[corner] === true && same_line(shown, next);
      const up = corner === "up" ? !off : shown?.up === true;
      const down = corner === "down" ? !off : shown?.down === true;
      const { up: _up, down: _down, ...line } = off && shown ? shown : { ...next };
      diagonal_edit =
        up || down ? { ...line, ...(up ? { up } : {}), ...(down ? { down } : {}) } : null;
      changed_border();
    });
    diagonal_buttons.set(corner, button);
    return button;
  };
  const presets = document.createElement("div");
  presets.className = "sheetwrite-format-cells-presets";
  for (const [icon, label, lines] of [
    ["borderNone", "None", BORDER_LINE_NAMES],
    ["borderOutside", "Outline", OUTLINE],
    ["borderInside", "Inside", INSIDE],
  ] as const) {
    const preset = document.createElement("div");
    preset.className = "sheetwrite-format-cells-preset";
    const button = icon_button(icon, label);
    const caption = document.createElement("span");
    caption.textContent = label;
    caption.setAttribute("aria-hidden", "true");
    const applies = lines.filter(has_line);
    button.disabled = applies.length === 0;
    button.addEventListener("click", () => {
      for (const line of applies) edits[line] = label === "None" ? null : chosen_line();
      // None takes the diagonals off too.
      if (label === "None") diagonal_edit = null;
      changed_border();
    });
    preset.append(button, caption);
    presets.append(preset);
  }
  // Excel's border diagram: Top, inside horizontal and Bottom beside the
  // preview; Left, inside vertical and Right under it.
  const cells = document.createElement("div");
  cells.className = "sheetwrite-format-cells-border-cells";
  cells.style.gridTemplateColumns = inside.columns ? "1fr 1fr" : "1fr";
  const cell_count = (inside.rows ? 2 : 1) * (inside.columns ? 2 : 1);
  for (let at = 0; at < cell_count; at++) {
    const text = document.createElement("span");
    text.textContent = "Text";
    cells.append(text);
  }
  const preview_box = document.createElement("div");
  preview_box.className = "sheetwrite-format-cells-border-preview";
  preview_box.setAttribute("role", "img");
  preview_box.append(cells);
  const side = document.createElement("div");
  side.className = "sheetwrite-format-cells-border-side";
  side.append(line_button("top"), line_button("insideHorizontal"), line_button("bottom"));
  const foot = document.createElement("div");
  foot.className = "sheetwrite-format-cells-border-foot";
  foot.append(
    diagonal_button("up"),
    line_button("left"),
    line_button("insideVertical"),
    line_button("right"),
    diagonal_button("down"),
  );
  const diagram = document.createElement("div");
  diagram.className = "sheetwrite-format-cells-border";
  diagram.append(side, preview_box, foot);
  const border_note = document.createElement("p");
  border_note.className = "sheetwrite-dialog-note";
  border_note.textContent =
    "Choose a line style and color, then click a preset or a border button.";
  // Excel's layout: Line beside the Presets over the diagram; one column on a phone.
  const border_layout = document.createElement("div");
  border_layout.className = "sheetwrite-format-cells-borders";
  border_layout.append(
    group("Line", line_style.element, line_color.element),
    group("Presets", presets),
    group("Border", diagram),
  );
  border_panel.append(border_layout, border_note);
  const refresh_border = (): void => {
    const css = (line: BorderLine): string => {
      const shown = shown_line(line);
      return shown
        ? `${shown.width ?? 1}px ${shown.style ?? "solid"} ${shown.color ?? input.lineColor}`
        : "";
    };
    for (const [line, button] of line_buttons) {
      button.setAttribute("aria-pressed", String(shown_line(line) !== null));
    }
    cells.style.borderTop = css("top");
    cells.style.borderBottom = css("bottom");
    cells.style.borderLeft = css("left");
    cells.style.borderRight = css("right");
    const columns = inside.columns ? 2 : 1;
    for (const [at, text] of [...cells.children].entries()) {
      if (!(text instanceof HTMLElement)) continue;
      text.style.borderTop = at >= columns ? css("insideHorizontal") : "";
      text.style.borderLeft = at % columns === 1 ? css("insideVertical") : "";
    }
    const diagonal = shown_diagonal();
    for (const [corner, button] of diagonal_buttons) {
      button.setAttribute("aria-pressed", String(diagonal?.[corner] === true));
    }
    const diagonal_css = (to: string, line: CellDiagonalBorder | null): string =>
      line
        ? `linear-gradient(to ${to}, transparent calc(50% - 0.5px), ${line.color ?? input.lineColor} calc(50% - 0.5px), ${line.color ?? input.lineColor} calc(50% + 0.5px), transparent calc(50% + 0.5px))`
        : "";
    cells.style.backgroundImage = [
      diagonal_css("top right", diagonal?.down ? diagonal : null),
      diagonal_css("bottom right", diagonal?.up ? diagonal : null),
    ]
      .filter(Boolean)
      .join(", ");
    const drawn = [
      ...BORDER_LINE_NAMES.filter((line) => shown_line(line) !== null).map(
        (line) => BORDER_LINES[line][1],
      ),
      ...(diagonal?.up ? ["Diagonal up border"] : []),
      ...(diagonal?.down ? ["Diagonal down border"] : []),
    ];
    preview_box.setAttribute(
      "aria-label",
      drawn.length === 0 ? "Preview: no borders" : `Preview: ${drawn.join(", ")}`,
    );
  };
  const changed_border = (): void => {
    refresh_border();
    notify();
  };
  refresh_border();

  const fill_panel = tabs.add("Fill");
  const start_fill = style.backgroundColor === undefined ? null : hexColor(style.backgroundColor);
  const fill = colorPalette("Background Color", "No Color", start_fill, () => {
    gradient = undefined;
    refresh_fill();
    refresh_font();
    notify();
  });
  const start_pattern = style.patternStyle ?? "none";
  const pattern = dropdown(PATTERN_STYLES, start_pattern);
  const start_pattern_color =
    style.patternColor === undefined ? null : hexColor(style.patternColor);
  const pattern_color = colorButton(
    `${id}-pattern-color`,
    "Pattern Color",
    "Automatic",
    input.lineColor,
    start_pattern_color,
    () => {
      refresh_fill();
      notify();
    },
  );
  pattern.addEventListener("change", () => {
    gradient = undefined;
    refresh_fill();
  });
  /** The Fill Effects gradient chosen in this dialog; `undefined` until then. */
  let gradient: CellGradientFill | undefined;
  const effects = document.createElement("button");
  effects.type = "button";
  effects.className = "sheetwrite-button";
  effects.textContent = "Fill Effects…";
  effects.addEventListener("click", () => {
    void fillEffectsDialog(grid, gradient ?? style.gradientFill, dialog.result).then((chosen) => {
      if (chosen === null) return;
      gradient = chosen;
      refresh_fill();
      notify();
    });
  });
  const fill_sample = document.createElement("div");
  fill_sample.className = "sheetwrite-format-cells-fill-sample";
  fill_sample.setAttribute("role", "img");
  // Excel's Fill tab: Background Color, its palette and More Colors…, and
  // Fill Effects…; beside them Pattern Color, Pattern Style and the Sample.
  const fill_side = document.createElement("div");
  fill_side.append(
    pattern_color.element,
    field("Pattern Style", pattern),
    field("Sample", fill_sample),
  );
  const fill_layout = document.createElement("div");
  fill_layout.className = "sheetwrite-format-cells-fill";
  fill_layout.append(group("Background Color", fill.element, effects), fill_side);
  fill_panel.append(fill_layout);
  const refresh_fill = (): void => {
    const color = fill.value();
    const shown_gradient =
      gradient ??
      (fill.value() === start_fill && pattern.value === start_pattern
        ? style.gradientFill
        : undefined);
    const style_value = pattern.value;
    const tile =
      shown_gradient === undefined && style_value !== "none" && style_value !== "solid"
        ? patternTileUrl(
            style_value as CellPatternStyle,
            pattern_color.value() ?? input.lineColor,
            color ?? undefined,
          )
        : null;
    const solid = style_value === "solid" ? (pattern_color.value() ?? input.lineColor) : color;
    fill_sample.style.background = shown_gradient
      ? gradientCss(shown_gradient)
      : tile
        ? `url(${tile})`
        : (solid ?? "");
    fill_sample.setAttribute("aria-label", color === null ? "No Color" : colorName(color));
  };
  refresh_fill();

  /** The Font tab's Preview: the sample text as the cell would show it, on its fill. */
  const refresh_font = (): void => {
    const [, , bold, italic] = FONT_STYLES.find(([value]) => value === face.value())!;
    const preview = font_preview.style;
    preview.fontFamily = family.value() || (theme_font.family ?? "");
    preview.fontSize = `${pointsToPixels(Number(size.value()))}px`;
    preview.fontWeight = bold ? "bold" : "normal";
    preview.fontStyle = italic ? "italic" : "normal";
    const underline_value = underline.value;
    preview.textDecorationLine =
      [
        underline_value !== "none" ? "underline" : "",
        strikethrough.input.checked ? "line-through" : "",
      ]
        .filter(Boolean)
        .join(" ") || "none";
    preview.textDecorationStyle =
      underline_value === "double" || underline_value === "doubleAccounting" ? "double" : "";
    preview.color = font_color.value() ?? "";
    preview.backgroundColor = fill.value() ?? "";
  };
  const changed_font = (): void => {
    refresh_font();
    notify();
  };
  for (const control of [underline, strikethrough.input]) {
    control.addEventListener("change", refresh_font);
  }
  refresh_font();

  if (input.numberOnly) {
    number_panel.removeAttribute("role");
    number_panel.removeAttribute("aria-labelledby");
    body.append(number_panel);
  } else body.append(tabs.list, ...tabs.panels);
  tabs.show(input.numberOnly ? 0 : start_tab);
  body.addEventListener("input", notify);
  body.addEventListener("change", notify);

  /** Only what changed, so the other properties of a mixed selection stay. */
  const change = (): FormatCellsChange => {
    const next: Partial<CellStyle> = {};
    const code = numberFormatCode(parts());
    if (code !== start_code) next.numberFormat = code;
    if (horizontal.value !== start_align) {
      next.align = isCellAlign(horizontal.value) ? horizontal.value : undefined;
    }
    if (vertical.value !== start_vertical && isCellVerticalAlign(vertical.value)) {
      next.verticalAlign = vertical.value;
    }
    const indent_level = Math.min(
      MAX_CELL_INDENT,
      Math.max(0, Math.trunc(Number(indent.value) || 0)),
    );
    if (indent_level !== start_indent) next.indent = indent_level || undefined;
    if (wrap.input.checked !== (style.wrap === true)) next.wrap = wrap.input.checked;
    if (shrink.input.checked !== (style.shrinkToFit === true)) {
      next.shrinkToFit = shrink.input.checked;
    }
    const rotation = orientation.value();
    if (rotation !== start_rotation) next.textRotation = rotation || undefined;
    if (family.value() !== start_family)
      next.fontFamily = family.value() === "" ? undefined : family.value();
    if (Number(size.value()) !== start_points) next.fontSize = pointsToPixels(Number(size.value()));
    const [, , bold, italic] = FONT_STYLES.find(([value]) => value === face.value())!;
    if (bold !== (style.bold === true)) next.bold = bold;
    if (italic !== (style.italic === true)) next.italic = italic;
    if (underline.value !== start_underline) {
      next.underline =
        underline.value === "none"
          ? false
          : underline.value === "single"
            ? true
            : (underline.value as CellUnderline);
    }
    if (strikethrough.input.checked !== (style.strikethrough === true)) {
      next.strikethrough = strikethrough.input.checked;
    }
    if (font_color.value() !== start_color) next.color = font_color.value() ?? undefined;
    if (fill.value() !== start_fill) next.backgroundColor = fill.value() ?? undefined;
    // Excel's fills replace one another: a gradient, a pattern, or a solid color.
    const pattern_value = pattern.value;
    if (gradient) {
      Object.assign(next, {
        gradientFill: gradient,
        patternStyle: undefined,
        patternColor: undefined,
        backgroundColor: undefined,
      });
    } else if (pattern_value !== start_pattern || pattern_color.value() !== start_pattern_color) {
      const chosen_color = pattern_color.value() ?? undefined;
      if (pattern_value === "solid") {
        Object.assign(next, {
          backgroundColor: chosen_color ?? input.lineColor,
          patternStyle: undefined,
          patternColor: undefined,
        });
      } else {
        Object.assign(next, {
          patternStyle: pattern_value === "none" ? undefined : pattern_value,
          patternColor: pattern_value === "none" ? undefined : chosen_color,
        });
      }
      next.gradientFill = undefined;
    } else if (fill.value() !== start_fill) {
      next.gradientFill = undefined;
    }
    const border_edits: BorderEdits = {
      ...edits,
      ...(diagonal_edit !== undefined ? { diagonal: diagonal_edit } : {}),
    };
    return {
      style: next,
      borders: Object.keys(border_edits).length > 0 ? border_edits : null,
    };
  };

  const dialog = openDialog(grid, {
    title: "Format Cells",
    size: "large",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
    initialFocus: input.numberOnly ? category.list : tabs.tabs[start_tab],
    accept: () => {
      if (category.value() !== "Custom" || custom.value.trim() !== "") return true;
      tabs.show(0);
      custom.focus();
      return false;
    },
  });
  dialog.element.classList.add("sheetwrite-format-cells-dialog");
  // The tabs share the tallest one's height, so switching tabs does not move
  // the buttons. Measured once, now it is laid out; the stylesheet drops it
  // where the dialog fills a phone's screen and scrolls.
  const tallest = Math.max(
    ...tabs.panels.map((panel) => {
      const hidden = panel.hidden;
      panel.hidden = false;
      const height = panel.getBoundingClientRect().height;
      panel.hidden = hidden;
      return height;
    }),
  );
  body.style.setProperty("--sheetwrite-format-cells-height", `${tallest}px`);
  return {
    result: dialog.result.then((value) => (value === "ok" ? change() : null)),
    close: () => dialog.close(),
  };
}
