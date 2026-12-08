// Excel's slicer and timeline styles as the colours Sheetwrite draws them
// with: the slicers themselves and the style gallery's pictures share them.

/** Excel's style families and the accent each numbered style takes. */
const STYLE_PATTERN = /^(?:Time)?SlicerStyle(Light|Dark|Other)([1-6])$/;
/**
 * Light 1 and Dark 1 use the theme accent, as Excel's defaults use Accent 1;
 * 2 to 6 the chart accents.
 */
const STYLE_ACCENTS = [
  "var(--sheetwrite-color-accent)",
  "var(--sheetwrite-chart-1, var(--sheetwrite-chart-default-1))",
  "var(--sheetwrite-chart-2, var(--sheetwrite-chart-default-2))",
  "var(--sheetwrite-chart-3, var(--sheetwrite-chart-default-3))",
  "var(--sheetwrite-chart-4, var(--sheetwrite-chart-default-4))",
  "var(--sheetwrite-chart-5, var(--sheetwrite-chart-default-5))",
] as const;

/**
 * Draw `element` in the slicer or timeline style `name`: its tone (`light`,
 * `dark` or `other`) as `data-tone`, its accent as `--sheetwrite-slicer-accent`.
 * An unknown or custom style draws as Light 1.
 */
export function applySlicerStyle(element: HTMLElement, name: string | undefined): void {
  const match = name === undefined ? null : STYLE_PATTERN.exec(name);
  const tone = match?.[1]?.toLowerCase() ?? "light";
  const index = Number(match?.[2] ?? 1) - 1;
  // Other 1 and 2 are Excel's grey styles.
  const accent =
    tone === "other" ? "var(--sheetwrite-color-text)" : (STYLE_ACCENTS[index] ?? STYLE_ACCENTS[0]);
  element.dataset.tone = tone;
  element.style.setProperty("--sheetwrite-slicer-accent", accent);
}
