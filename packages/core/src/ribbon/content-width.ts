// The ribbon and the toolbar fit their rows from measured widths and skip a
// fit while their own width stays the same. Their items can change width at
// the same width: stylesheets a dev server injects after the first fit, a web
// font that arrives late, a theme with another font. They watch their items
// and fit again when the widths a fit measured have changed.

/**
 * The summed widths of `row`'s children: what a fit measured. When it is the
 * same as after the last fit, a new fit would come out the same, so it is
 * skipped and an open menu stays open.
 */
export function contentWidth(row: HTMLElement): number {
  let width = 0;
  for (const child of row.children) width += child.getBoundingClientRect().width;
  return width;
}
