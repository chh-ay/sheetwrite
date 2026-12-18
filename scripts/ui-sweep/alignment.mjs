// The sweep's alignment checks (README.md here, "Alignment"). Runs inside the
// page, so it must stay self-contained.

/**
 * Items laid out in a row share a vertical centre, items stacked in a column
 * share a left edge, and the controls of one group share a height. Each item
 * is measured by what it paints, never by a transparent hit area: a box that
 * draws a fill, a visible border, a mask or an image by its border box, an
 * svg, image or field by its box, anything else by the union of its glyphs,
 * its `::before` and `::after`, and what its children paint; a child
 * collapsed to a pixel (a visually hidden label) paints nothing. A
 * pseudo-element is measured by a stand-in with its computed style, put in
 * its place for the measurement only. Lines are found from the boxes as laid
 * out, and a centred row holds a text by its box.
 */
export function alignment_checks({ scope, slack_px, max_stray_indent_px, max_inline_item_px }) {
  const findings = [];
  const root = scope ? document.querySelector(scope) : document.body;
  if (!root) return findings;
  /** Illustrations: their drawing's edges are their own, not a column's. */
  const ART = '[class*="sw-art"], [class*="__art"]';
  /** Layouts these checks leave alone: the ribbon's stacked groups, drawings, the grid, code and tables. */
  const SKIPPED = `[class*="sheetwrite-ribbon"], ${ART}, svg, canvas, .sheetwrite-scroller, pre, code, table`;
  const GROUPS =
    "[role=group], [role=toolbar], [role=radiogroup], [role=tablist], .sheetwrite-segmented, .sheetwrite-dialog-actions, .sheetwrite-panel-actions";
  /** Controls whose height one group shares: buttons, selects and one-line fields. */
  const SIZED_CONTROLS =
    "button, select, input:not([type=checkbox], [type=radio], [type=range], [type=color]), [role=button], [role=tab], [role=combobox]";
  /** Menu and list rows: they fill their frame on hover and selection, so their frame is their edge. */
  const MENU_ROWS =
    ".sheetwrite-row, [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=option]";

  const describe = (element) => {
    if (!(element instanceof Element)) return element.label;
    const classes = [...element.classList].slice(0, 2).join(".");
    const label =
      element.getAttribute("aria-label") ??
      element.getAttribute("title") ??
      element.textContent?.trim().replace(/\s+/g, " ").slice(0, 40) ??
      "";
    const role = element.getAttribute("role");
    return `${element.tagName.toLowerCase()}${classes ? "." + classes : ""}${role ? `[role=${role}]` : ""} "${label}"`;
  };

  const is_shown = (element, box) =>
    box.width > 1 &&
    box.height > 1 &&
    element.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
    element.closest("[hidden], [aria-hidden='true'], [inert]") === null;

  const transparent = (colour) => /^(transparent|rgba\(0, 0, 0, 0\))$/.test(colour);
  /** The sides on which a box draws a visible border. */
  const bordered_sides = (style) =>
    ["Top", "Right", "Bottom", "Left"].filter(
      (side) =>
        parseFloat(style[`border${side}Width`]) > 0 &&
        style[`border${side}Style`] !== "none" &&
        !transparent(style[`border${side}Color`]),
    );
  const fills = (style) =>
    !transparent(style.backgroundColor) ||
    style.backgroundImage !== "none" ||
    (style.maskImage ?? style.webkitMaskImage ?? "none") !== "none";
  const paints = (style) => fills(style) || bordered_sides(style).length > 0;
  /**
   * A decoration: a box that paints only one side's border, with no fill (a
   * rail beside the current entry, a divider under a row). Inside an item it
   * frames nothing, so it is measured by what it holds; as an item it is a
   * frame, which like-with-like keeps from the text beside it.
   */
  const decorates_only = (style) => !fills(style) && bordered_sides(style).length === 1;
  const is_drawing = (element) =>
    element instanceof SVGSVGElement ||
    element.matches("img, canvas, video, input, select, textarea");

  const union = (first, second) => {
    if (!first) return second;
    if (!second) return first;
    const left_edge = Math.min(first.left, second.left);
    const top_edge = Math.min(first.top, second.top);
    return DOMRectReadOnly.fromRect({
      x: left_edge,
      y: top_edge,
      width: Math.max(first.right, second.right) - left_edge,
      height: Math.max(first.bottom, second.bottom) - top_edge,
    });
  };
  const measured = new Map();
  /** Elements measured by their contents whose glyphs are part of the measure. */
  const holds_text = new Set();
  /**
   * The union of the glyphs and of what the children of `element` paint,
   * with its `::before` and `::after` (a delta's arrow, a status dot). A
   * child collapsed to a pixel (a visually hidden label) paints nothing and
   * is left out.
   */
  const contents_box = (element) => {
    let box = union(null, pseudo_contents(element, "before"));
    for (const node of element.childNodes) {
      if (node.nodeType === Node.TEXT_NODE && node.textContent?.trim()) {
        const range = document.createRange();
        range.selectNodeContents(node);
        const glyphs = range.getBoundingClientRect();
        if (glyphs.width > 0 && glyphs.height > 0) {
          box = union(box, glyphs);
          holds_text.add(element);
        }
      } else if (node instanceof Element) {
        const child_style = getComputedStyle(node);
        if (child_style.display === "none" || child_style.visibility === "hidden") continue;
        const laid_out = node.getBoundingClientRect();
        if (child_style.display !== "contents" && (laid_out.width <= 1 || laid_out.height <= 1))
          continue;
        // A decoration inside an item (the rail of a list's current entry)
        // is not part of the item's edge: what it holds is.
        box = union(
          box,
          decorates_only(child_style) ? contents_box(node) : visible_box(node, child_style),
        );
        if (holds_text.has(node)) holds_text.add(element);
      }
    }
    return union(box, pseudo_contents(element, "after"));
  };
  const visible_box = (element, style) => {
    if (measured.has(element)) return measured.get(element);
    const box =
      is_drawing(element) || paints(style)
        ? element.getBoundingClientRect()
        : contents_box(element);
    measured.set(element, box);
    return box;
  };

  // The stand-in for a pseudo-element hides the pseudo-element while it is measured.
  const PROBE = "data-sweep-alignment-probe";
  const hide_pseudo = document.createElement("style");
  hide_pseudo.textContent = `[${PROBE}="before"]::before, [${PROBE}="after"]::after { display: none !important; }`;
  document.head.append(hide_pseudo);

  /**
   * The box of `container`'s `::before` or `::after` where it lays out in
   * the flow and paints a fill or text, with its computed style; null
   * where it does not.
   */
  const pseudo_box = (container, which) => {
    const style = getComputedStyle(container, `::${which}`);
    if (/^(none|normal)$/.test(style.content) || /^(none|contents)$/.test(style.display))
      return null;
    if (/absolute|fixed/.test(style.position)) return null;
    const quoted = style.content.match(/^"(.*)"$/);
    if (!paints(style) && !quoted?.[1].trim()) return null;
    const stand_in = document.createElement("span");
    for (const property of style)
      stand_in.style.setProperty(property, style.getPropertyValue(property));
    // A counter's number is one digit wide in the badge's own font.
    stand_in.textContent = quoted ? quoted[1] : "0";
    container.setAttribute(PROBE, which);
    if (which === "before") container.prepend(stand_in);
    else container.append(stand_in);
    const box = stand_in.getBoundingClientRect();
    stand_in.remove();
    container.removeAttribute(PROBE);
    return { box, style };
  };
  const pseudo_contents = (container, which) => pseudo_box(container, which)?.box ?? null;
  /** The painted box of `container`'s `::before` or `::after` where it lays out as an item. */
  const pseudo_item = (container, which) => {
    const pseudo = pseudo_box(container, which);
    if (!pseudo || !paints(pseudo.style)) return null;
    const { box, style } = pseudo;
    const element = { label: `${describe(container)}::${which}` };
    return { element, box, layout: box, painted: true, style };
  };

  /**
   * The container's items in its flow, with what each paints. Siblings of
   * one class that paint differently (a selected row's fill) are all
   * measured by their contents, as the ones without paint are.
   */
  const items_of = (container) => {
    const items = [];
    const before = pseudo_item(container, "before");
    if (before) items.push(before);
    for (const child of container.children) {
      const style = getComputedStyle(child);
      if (/absolute|fixed/.test(style.position) || style.display === "none") continue;
      const layout = child.getBoundingClientRect();
      if (!is_shown(child, layout)) continue;
      const box = visible_box(child, style);
      const painted = is_drawing(child) || paints(style);
      if (box) items.push({ element: child, box, layout, painted, style });
    }
    const after = pseudo_item(container, "after");
    if (after) items.push(after);
    const unpainted_classes = new Set(
      items.filter((item) => !item.painted).map((item) => item.element.className),
    );
    for (const item of items) {
      if (!item.painted || !(item.element instanceof Element)) continue;
      if (is_drawing(item.element) || !unpainted_classes.has(item.element.className)) continue;
      const box = contents_box(item.element);
      if (box) Object.assign(item, { box, painted: false });
    }
    return items;
  };

  /**
   * Items grouped into lines: a line's items overlap vertically as laid
   * out. Glyphs reach past a line box shorter than the font, so what they
   * paint can overlap the next line's.
   */
  const lines_of = (items) => {
    const lines = [];
    for (const item of [...items].sort((a, b) => a.layout.top - b.layout.top)) {
      const line = lines.find((members) =>
        members.some(
          (member) =>
            Math.min(member.layout.bottom, item.layout.bottom) -
              Math.max(member.layout.top, item.layout.top) >
            0,
        ),
      );
      if (line) line.push(item);
      else lines.push([item]);
    }
    return lines;
  };

  const spread = (items, measure) => {
    const sorted = [...items].sort((a, b) => measure(a) - measure(b));
    const low = sorted[0];
    const high = sorted[sorted.length - 1];
    return { low, high, gap: measure(high) - measure(low) };
  };
  const centre = (item) => (item.box.top + item.box.bottom) / 2;
  const left = (item) => item.box.left;

  const is_flex_row = (style) =>
    /flex/.test(style.display) && style.flexDirection.startsWith("row");
  /**
   * A row's items, with a wrapper that paints nothing and lays out a row of
   * its own stood for by its lead, the first item of its first line: a
   * step's body by its button.
   */
  const row_items = (container) =>
    items_of(container).map((item) => {
      let lead = item;
      for (let depth = 0; depth < 3; depth++) {
        if (lead.painted || !(lead.element instanceof Element) || !is_flex_row(lead.style)) break;
        const inner = items_of(lead.element);
        if (inner.length === 0) break;
        const [first_line] = lines_of(inner);
        lead = spread(first_line, left).low;
      }
      return lead;
    });

  /** Whether an item sits centred or at the end of its column by design. */
  const placed_off_start = (item, container_box) => {
    const { style } = item;
    if (/center|right|end/.test(style.textAlign) && !item.painted) return true;
    if (/center|end/.test(`${style.alignSelf} ${style.justifySelf}`)) return true;
    if (!(item.element instanceof Element)) return false;
    const box = item.element.getBoundingClientRect();
    const left_gap = box.left - container_box.left;
    const right_gap = container_box.right - box.right;
    return left_gap > slack_px && Math.abs(left_gap - right_gap) <= slack_px;
  };

  const own_text = (element) =>
    [...element.childNodes].some(
      (node) => node.nodeType === Node.TEXT_NODE && node.textContent?.trim(),
    );

  try {
    for (const container of root.querySelectorAll("*")) {
      if (container.closest(SKIPPED)) continue;
      const box = container.getBoundingClientRect();
      if (!is_shown(container, box)) continue;
      const style = getComputedStyle(container);
      const flex = /flex/.test(style.display);
      const grid = /grid/.test(style.display);
      const block = /^(block|flow-root|list-item)$/.test(style.display);
      if (!flex && !grid && !block) continue;
      const track_count = (template) =>
        template
          .trim()
          .split(/\s+/)
          .filter((track) => parseFloat(track) > 0).length;
      const tracks = grid ? track_count(style.gridTemplateColumns) : 0;
      // A grid of several rows centres an item against the rows it spans
      // (a lead beside a name over its detail), which lines can't tell.
      const is_row =
        (flex && style.flexDirection.startsWith("row")) ||
        (grid && tracks > 1 && track_count(style.gridTemplateRows) <= 1);

      // (a) A row: the items of each line share a vertical centre. A row that
      // centres its items holds every item to it; a row that aligns them
      // otherwise holds the small painted ones (badges, icons, controls),
      // never text, whose lines align by their baselines.
      if (is_row) {
        const centred = style.alignItems === "center";
        // A centred row centres its items' boxes; any other row lines up
        // what its wrappers lead with.
        const row = centred ? items_of(container) : row_items(container);
        // The row centres a text's box, and the font's ascent and descent
        // and the leading of mixed sizes put its glyphs up to a few pixels
        // off that box's centre: text is held by its box.
        const held_centre = (item) =>
          !item.painted && holds_text.has(item.element)
            ? (item.layout.top + item.layout.bottom) / 2
            : centre(item);
        for (const line of lines_of(row)) {
          const held = line.filter(
            (item) =>
              item.box.height <= max_inline_item_px &&
              (centred ? /auto|center|normal/.test(item.style.alignSelf) : item.painted),
          );
          if (held.length < 2) continue;
          const { low, high, gap } = spread(held, centred ? held_centre : centre);
          if (gap > slack_px)
            findings.push({
              check: "off-centre-in-row",
              element: `${describe(low.element)} / ${describe(high.element)}`,
              detail: `centres ${gap.toFixed(1)} px apart in ${describe(container)}`,
            });
        }
      }

      // (b) A column: the first item of each line starts at one left edge. A
      // column is a flex column, a one-track grid, a block of block children,
      // or a wrapping row whose items fall onto separate lines.
      // A page's header, main and footer are laid out by the site, not as one column.
      const block_column =
        block &&
        !own_text(container) &&
        // A page's main lays out its sections, and a disclosure its summary
        // after the marker over its body: neither is one column.
        !container.matches("main, [role=main], details") &&
        container.querySelector(":scope > :is(header, main, footer, nav)") === null &&
        [...container.children].every((child) =>
          /^(block|flex|grid|flow-root|table|list-item)$/.test(getComputedStyle(child).display),
        );
      const starts_lines = /^(normal|flex-start|start|left|stretch|space-between)$/.test(
        style.justifyContent,
      );
      const is_column =
        (flex && style.flexDirection.startsWith("column")) ||
        (grid && tracks === 1) ||
        block_column ||
        (flex &&
          style.flexWrap === "wrap" &&
          style.flexDirection.startsWith("row") &&
          starts_lines);
      if (is_column && style.direction !== "rtl") {
        // A table's frame hangs out by its cells' padding, so their text
        // lines up with the prose: tables are left out, as art is. A painted
        // band as wide as its container (a header over its divider, a row of
        // bordered cells) is not in a column with the text beside it.
        const inner_left = box.left + parseFloat(style.borderLeftWidth);
        const inner_right = box.right - parseFloat(style.borderRightWidth);
        const spans = (item) =>
          Math.abs(item.layout.left - inner_left) <= slack_px &&
          Math.abs(item.layout.right - inner_right) <= slack_px;
        // Like with like: frames line up with frames, and text with text. A
        // painted box, a drawing and a menu row are frames; a ghost control
        // is both, its box with the frames and its text with the text; any
        // other unpainted item is text where it holds glyphs. So a divider
        // or rail, which paints, is never held against the text beside it.
        const frames = [];
        const texts = [];
        for (const item of items_of(container)) {
          const element = item.element instanceof Element ? item.element : null;
          if (element?.matches(MENU_ROWS)) frames.push({ ...item, box: item.layout });
          else if (item.painted) frames.push(item);
          else if (element?.matches(SIZED_CONTROLS)) {
            frames.push({ ...item, box: item.layout });
            if (holds_text.has(element)) texts.push(item);
          } else if (element && !holds_text.has(element)) frames.push(item);
          else texts.push(item);
        }
        for (const kind of [frames, texts]) {
          const starts = lines_of(kind)
            .map((line) => spread(line, left).low)
            .filter(
              (item) =>
                !placed_off_start(item, box) &&
                !(
                  item.element instanceof Element &&
                  (item.element.matches(`table, :has(> table), ${ART}`) ||
                    (item.painted && !is_drawing(item.element) && spans(item)))
                ),
            );
          if (starts.length < 2) continue;
          const edge = Math.min(...starts.map(left));
          const first = starts.find((item) => left(item) === edge);
          // A list entry set in by its own margin, or its text by its own
          // padding, is a nested entry (a contents list's subsection).
          const own_inset = (item) =>
            item.element instanceof Element && item.element.matches("ul > li, ol > li")
              ? parseFloat(item.style.marginLeft) +
                (kind === texts ? parseFloat(item.style.paddingLeft) : 0)
              : 0;
          // A list set in under the text before it indents its entries by
          // design, as a list does; a heading set in from its list does not.
          const nested_list = (item) =>
            item.element instanceof Element && item.element.matches("ul, ol");
          for (const item of starts) {
            const indent = left(item) - edge;
            if (
              indent > slack_px &&
              indent <= max_stray_indent_px &&
              !nested_list(item) &&
              own_inset(item) - own_inset(first) < indent - slack_px
            )
              findings.push({
                check: "misaligned-in-column",
                element: `${describe(first.element)} / ${describe(item.element)}`,
                detail: `left edges ${indent.toFixed(1)} px apart in ${describe(container)}`,
              });
          }
        }
      }

      // (c) A control group: its buttons, selects and fields on one line share a height.
      if (container.matches(GROUPS)) {
        const controls = items_of(container).filter(
          (item) => item.element instanceof Element && item.element.matches(SIZED_CONTROLS),
        );
        for (const line of lines_of(controls)) {
          if (line.length < 2) continue;
          const height = (item) => item.element.getBoundingClientRect().height;
          const { low, high, gap } = spread(line, height);
          if (gap > slack_px)
            findings.push({
              check: "unequal-heights-in-group",
              element: `${describe(low.element)} / ${describe(high.element)}`,
              detail: `${height(low).toFixed(1)} vs ${height(high).toFixed(1)} px in ${describe(container)}`,
            });
        }
      }
    }
  } finally {
    hide_pseudo.remove();
  }
  return findings;
}
