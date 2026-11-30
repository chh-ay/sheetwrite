/**
 * Excel's colour picker inside Format Cells: a clear entry (Automatic or No
 * Color), the theme colours with their tints and shades, the standard
 * colours the ribbon's palettes show, and More Colors…. The Fill tab shows it
 * in place; the Font and Border tabs open it from a colour button. It loads
 * with the dialog.
 */

import { fitPopup, popupPosition } from "./menu-surface.js";
import { STANDARD_COLORS, THEME_COLOR_ROWS } from "./ribbon/ribbon-colors.js";

/** Excel's names of the theme colours, column by column. */
const THEME_NAMES = [
  "White, Background 1",
  "Black, Text 1",
  "Light Gray, Background 2",
  "Blue-Gray, Text 2",
  "Blue, Accent 1",
  "Orange, Accent 2",
  "Gray, Accent 3",
  "Gold, Accent 4",
  "Blue, Accent 5",
  "Green, Accent 6",
];

/** The rows under the theme colours, as `THEME_COLOR_ROWS` makes them. */
const VARIANT_NAMES = ["Lighter 80%", "Lighter 60%", "Lighter 40%", "Darker 25%", "Darker 50%"];

/** Excel's names of the standard colours, in `STANDARD_COLORS` order. */
const STANDARD_NAMES = [
  "Dark Red",
  "Red",
  "Orange",
  "Yellow",
  "Light Green",
  "Green",
  "Light Blue",
  "Blue",
  "Dark Blue",
  "Purple",
];

/** Each arrow key's step across and down the screen. */
const ARROWS: Readonly<Record<string, readonly [number, number]>> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
};

/** Below the colour button, flipping above it when the window is short. */
const PALETTE_PLACEMENT = { side: "below", gap: 4 } as const;

/** Each theme swatch's colour and name, row by row. */
const THEME_SWATCHES: ReadonlyArray<readonly [string, string]> = THEME_COLOR_ROWS.flatMap(
  (row, at) =>
    row.map((color, column) => {
      const base = THEME_NAMES[column] ?? color;
      return [color, at === 0 ? base : `${base}, ${VARIANT_NAMES[at - 1]}`] as const;
    }),
);

const STANDARD_SWATCHES: ReadonlyArray<readonly [string, string]> = STANDARD_COLORS.map(
  (color, column) => [color, STANDARD_NAMES[column] ?? color] as const,
);

/** `#rgb` or `#rrggbb` as lowercase `#rrggbb`, the form a colour input takes; black otherwise. */
export function hexColor(color: string | undefined): string {
  if (color === undefined) return "#000000";
  if (/^#[0-9a-f]{6}$/i.test(color)) return color.toLowerCase();
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(color);
  return short
    ? `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}`.toLowerCase()
    : "#000000";
}

/** A colour's name in the palette, such as "Blue, Accent 1", or its hex code. */
export function colorName(color: string): string {
  const hex = hexColor(color);
  return [...THEME_SWATCHES, ...STANDARD_SWATCHES].find(([swatch]) => swatch === hex)?.[1] ?? hex;
}

/**
 * The entry an arrow moves to from `from`, as the palette is laid out (a
 * phone shows each theme colour's shades across one row): the nearest one
 * the arrow points at, in the nearest row or column; across, only in the
 * same row. `undefined` at the palette's edge.
 */
function neighbour<Entry extends Element>(
  entries: readonly Entry[],
  from: Entry,
  [dx, dy]: readonly [number, number],
): Entry | undefined {
  const start = from.getBoundingClientRect();
  let best: Entry | undefined;
  let best_along = Infinity;
  let best_off = Infinity;
  for (const entry of entries) {
    const box = entry.getBoundingClientRect();
    const along = dx * (box.left - start.left) + dy * (box.top - start.top);
    const off = dx === 0 ? Math.abs(box.left - start.left) : Math.abs(box.top - start.top);
    if (along < 1 || (dx !== 0 && off >= start.height / 2)) continue;
    if (along < best_along - 0.5 || (along <= best_along + 0.5 && off < best_off)) {
      best = entry;
      best_along = along;
      best_off = off;
    }
  }
  return best;
}

/** What {@link colorPalette} returns. */
export interface ColorPalette {
  readonly element: HTMLElement;
  /** The chosen colour as `#rrggbb`, or `null` for the clear entry. */
  value(): string | null;
}

/**
 * A palette labelled `label` whose first entry, `clear`, stands for no colour
 * of its own. Its entries are one radio group: Tab reaches the chosen one,
 * the arrow keys move and choose, as in Excel's grid of swatches. `onChange`
 * receives each choice, with `done` when the user picked it by a press,
 * Enter or Space, or closed the More Colors picker.
 */
export function colorPalette(
  label: string,
  clear: string,
  value: string | null,
  onChange: (value: string | null, done: boolean) => void,
): ColorPalette {
  let current = value === null ? null : hexColor(value);
  const element = document.createElement("div");
  element.className = "sheetwrite-color-palette";
  element.setAttribute("role", "radiogroup");
  element.setAttribute("aria-label", label);

  const entry = (color: string | null, name: string): HTMLButtonElement => {
    const button = document.createElement("button");
    button.type = "button";
    button.setAttribute("role", "radio");
    button.dataset.color = color ?? "";
    if (color === null) {
      button.className = "sheetwrite-button";
      button.textContent = name;
    } else {
      button.className = "sheetwrite-swatch";
      button.style.setProperty("--sheetwrite-swatch", color);
      button.title = name;
      button.setAttribute("aria-label", name);
    }
    return button;
  };
  const entries = [entry(null, clear)];
  element.append(entries[0]!);
  for (const [heading, swatches] of [
    ["Theme Colors", THEME_SWATCHES],
    ["Standard Colors", STANDARD_SWATCHES],
  ] as const) {
    const title = document.createElement("span");
    title.className = "sheetwrite-dialog-label";
    title.textContent = heading;
    const grid = document.createElement("div");
    grid.className = "sheetwrite-color-palette-grid";
    // A theme colour's shades sit under it; a phone turns them into its row.
    if (swatches === THEME_SWATCHES) grid.dataset.shades = "";
    for (const [color, name] of swatches) {
      const button = entry(color, name);
      entries.push(button);
      grid.append(button);
    }
    element.append(title, grid);
  }

  const more = document.createElement("label");
  more.className = "sheetwrite-button";
  const more_input = document.createElement("input");
  more_input.type = "color";
  more_input.value = current ?? "#000000";
  more_input.setAttribute("aria-label", "More colors");
  more.append("More Colors…", more_input);
  element.append(more);

  /** Mark `color` chosen; the chosen entry, or the clear one, is the group's tab stop. */
  const show = (): void => {
    const chosen = entries.find((button) => (button.dataset.color || null) === current);
    for (const button of entries) {
      button.setAttribute("aria-checked", String(button === chosen));
      button.tabIndex = button === (chosen ?? entries[0]) ? 0 : -1;
    }
    if (current !== null) more_input.value = current;
  };
  const choose = (color: string | null, done: boolean): void => {
    current = color;
    show();
    onChange(current, done);
  };
  show();

  element.addEventListener("click", (event) => {
    const button =
      event.target instanceof Element
        ? event.target.closest<HTMLButtonElement>("button[data-color]")
        : null;
    if (button) choose(button.dataset.color || null, true);
  });
  element.addEventListener("keydown", (event) => {
    const from = entries.find((button) => button === event.target);
    if (from === undefined) return;
    const arrow = ARROWS[event.key];
    let next: HTMLButtonElement | undefined;
    if (arrow) next = neighbour(entries, from, arrow) ?? from;
    else if (event.key === "Home") next = entries[0];
    else if (event.key === "End") next = entries.at(-1);
    if (next === undefined) return;
    event.preventDefault();
    next.focus();
    choose(next.dataset.color || null, false);
  });
  more_input.addEventListener("input", () => choose(more_input.value, false));
  more_input.addEventListener("change", () => choose(more_input.value, true));
  return { element, value: () => current };
}

/** What {@link colorButton} returns. */
export interface ColorButton {
  /** The labelled field: the button, and the palette it opens. */
  readonly element: HTMLElement;
  value(): string | null;
}

/**
 * A field labelled `label` whose button shows a colour and opens a
 * {@link colorPalette} below it, as Excel's Color boxes do. The clear entry
 * shows as `clear`, its swatch painted `clearSwatch` (a CSS colour).
 * `onChange` receives each choice. Escape or a press outside closes the
 * palette and puts focus back on the button.
 */
export function colorButton(
  id: string,
  label: string,
  clear: string,
  clearSwatch: string,
  value: string | null,
  onChange: (value: string | null) => void,
): ColorButton {
  const element = document.createElement("div");
  element.className = "sheetwrite-dialog-field";
  const title = document.createElement("span");
  title.id = `${id}-label`;
  title.className = "sheetwrite-dialog-label";
  title.textContent = label;

  const button = document.createElement("button");
  button.type = "button";
  button.id = id;
  button.className = "sheetwrite-button sheetwrite-color-button";
  button.setAttribute("aria-labelledby", `${title.id} ${id}`);
  button.setAttribute("aria-controls", `${id}-palette`);
  button.setAttribute("aria-expanded", "false");
  const chip = document.createElement("span");
  chip.className = "sheetwrite-swatch";
  chip.setAttribute("aria-hidden", "true");
  const name = document.createElement("span");
  name.className = "sheetwrite-label";
  const chevron = document.createElement("span");
  chevron.className = "sheetwrite-chevron";
  chevron.setAttribute("aria-hidden", "true");
  button.append(chip, name, chevron);

  const popover = document.createElement("div");
  popover.id = `${id}-palette`;
  popover.className = "sheetwrite-popover sheetwrite-color-popover";
  popover.setAttribute("popover", "auto");
  popover.hidden = true;

  const show = (color: string | null): void => {
    chip.style.setProperty("--sheetwrite-swatch", color ?? clearSwatch);
    name.textContent = color === null ? clear : colorName(color);
  };
  const close = (): void => {
    if (typeof popover.hidePopover === "function") {
      try {
        popover.hidePopover();
      } catch {
        // `hidePopover` throws when the palette is not open as a popover: nothing to hide.
      }
    }
    popover.hidden = true;
    button.setAttribute("aria-expanded", "false");
  };
  const palette = colorPalette(label, clear, value, (color, done) => {
    show(color);
    onChange(color);
    if (done) {
      close();
      button.focus();
    }
  });
  popover.append(palette.element);
  show(palette.value());

  // A press on the button while the palette is open closes it first, as a
  // press outside; the click that follows must not open it again.
  let open_at_press = false;
  button.addEventListener("pointerdown", () => {
    open_at_press = !popover.hidden;
  });
  button.addEventListener("click", () => {
    const was_open = !popover.hidden || open_at_press;
    open_at_press = false;
    if (was_open) {
      close();
      return;
    }
    popover.hidden = false;
    if (typeof popover.showPopover === "function") {
      popover.showPopover();
      // Too tall for either side of the button (a phone's turned palette),
      // it is as tall as the roomier side and scrolls.
      popover.style.maxHeight = "";
      const anchor = button.getBoundingClientRect();
      const { left, top } = popupPosition(
        anchor,
        fitPopup(popover, anchor, PALETTE_PLACEMENT),
        PALETTE_PLACEMENT,
      );
      popover.style.left = `${left}px`;
      popover.style.top = `${top}px`;
    }
    button.setAttribute("aria-expanded", "true");
    popover.querySelector<HTMLElement>("[role=radio][tabindex='0']")?.focus();
  });
  // A press outside or the browser's own Escape closed it: keep the state in step.
  popover.addEventListener("toggle", (event) => {
    if ((event as ToggleEvent).newState !== "closed" || popover.hidden) return;
    const had_focus = popover.contains(document.activeElement);
    close();
    if (had_focus) button.focus();
  });
  // Escape closes the palette, not the dialog around it.
  popover.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    close();
    button.focus();
  });

  element.append(title, button, popover);
  return { element, value: palette.value };
}
