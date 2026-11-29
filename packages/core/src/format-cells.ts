/**
 * Excel's Format Cells dialog (Ctrl+1): Number, Alignment, Font, Border and
 * Fill tabs over the grid's style actions. It loads on first use, with
 * the dialog shell it uses.
 */

import {
  dialogCheckbox as checkbox,
  dialogField as field,
  type DialogListbox,
  dialogListbox,
  dialogRadios,
  dialogSelect as select,
  dialogTabs,
} from "./dialog-fields.js";
import { type DialogHost, openDialog } from "./dialog.js";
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
import { formatNumber, numberFormatColor } from "./number-format.js";
import type { PaintedWindowTransform } from "./read-window-controller.js";
import type { SelRect } from "./selection.js";
import type { StyleActionsDeps } from "./style-actions.js";
import type { CellAlign, CellScalar, CellStyle, CellVerticalAlign } from "./types/cell.js";
import type { BorderPreset } from "./types/grid.js";

/** What the dialog starts from: the active cell. */
export interface FormatCellsInput {
  /** The active cell's style, with its column's number format when it has none of its own. */
  readonly style: CellStyle;
  /** The active cell's value, shown in the Number tab's sample. */
  readonly sample: CellScalar;
  /** The theme's font shorthand, for the size and family an unstyled cell shows. */
  readonly font: string;
  /** Called with what OK would change each time the user changes a setting. */
  readonly onChange?: (change: FormatCellsChange) => void;
}

/** What OK changes: only the properties the user changed, and a border preset. */
export interface FormatCellsChange {
  readonly style: Partial<CellStyle>;
  readonly border: BorderPreset | null;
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

/** `#rgb` or `#rrggbb` as the `#rrggbb` a color input takes; black otherwise. */
function color_input_value(color: string | undefined): string {
  if (color === undefined) return "#000000";
  if (/^#[0-9a-f]{6}$/i.test(color)) return color.toLowerCase();
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(color);
  return short
    ? `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}`.toLowerCase()
    : "#000000";
}

let dialog_count = 0;

/**
 * Open Format Cells for the selection behind `deps`, showing its active
 * cell's format, with its column's number format when it has none of its
 * own. Resolves to the changes on OK, or to `null`. While it is open,
 * `preview` receives a transform of the painted windows that shows the
 * selected cells as OK would format them; it receives `null` when the dialog
 * closes, before the result resolves.
 */
export function formatSelectionDialog(
  grid: DialogHost,
  deps: StyleActionsDeps,
  font: string,
  preview?: (transform: PaintedWindowTransform | null) => void,
): Promise<FormatCellsChange | null> {
  const focus = deps.selection().focusCell;
  if (focus === null) return Promise.resolve(null);
  const anchor = deps.anchorCell(focus.row, focus.col);
  const cell = deps.store.getCell({
    sheet: deps.activeSheet(),
    row: deps.toDataRow(anchor.row),
    col: anchor.col,
  });
  const number_format = cell.style.numberFormat ?? deps.sheet().columns[anchor.col]?.numberFormat;
  const rects: SelRect[] = [];
  deps.selection().forEachRect((rect) => rects.push(rect));
  const color = deps.theme().fg;
  const input = {
    style: { ...cell.style, numberFormat: number_format },
    sample: cell.resolved,
    font,
    onChange:
      preview && ((change: FormatCellsChange) => preview(formatPreview(rects, change, color))),
  };
  return formatCellsDialog(grid, input).result.then((change) => {
    preview?.(null);
    return change;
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

  const number_panel = tabs.add("Number");
  const start_parts = numberFormatParts(style.numberFormat);
  const start_code = numberFormatCode(start_parts);
  // Every list and box calls this when it changes; it is defined below, once they all exist.
  const changed = (): void => refresh_number();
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
  const decimals = document.createElement("input");
  decimals.type = "number";
  decimals.min = "0";
  decimals.max = String(MAX_DECIMALS);
  decimals.className = "sheetwrite-dialog-control sheetwrite-input";
  decimals.value = String(start_parts.decimals);
  const thousands = checkbox("Use 1000 Separator (,)", start_parts.thousands);
  const negative = select(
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
    for (const option of negative.options) {
      const code = numberFormatCode({ ...parts(), parentheses: option.value === "parentheses" });
      option.textContent = formatNumber(NEGATIVE_EXAMPLE, code);
    }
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
  const horizontal = select(
    [
      ["general", "General"],
      ["left", "Left"],
      ["center", "Center"],
      ["right", "Right"],
    ],
    start_align,
  );
  const vertical = select(
    [
      ["top", "Top"],
      ["middle", "Center"],
      ["bottom", "Bottom"],
    ],
    start_vertical,
  );
  const wrap = checkbox("Wrap text", style.wrap === true);
  const alignment_row = document.createElement("div");
  alignment_row.className = "sheetwrite-dialog-row";
  alignment_row.append(field("Horizontal", horizontal), field("Vertical", vertical));
  alignment_panel.append(alignment_row, wrap.wrapper);

  const font_panel = tabs.add("Font");
  const theme_font = fontShorthandParts(input.font);
  const start_family = style.fontFamily ?? "";
  const family = select(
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
  );
  const start_points = pixelsToPoints(style.fontSize ?? theme_font.px ?? pointsToPixels(11));
  const sizes = [...new Set([...FONT_SIZES_PT, start_points])].sort((a, b) => a - b);
  const size = select(
    sizes.map((points) => [String(points), String(points)] as const),
    String(start_points),
  );
  const bold = checkbox("Bold", style.bold === true);
  const italic = checkbox("Italic", style.italic === true);
  const underline = checkbox("Underline", style.underline === true);
  const strikethrough = checkbox("Strikethrough", style.strikethrough === true);
  const automatic_color = checkbox("Automatic color", style.color === undefined);
  const color = document.createElement("input");
  color.type = "color";
  color.className = "sheetwrite-dialog-control sheetwrite-control";
  color.value = color_input_value(style.color);
  color.disabled = style.color === undefined;
  automatic_color.input.addEventListener("change", () => {
    color.disabled = automatic_color.input.checked;
  });
  const font_row = document.createElement("div");
  font_row.className = "sheetwrite-dialog-row";
  font_row.append(field("Font", family), field("Size", size));
  const effects = document.createElement("fieldset");
  effects.className = "sheetwrite-dialog-choices";
  const effects_legend = document.createElement("legend");
  effects_legend.className = "sheetwrite-dialog-heading sheetwrite-heading";
  effects_legend.textContent = "Font style";
  effects.append(
    effects_legend,
    bold.wrapper,
    italic.wrapper,
    underline.wrapper,
    strikethrough.wrapper,
  );
  const color_row = document.createElement("div");
  color_row.className = "sheetwrite-dialog-row";
  color_row.append(automatic_color.wrapper, field("Color", color));
  font_panel.append(font_row, effects, color_row);

  const border_panel = tabs.add("Border");
  const border = dialogRadios(
    `${id}-border`,
    "Presets",
    [
      ["keep", "No change"],
      ["none", "None"],
      ["outside", "Outline"],
      ["all", "All borders"],
      ["thickOutside", "Thick outline"],
      ["top", "Top"],
      ["bottom", "Bottom"],
      ["left", "Left"],
      ["right", "Right"],
    ],
    "keep",
  );
  border_panel.append(border.group);

  const fill_panel = tabs.add("Fill");
  const start_fill = style.backgroundColor === undefined ? "none" : "color";
  const fill = dialogRadios(
    `${id}-fill`,
    "Background Color",
    [
      ["none", "No Color"],
      ["color", "Color"],
    ],
    start_fill,
  );
  const fill_color = document.createElement("input");
  fill_color.className = "sheetwrite-dialog-control sheetwrite-control";
  fill_color.type = "color";
  fill_color.value = color_input_value(style.backgroundColor ?? "#ffffff");
  fill_color.setAttribute("aria-label", "Background color");
  fill_color.addEventListener("input", () => {
    for (const option of fill.inputs) option.checked = option.value === "color";
  });
  fill_panel.append(fill.group, fill_color);

  body.append(tabs.list, ...tabs.panels);
  tabs.show(0);
  // Each setting the user changes previews at once, as OK would apply it.
  const notify = (): void => input.onChange?.(change());
  body.addEventListener("input", notify);
  body.addEventListener("change", notify);

  /** Only what changed, so the other properties of a mixed selection stay. */
  const change = (): FormatCellsChange => {
    const next: Partial<CellStyle> = {};
    const code = numberFormatCode(parts());
    if (code !== start_code) next.numberFormat = code;
    if (horizontal.value !== start_align) {
      next.align = horizontal.value === "general" ? undefined : (horizontal.value as CellAlign);
    }
    if (vertical.value !== start_vertical) next.verticalAlign = vertical.value as CellVerticalAlign;
    if (wrap.input.checked !== (style.wrap === true)) next.wrap = wrap.input.checked;
    if (family.value !== start_family)
      next.fontFamily = family.value === "" ? undefined : family.value;
    if (Number(size.value) !== start_points) next.fontSize = pointsToPixels(Number(size.value));
    for (const [key, box] of [
      ["bold", bold],
      ["italic", italic],
      ["underline", underline],
      ["strikethrough", strikethrough],
    ] as const) {
      if (box.input.checked !== (style[key] === true)) next[key] = box.input.checked;
    }
    const next_color = automatic_color.input.checked ? undefined : color.value;
    if (next_color !== (style.color === undefined ? undefined : color_input_value(style.color))) {
      next.color = next_color;
    }
    const next_fill = fill.value() === "none" ? undefined : fill_color.value;
    if (
      next_fill !==
      (style.backgroundColor === undefined ? undefined : color_input_value(style.backgroundColor))
    ) {
      next.backgroundColor = next_fill;
    }
    const preset = border.value();
    return { style: next, border: preset === "keep" ? null : (preset as BorderPreset) };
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
    initialFocus: tabs.tabs[0],
    accept: () => {
      if (category.value() !== "Custom" || custom.value.trim() !== "") return true;
      tabs.show(0);
      custom.focus();
      return false;
    },
  });
  dialog.element.classList.add("sheetwrite-format-cells-dialog");
  // The tabs share the tallest one's height, so switching tabs neither jumps
  // nor leaves a void under a short one. Measured once, now it is laid out.
  const tallest = Math.max(
    ...tabs.panels.map((panel) => {
      const hidden = panel.hidden;
      panel.hidden = false;
      const height = panel.getBoundingClientRect().height;
      panel.hidden = hidden;
      return height;
    }),
  );
  for (const panel of tabs.panels) panel.style.minHeight = `${tallest}px`;
  return {
    result: dialog.result.then((value) => (value === "ok" ? change() : null)),
    close: () => dialog.close(),
  };
}
