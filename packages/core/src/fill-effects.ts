/**
 * Excel's Fill Effects dialog, which Format Cells' Fill tab opens: a two-color
 * gradient by shading style and variant. It loads with Format Cells.
 */

import { colorButton } from "./color-palette.js";
import type { DialogHost } from "./dialog-host.js";
import { h } from "./dom.js";
import type { PaintedGradient } from "./types/painted-style.js";
import type { Gradient } from "./types/style.js";

/** Excel's Color 1 and Color 2 when the cell has no gradient: white and Blue, Accent 1. */
const DEFAULT_COLORS = ["#ffffff", "#4472c4"] as const;

type ShadingStyle =
  | "horizontal"
  | "vertical"
  | "diagonalUp"
  | "diagonalDown"
  | "fromCorner"
  | "fromCenter";

/** Excel's Shading styles, in its order. */
const SHADING_STYLES: readonly (readonly [ShadingStyle, string])[] = [
  ["horizontal", "Horizontal"],
  ["vertical", "Vertical"],
  ["diagonalUp", "Diagonal up"],
  ["diagonalDown", "Diagonal down"],
  ["fromCorner", "From corner"],
  ["fromCenter", "From center"],
];

/** A linear style's angles: color 1 first, then color 2 first; and its three-band variants. */
const LINEAR_DEGREES: Readonly<Record<string, readonly [number, number]>> = {
  horizontal: [90, 270],
  vertical: [0, 180],
  diagonalUp: [45, 225],
  diagonalDown: [135, 315],
};

/** From corner's variants: the corner the first color starts from, as `left`, `right`, `top`, `bottom`. */
const CORNERS: readonly (readonly [number, number, number, number])[] = [
  [0, 0, 0, 0],
  [1, 1, 0, 0],
  [0, 0, 1, 1],
  [1, 1, 1, 1],
];

/** The gradient `style`'s `variant` makes from `first` and `second`, as Excel's Fill Effects does. */
function shaded_gradient(
  style: ShadingStyle,
  variant: number,
  first: string,
  second: string,
): PaintedGradient {
  const two = [
    { position: 0, color: first },
    { position: 1, color: second },
  ];
  const degrees = LINEAR_DEGREES[style];
  if (degrees) {
    if (variant < 2) return { degree: degrees[variant] ?? degrees[0], stops: two };
    const [outer, inner] = variant === 2 ? [first, second] : [second, first];
    return {
      degree: degrees[0],
      stops: [
        { position: 0, color: outer },
        { position: 0.5, color: inner },
        { position: 1, color: outer },
      ],
    };
  }
  if (style === "fromCenter") {
    return {
      type: "path",
      left: 0.5,
      right: 0.5,
      top: 0.5,
      bottom: 0.5,
      stops:
        variant === 0
          ? two
          : [
              { position: 0, color: second },
              { position: 1, color: first },
            ],
    };
  }
  const [left, right, top, bottom] = CORNERS[variant] ?? [0, 0, 0, 0];
  return {
    type: "path",
    left,
    right,
    top,
    bottom,
    stops: two,
  };
}

/** The gradient as a cell's fill holds it. */
export function gradientOf(painted: PaintedGradient): Gradient {
  const { type, degree: angle = 0, left = 0, right = 0, top = 0, bottom = 0, stops } = painted;
  const shape = type === "path" ? { from: { left, right, top, bottom } } : { angle };
  return { shape, stops };
}

/** A CSS background that shows `gradient` in a sample; a path gradient as a radial one. */
export function gradientCss(gradient: PaintedGradient): string {
  const stops = gradient.stops
    .map((stop) => `${stop.color} ${Math.round(stop.position * 100)}%`)
    .join(", ");
  if (gradient.type === "path") {
    const x = (((gradient.left ?? 0) + (gradient.right ?? 0)) / 2) * 100;
    const y = (((gradient.top ?? 0) + (gradient.bottom ?? 0)) / 2) * 100;
    return `radial-gradient(farthest-corner at ${x}% ${y}%, ${stops})`;
  }
  // CSS angles start at the top and Excel's at the left, both clockwise.
  return `linear-gradient(${(gradient.degree ?? 0) + 90}deg, ${stops})`;
}

/** Variants a style offers: four, or two for From center. */
function variant_count(style: ShadingStyle): number {
  return style === "fromCenter" ? 2 : 4;
}

/** The style and variant that make `gradient` from its first and last colors, if any does. */
function shading_of(gradient: PaintedGradient | undefined): {
  style: ShadingStyle;
  variant: number;
  first: string;
  second: string;
} {
  const first = gradient?.stops[0]?.color ?? DEFAULT_COLORS[0];
  const last = gradient?.stops.at(-1)?.color ?? DEFAULT_COLORS[1];
  const middle = gradient?.stops.length === 3 ? gradient.stops[1]?.color : undefined;
  const second = middle ?? last;
  for (const [style] of SHADING_STYLES) {
    for (let variant = 0; variant < variant_count(style); variant++) {
      for (const [one, two] of [
        [first, second],
        [second, first],
      ] as const) {
        if (
          JSON.stringify(shaded_gradient(style, variant, one, two)) === JSON.stringify(gradient)
        ) {
          return { style, variant, first: one, second: two };
        }
      }
    }
  }
  return { style: "horizontal", variant: 0, first, second };
}

/**
 * Open Fill Effects over Format Cells, starting from `gradient` when the cell
 * has one. Resolves to the gradient OK makes, or `null` on Cancel or when
 * `opener` (Format Cells' result) settles first, which closes it.
 */
export function fillEffectsDialog(
  grid: DialogHost,
  gradient: PaintedGradient | undefined,
  opener: Promise<unknown>,
): Promise<PaintedGradient | null> {
  const { dialogRadios: dialog_radios } = grid.code;
  const start = shading_of(gradient);
  const body = h("div", "sheetwrite-fill-effects");
  let first = start.first;
  let second = start.second;
  const refresh = (): void => {
    sample.style.background = gradientCss(made());
  };
  // Automatic is each color's default, as the palette always offers a clear entry.
  const color_buttons = DEFAULT_COLORS.map((automatic, index) =>
    colorButton(
      `sheetwrite-fill-effects-${index + 1}`,
      `Color ${index + 1}`,
      "Automatic",
      automatic,
      index === 0 ? first : second,
      (value) => {
        if (index === 0) first = value ?? automatic;
        else second = value ?? automatic;
        refresh();
      },
    ),
  );
  const styles = dialog_radios("sheetwrite-shading", "Shading styles", SHADING_STYLES, start.style);
  const variant_labels = (style: ShadingStyle) =>
    Array.from(
      { length: variant_count(style) },
      (_, index) => [String(index), `Variant ${index + 1}`] as const,
    );
  let variants = dialog_radios(
    "sheetwrite-variant",
    "Variants",
    variant_labels(start.style),
    String(start.variant),
  );
  const variant_slot = h("div", null, variants.group);
  const sample = h("div", {
    class: "sheetwrite-format-cells-fill-sample",
    role: "img",
    "aria-label": "Sample",
  });
  const made = (): PaintedGradient =>
    shaded_gradient(styles.value() as ShadingStyle, Number(variants.value()), first, second);
  styles.group.addEventListener("change", () => {
    variants = dialog_radios(
      "sheetwrite-variant",
      "Variants",
      variant_labels(styles.value() as ShadingStyle),
      "0",
    );
    variants.group.addEventListener("change", refresh);
    variant_slot.replaceChildren(variants.group);
    refresh();
  });
  variants.group.addEventListener("change", refresh);
  // Excel's layout: the colors, then Shading styles beside Variants, then the Sample.
  body.append(
    h("div", "sheetwrite-dialog-columns", ...color_buttons.map((button) => button.element)),
    h("div", "sheetwrite-dialog-columns", styles.group, variant_slot),
    grid.code.dialogField("Sample", sample),
  );
  refresh();

  // The nested dialog closes with Format Cells, not in its place, and gives focus back to it.
  const focused = grid.host.ownerDocument.activeElement;
  const nested: DialogHost = {
    ...grid,
    returnFocus: () => {
      if (focused instanceof HTMLElement) focused.focus();
    },
    adopt: (close) => void opener.finally(close),
  };
  const dialog = grid.code.openDialog(nested, {
    title: "Fill Effects",
    size: "medium",
    body,
    buttons: [
      { label: "OK", value: "ok", default: true },
      { label: "Cancel", value: "cancel" },
    ],
    cancel: "cancel",
  });
  return dialog.result.then((value) => (value === "ok" ? made() : null));
}
