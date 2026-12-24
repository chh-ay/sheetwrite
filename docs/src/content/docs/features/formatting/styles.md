---
title: Styles and themes
description: Style the canvas with a theme, CSS custom properties, cell styles, and borders.
order: 10
icon: palette
---

Sheetwrite paints cells on a canvas, so it has two style layers: the **`Theme`** (colors, fonts, and geometry for the renderer) and **`Style`** (formatting for one cell, column or range, with Excel's properties and names). A small stylesheet styles the grid's element and declares CSS custom properties.

```ts prelude="theming" partial="requires the initialized grid from Full setup" title="Theme and cell style"
grid.setTheme({ headerBg: "#e8eef7", headerFg: "#1f3a5f" });
grid.applyTransaction({
  patches: [{
    op: "set",
    addr: { sheet: "sheet1", row: 0, col: 0 },
    value: { kind: "literal", value: "Total" },
    style: {
      font: { bold: true },
      fill: { solid: "#eef1f5" },
      borders: { bottom: { style: "medium", color: "#111111" } },
    },
  }],
});
```

<div class="sw-grid-result">

| <strong>Total</strong> | |
| --- | ---: |
| | |
| | |
| | |
| | |

<figcaption>Result: A1 is bold, with a light <code>#eef1f5</code> fill and a medium <code>#111111</code> bottom border. The grid headers use <code>#e8eef7</code> and <code>#1f3a5f</code>; Item is bold, and Qty cells are right-aligned.</figcaption>

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Theme and cell style"
import { createGrid, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [
    {
      id: "sheet1",
      name: "Sheet1",
      rowCount: 5,
      columns: [
        { key: "item", header: "Item", width: 160, headerStyle: { font: { bold: true } } },
        { key: "qty", header: "Qty", width: 100, cellStyle: { alignment: { horizontal: "right" } } },
      ],
    },
  ],
};

const grid = await createGrid(host, {
  workbook,
  theme: { headerBg: "#e8eef7", headerFg: "#1f3a5f" },
});

grid.applyTransaction({
  patches: [
    {
      op: "set",
      addr: { sheet: "sheet1", row: 0, col: 0 },
      value: { kind: "literal", value: "Total" },
      style: {
        font: { bold: true },
        fill: { solid: "#eef1f5" },
        borders: { bottom: { style: "medium", color: "#111111" } },
      },
    },
  ],
});
```

The header row paints with the theme's `headerBg` and `headerFg`, and the "Item" header is bold. Cell A1 shows a bold "Total" on a light fill with a thick bottom border. The "Qty" column is right-aligned.

</details>

## Theme

The `Theme` controls the canvas paint. Pass a `Partial<Theme>` as the `theme` option, or call `grid.setTheme(partial)` at runtime. Sheetwrite merges either one over the defaults.

```ts prelude="theming" partial="requires surrounding host state" title="Theme fields"
interface Theme {
  font: string;
  bg: string;
  fg: string;
  gridLine: string;
  headerBg: string;
  headerFg: string;
  accent: string;            // primary buttons, checked boxes, pressed toggles, focus rings
  selection: string;
  selectionBorder: string;
  fillHandle?: string;       // the fill handle; selectionBorder when unset
  rowHeight: number;
  headerHeight: number;
  rowHeaderWidth: number; // 0 hides the left row-number gutter
  searchMatch: string;       // fill behind a search match
  searchActiveMatch: string; // fill/outline for the active (current) match
  highlight: string;         // fill for cells highlighted via Grid.highlightCells
}
```

`DEFAULT_THEME` (exported from `@sheetwrite/core`):

| Field | Default |
| --- | --- |
| `font` | `"13px system-ui, -apple-system, Segoe UI, Roboto, sans-serif"` |
| `bg` | `"#ffffff"` |
| `fg` | `"#111111"` |
| `gridLine` | `"#eeeeee"` |
| `headerBg` | `"#f4ede1"` |
| `headerFg` | `"#6b4a1f"` |
| `accent` | `"#00744f"` (the stylesheet's dark variant: `"#3edc9b"`) |
| `selection` | `"#2563eb22"` |
| `selectionBorder` | `"#2563eb"` |
| `fillHandle` | none: the handle takes `selectionBorder` |
| `rowHeight` | `28` |
| `headerHeight` | `32` |
| `rowHeaderWidth` | `48` |
| `searchMatch` | `"#ffd54f80"` |
| `searchActiveMatch` | `"#f59e0b"` |
| `highlight` | `"#a7f3d080"` |

The shipped `styles.css` declares different values for the search and highlight CSS custom properties (`#fff47580`, `#fbbc04`, `#e8f0fe99`). On a page that imports the stylesheet, those values win over `DEFAULT_THEME`, because of the [resolution order](#resolution-order).

Override the search-match colors at runtime with `setTheme`:

```ts prelude="theming" partial="requires surrounding host state" title="Search-match colors"
grid.setTheme({ searchMatch: "#fff47580", searchActiveMatch: "#fbbc04" });
```

### Resolution order

Sheetwrite computes the effective theme once at construction, and again on `setTheme`. Each source overrides the one before it:

1. `DEFAULT_THEME`
2. The `--sheetwrite-*` CSS custom properties, read by `resolveThemeFromCss`
3. `opts.theme` and `setTheme`

`resolveThemeFromCss(host)` reads the CSS custom properties of the grid's element into a partial theme. `opts.theme` wins last.

| Method | Semantics |
| --- | --- |
| `grid.setTheme(partial)` | **Change part of the theme.** Merges into the current base theme and repaints. Use it for incremental changes. |
| `grid.replaceTheme(partial \| undefined)` | **Option-level replacement.** Runs the construction-time resolution again with the new value. `undefined` restores the CSS-variable and default resolution. The framework adapters call it for their `theme` prop, so **the prop is authoritative**: when you remove the prop (or drop a field), the defaults come back; no stale merged values stay. |
| `grid.getEffectiveTheme()` | Returns the effective (post-zoom) theme that paints now. |
| `grid.getTheme()` | Returns a copy of the base theme, before zoom scaling. |

After `setTheme` or `replaceTheme` changes the base theme, the Grid emits `theme-change` with a copy of the new theme. Use it to keep your own controls in step with the canvas. The built-in toolbar uses it: its text and fill color swatches show the theme's `fg` and `bg` until the user picks a color.

```ts prelude="theming" partial="requires surrounding host state" title="Follow theme changes"
const swatch = document.querySelector<HTMLElement>("#fill-swatch")!;
swatch.style.background = grid.getTheme().bg;
grid.on("theme-change", ({ theme }) => {
  swatch.style.background = theme.bg;
});
```

Tailwind works the same way. Set `--sheetwrite-*` custom properties on the grid's element with arbitrary-property utilities (for example `class="[--sheetwrite-bg:#0b0b0c] [--sheetwrite-fg:#e7e7e7]"`) or with a `@layer` rule. Construction and `replaceTheme(undefined)` both read them from the computed style.

```ts prelude="theming" partial="requires surrounding host state" title="Dark theme"
const DARK: Partial<Theme> = {
  bg: "#0b0b0c",
  fg: "#e7e7e7",
  gridLine: "#26262a",
  headerBg: "#1a160f",
  headerFg: "#e8c98a",
  accent: "#3edc9b",
  selection: "#e8c98a22",
  selectionBorder: "#e8c98a",
};

grid.setTheme(DARK);
```

### The workbook default font

`font` is the font of cells without a font name or size of their own only in a workbook without a default font. A workbook imported from XLSX keeps the font of Excel's Normal cell style as `workbook.defaultFont` (see [XLSX import](/docs/import-export/xlsx-import/#default-font)), and the grid draws those cells, the row and column headers, the cell editor and column auto-fit in it, as Excel does. `getEffectiveTheme().font` is that font; `getTheme().font` stays yours, and the toolbar and panels keep it.

The workbook font comes first, then families with close metrics for a browser that lacks it, then the families of the theme `font`. The theme font's size, weight and style don't apply to it.

| Workbook font | Fallbacks before the theme's families |
| --- | --- |
| Aptos Narrow | Aptos, Calibri, Carlito |
| Calibri | Carlito (metric-compatible) |
| Arial | Liberation Sans, Arimo (both metric-compatible), Helvetica |
| 等线 or DengXian | The other name, PingFang SC, Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC |
| 宋体 or SimSun | The other name, Songti SC, STSong, Noto Serif CJK SC, Source Han Serif SC |

There is no option to draw a workbook that has a default font in the theme font instead: the font is part of the document, and XLSX export writes it back. An app that wants its own font for an imported workbook can delete `defaultFont` from the snapshot before it creates the grid; that workbook then exports in Calibri 11, like one created in Sheetwrite.

## CSS custom properties and the stylesheet

Import the stylesheet once. It styles the grid's element (the grid adds the `.sheetwrite` class to it) and declares the `--sheetwrite-*` defaults. It also ships a dark variant under `[data-theme="dark"]` or a `.dark` ancestor class (the Tailwind convention).

```ts prelude="theming" partial="requires surrounding host state" title="Import the stylesheet"
import "@sheetwrite/core/styles.css";
```

### Stylesheet parts

`styles.css` holds every part of the stylesheet in one file. To ship less CSS, import only the parts your grid uses from `@sheetwrite/core/styles/`. Import `grid.css` first and the other parts in the order of this table, the order `styles.css` uses. The framework adapters have the same parts: `@sheetwrite/react/styles/grid.css`, `@sheetwrite/vue/styles/grid.css` and `@sheetwrite/svelte/styles/grid.css`.

| Part | What it styles | Needed when |
| --- | --- | --- |
| `grid.css` | The grid host, the cell editor, data validation lists, notes, action messages, every dialog (Format Cells, Data Validation, Paste Special, Insert and Delete, the merge warning and the alerts), and the theme variables. It imports `tokens.css`, which holds the theme variables and the chart series colors, and `primitives.css` (below) | Always |
| `formula-help.css` | The function list, argument guide and colored references while a formula is edited | Always, unless users never type formulas |
| `find.css` | The find and replace bar | `find` is not `false` |
| `ribbon.css` | The ribbon, the toolbar, and their menus and forms | `toolbar` or `ribbon` is set, or you call `createToolbar` or `createRibbon` |
| `panels.css` | Side panels: chart, pivot field list, names, sort, queries, links, version history, Explain Formula, and the Keyboard shortcuts dialog | A command or `grid.openPanel` opens a panel |
| `context-menu.css` | The right-click menu | `contextMenu` is not `false` |
| `tabs.css` | The sheet tab bar | `tabs` is not `false`, or `createSpreadsheetShell` shows sheet tabs |
| `charts.css` | Charts over the cells | The grid shows charts from `@sheetwrite/charts`, also on a dashboard |
| `icons.css` | Command icons | The ribbon, the toolbar, the context menu, the sheet tab menu, the chart panel or an AutoFilter's header buttons show built-in icons |
| `dashboard.css` | The dashboard view | The workbook has a dashboard |
| `pivot-dialogs.css` | The previews of Recommended PivotTables | Users insert pivot tables from the ribbon |

The find bar, the context menu, formula help and the sheet tabs are on by default. This is the default grid, with no toolbar or ribbon:

```ts prelude="theming" partial="requires surrounding host state" title="Import the parts of a default grid"
import "@sheetwrite/core/styles/grid.css";
import "@sheetwrite/core/styles/formula-help.css";
import "@sheetwrite/core/styles/find.css";
import "@sheetwrite/core/styles/context-menu.css";
import "@sheetwrite/core/styles/tabs.css";
import "@sheetwrite/core/styles/icons.css";
```

A grid with `find`, `contextMenu` and `tabs` set to `false` whose users do not type formulas needs only `grid.css`. With the `tokens.css` and `primitives.css` it imports, that is about 42 KB minified, or 7 KB gzipped.

In a development build (one where your bundler sets `process.env.NODE_ENV` to `"development"`), a widget whose part is missing logs one console warning that names the part to import.

`icons.css` loads the icon sheet, `icons.svg`, from beside it, so only pages that show icons download it and the browser caches it. Vite, webpack and Next.js copy it into the build. With esbuild, give `.svg` files a loader, for example `loader: { ".svg": "file" }`. Without one, the build fails with `No loader is configured for ".svg" files: icons.svg`. The sheet is a file, not a `data:` URL, so a Content Security Policy that allows images from your own origin allows it. To replace every glyph, set `--sheetwrite-icon-sheet` to `url()` of your own sheet, drawn on the layout in `@sheetwrite/core/icons.json`.

`resolveThemeFromCss` maps these custom properties onto `Theme` fields:

| CSS custom property | Theme field |
| --- | --- |
| `--sheetwrite-bg` | `bg` |
| `--sheetwrite-fg` | `fg` |
| `--sheetwrite-grid-line` | `gridLine` |
| `--sheetwrite-automatic-border` | `automaticBorder`: a border with no color of its own, Excel's Automatic (black, light in the dark theme) |
| `--sheetwrite-header-bg` | `headerBg` |
| `--sheetwrite-header-fg` | `headerFg` |
| `--sheetwrite-accent` | `accent` |
| `--sheetwrite-selection` | `selection` |
| `--sheetwrite-selection-border` | `selectionBorder` |
| `--sheetwrite-fill-handle` | `fillHandle` |
| `--sheetwrite-row-height` | `rowHeight` (parsed as a number) |
| `--sheetwrite-search-match` | `searchMatch` |
| `--sheetwrite-search-active` | `searchActiveMatch` |
| `--sheetwrite-highlight` | `highlight` |
| `--sheetwrite-font` | `font` (a `/ line-height` segment is removed for the canvas) |

`headerHeight` and `rowHeaderWidth` have no CSS variable. Set them with the `theme` option. An explicit `--sheetwrite-*` value on the `.sheetwrite` element itself wins over both dark selectors (the same element wins over an ancestor).

`--sheetwrite-skeleton` is not a theme field. The stylesheet derives it as the foreground at 12 % over the background, and the canvas paints its [loading placeholder](/docs/frameworks/lifecycle/#cells-that-have-not-loaded) in the same mix, from the theme's colors. Use it for host skeletons shown before the grid mounts.

### Shadow DOM

The page's stylesheets do not reach into a shadow root, so a grid mounted in one needs the stylesheet adopted by that root. `styles.css` is a single file with no `@import`, so the browser loads it as a CSS module script: the import gives a `CSSStyleSheet` for the root's `adoptedStyleSheets`. Every root that adopts it shares the one sheet, so ten grids parse the CSS once. This web component mounts a grid in its own shadow root:

```ts prelude="theming" partial="defines a custom element for a page to use" title="Mount a grid in a shadow root"
import { createGrid } from "@sheetwrite/core";
import sheetwrite from "@sheetwrite/core/styles.css" with { type: "css" };

class SalesGrid extends HTMLElement {
  #removed: AbortController | undefined;

  connectedCallback(): void {
    const root = this.shadowRoot ?? this.attachShadow({ mode: "open" });
    root.adoptedStyleSheets = [sheetwrite];
    const host = document.createElement("div");
    host.style.height = "100%";
    root.replaceChildren(host);

    const { signal } = (this.#removed = new AbortController());
    const started = createGrid(host, {
      signal, // gives up a start that is still running
      workbook: {
        activeSheet: "sales",
        sheets: [
          {
            id: "sales",
            name: "Sales",
            rowCount: 3,
            columns: [
              { key: "product", header: "Product", width: 180 },
              { key: "amount", header: "Amount", width: 100 },
            ],
          },
        ],
      },
      data: {
        rowCount: 3,
        columns: { product: ["Notebook", "Pen", "Folder"], amount: [12, 4, 9] },
      },
    });
    started.then(
      (grid) => {
        if (signal.aborted) grid.destroy();
        else signal.addEventListener("abort", () => grid.destroy());
      },
      (error: unknown) => {
        if (!signal.aborted) throw error;
      },
    );
  }

  disconnectedCallback(): void {
    this.#removed?.abort();
  }
}

customElements.define("sales-grid", SalesGrid);
```

The menus, lists and dialogs the grid opens stay in the same shadow tree, so the one sheet styles them too, and the icon sheet loads from beside the stylesheet as it does on a page. Selectors do not cross the shadow boundary, so for the dark variant put `data-theme="dark"` or the `dark` class on an element inside the shadow root, around the grid's host, not on the page's `<html>`.

Chromium and Firefox load CSS module scripts natively; Safari's WebKit rejects `type: "css"`, and bundlers each handle the attribute their own way. Where it is not supported, add `<link rel="stylesheet" href="…/styles.css">` inside the shadow root instead, with the URL your bundler gives the file (`@sheetwrite/core/styles.css?url` in Vite); a constructed sheet filled with `replaceSync` would resolve the icon sheet against the page, not the stylesheet.

TypeScript does not type CSS module scripts on its own. Declare them once in your project, in a `.d.ts` file with no imports or exports; Sheetwrite does not ship this declaration, so it cannot clash with your bundler's. TypeScript 7.1 matches the import attribute, so an import that leaves out `with { type: "css" }` is an error:

```ts partial="an ambient declaration file" prelude="theming" title="css-modules.d.ts"
declare module "*" with { type: "css" } {
  const sheet: CSSStyleSheet;
  export default sheet;
}
```

Before TypeScript 7.1, declare `module "*.css"` with the same body.

### Widget and context-menu styling

The built-in widgets (toolbar, find bar, menus, panels and the dashboard) read widget variables. The grid sets the theme ones on its element from the resolved theme; when unset, the others derive in the stylesheet from those, so the widgets follow the light and dark themes:

| CSS custom property | Widget use | Default |
| --- | --- | --- |
| `--sheetwrite-widget-font` | Widget text | theme `font` |
| `--sheetwrite-widget-bg` | Widget and dashboard card background | theme `bg` |
| `--sheetwrite-widget-fg` | Widget text color | theme `fg` |
| `--sheetwrite-widget-border` | Borders and separators in the toolbar, find bar and menus | theme `gridLine` |
| `--sheetwrite-widget-accent` | Accents: primary buttons, checked boxes, pressed toggles, focus rings, the active ribbon tab | theme `accent` |
| `--sheetwrite-widget-on-accent` | Text and marks on the accent: primary buttons, checked boxes | theme `bg` or `fg`, whichever contrasts more with `accent` |
| `--sheetwrite-widget-selection` | Selected rows and values | theme `selection` |
| `--sheetwrite-toolbar-bg` | Toolbar and ribbon tab row background: their `--sheetwrite-surface` input | theme `headerBg` |
| `--sheetwrite-toolbar-fg` | Toolbar and ribbon tab row text: their `--sheetwrite-ink` input | theme `headerFg` |
| `--sheetwrite-menu-hover` | Context-menu item hover background | theme `gridLine` |
| `--sheetwrite-tab-bg`, `--sheetwrite-tab-fg`, `--sheetwrite-tab-border`, `--sheetwrite-tab-active-fg` | The sheet tab bar's surface, ink, line and accent inputs. Its text is the widget font one step up the type scale (`--sheetwrite-text-subtitle`) | theme `bg`, `headerFg`, `gridLine` and `selectionBorder` |
| `--sheetwrite-widget-muted` | Secondary text | `--sheetwrite-widget-fg` mixed 62% with `--sheetwrite-widget-bg` |
| `--sheetwrite-widget-muted-bg` | Dashboard background under its cards | `--sheetwrite-widget-fg` mixed 4% with `--sheetwrite-widget-bg` |
| `--sheetwrite-widget-error` | Error text and outlines | red mixed 80% with `--sheetwrite-widget-fg` |
| `--sheetwrite-menu-shadow` | Menu and popup shadow | a soft dark shadow |
| `--sheetwrite-menu-disabled-opacity` | Fades disabled context-menu rows, which already take the disabled text colour | `1` |

The bundled menu uses these public classes:

| Class | Element |
| --- | --- |
| `.sheetwrite-context-menu` | Container |
| `.sheetwrite-context-menu-item` | Row |
| `.sheetwrite-context-menu-item-disabled` | Disabled state |
| `.sheetwrite-context-menu-shortcut` | Shortcut hint |
| `.sheetwrite-context-menu-sep` | Separator |

The values on the grid's element are inline, so set an override on the widget element inside it, where it wins without `!important`. Do not replace positioning, visibility, or disabled behavior:

```css partial="host-scoped visual override" title="Context menu theme hooks"
.sheetwrite .sheetwrite-context-menu {
  --sheetwrite-widget-border: #334155;
  --sheetwrite-menu-hover: #1e293b;
  --sheetwrite-menu-disabled-opacity: 0.5;
}

.sheetwrite .sheetwrite-context-menu-item {
  font-weight: 500;
}
```

The recommended runtime-theming pattern changes both layers together. Toggle `data-theme` on a wrapper so the toolbar, menus and other CSS-styled parts change, and call `setTheme` so the canvas repaints.

```ts prelude="theming" partial="requires surrounding host state" title="Toggle dark mode"
darkBtn.addEventListener("click", () => {
  grid.setTheme(DARK);
  stage.setAttribute("data-theme", "dark");
});
```

### Theming and CSS tokens

Every size and color in the stylesheet comes from a few inputs in `@sheetwrite/core/styles/tokens.css`. The rest is derived from them in two tiers: the scales (space, size, radius, type, elevation and motion) and the color roles with their states (hover, pressed, selected, on and disabled). A change to one input reaches every control, menu, panel and dialog. Set an input in your own CSS on any ancestor of the grid, on the grid host, or on one widget:

| Input | Default | Controls |
| --- | --- | --- |
| `--sheetwrite-unit` | 4 px at a 13 px font (`4/13` of the font size) | The step every space, row, check box and corner is made of: spaces are 4, 8, 12, 16, 24 and 32 px at the default (`--sheetwrite-space-xs` to `-2xl`; by role, `--sheetwrite-space-inside` 4, `-related` 12, `-inset` 16 and `-group` 24), a menu or list row 28 px. The ribbon, the toolbar and the sheet tab bar take each space one step smaller. Controls take the targets below, and grow past them when a line and two 4 px spaces (at the default) need more |
| `--sheetwrite-font-size` | the inherited size (the theme's `font`) | The body text. Captions, labels, subtitles and titles are 11, 12, 14 and 16 px at a 13 px body |
| `data-density` | `standard` | An attribute on a widget or a `.sheetwrite-scope`: `compact` sets 24 px controls and rows (the ribbon, the toolbar and dense lists use it), `touch` the 44 px touch targets a touch screen gets on its own |
| `--sheetwrite-radius-scale` | `1` | Multiplies every corner: `0` square, `1.5` softer |
| `--sheetwrite-radius-mark`, `--sheetwrite-radius-control`, `--sheetwrite-radius-frame`, `--sheetwrite-radius-overlay` | 2, 4, 6 and 8 px | One corner role: marks are checks, chips and rows inside a framed list; controls are buttons, fields and menu rows; frames are lists, cards and group boxes; overlays are dialogs, menus, popovers and tooltips |
| `--sheetwrite-target-fine` | `32px` | A control's height with a mouse |
| `--sheetwrite-target-dense` | `24px` | A compact control's height, and the smallest chip |
| `--sheetwrite-target-coarse` | `44px` | The target on a touch screen, also for a name box or formula bar you place yourself. A dialog's buttons, a phone's color swatches and a slicer's values paint a box 8 px smaller inside it |
| `--sheetwrite-surface` | the theme's `bg` | Background of controls, menus and panels |
| `--sheetwrite-ink` | the theme's `fg` | Text, and the base of borders, hover and secondary text |
| `--sheetwrite-accent` | the theme's `accent` (Sheetwrite green) | Checked, primary, on and focus color. It is the `accent` field of `Theme`: set `--sheetwrite-accent` on the grid's element, as you set `--sheetwrite-bg`, or pass `accent` to `setTheme`. To change it inside one widget, set `--sheetwrite-widget-accent` there |
| `--sheetwrite-line` | the theme's `gridLine` | Dividers and surface borders |
| `--sheetwrite-danger`, `--sheetwrite-warning`, `--sheetwrite-success` | red, amber, green | Errors, warnings and confirmations |

Hover, pressed, selected, secondary text and control borders are the ink mixed over the surface, so they follow a new surface or ink in both themes; the dark theme mixes them stronger, so a state still shows on a near-black surface. The widget variables in the previous section still win where you set them. The canvas paints with the same `Theme` colors, so cells and controls stay in step when you change the theme.

This makes every control roomier and squarer, and gives the toolbar and menus a blue accent on a warm surface:

```css partial="host-scoped visual override" title="Change the density and the base colors"
.my-app .sheetwrite {
  --sheetwrite-unit: 5px;
  --sheetwrite-radius-scale: 0.5;
  --sheetwrite-surface: #fffaf3;
  --sheetwrite-accent: #1f6fd1;
}
```

An input set on one widget applies inside it only. You set inputs; the derived tokens (`--sheetwrite-space-*`, `--sheetwrite-size-*`, `--sheetwrite-text-*`, `--sheetwrite-color-*`, `--sheetwrite-elevation-*` and the rest of `tokens.css`) are recomputed on every control, so setting one directly is overwritten.

One component can be restyled without the others through its hooks. Each is an input the component reads before the color role or scale step it uses by default, so it costs nothing until you set it:

| Hook | Default |
| --- | --- |
| `--sheetwrite-button-height`, `--sheetwrite-button-padding-x`, `--sheetwrite-button-radius` | the control size, the side padding, the control corner |
| `--sheetwrite-button-bg`, `-bg-hover`, `-bg-pressed`, `-border`, `-border-hover`, `-fg` | the surface, the hover and pressed fills, the default and hover borders, the text |
| `--sheetwrite-button-primary-bg`, `-bg-hover`, `-bg-pressed`, `-fg` | the accent and its hover and pressed shades, the on-accent text |
| `--sheetwrite-input-height`, `--sheetwrite-input-radius`, `--sheetwrite-input-bg`, `--sheetwrite-input-border`, `--sheetwrite-input-border-strong` | the control size and corner, the surface, the default border, the 3:1 bottom edge |
| `--sheetwrite-checkbox-size`, `--sheetwrite-checkbox-radius` | 16 px (20 on touch), the mark corner |
| `--sheetwrite-menu-row-height` | 28 px (24 compact, the target on touch) |
| `--sheetwrite-menu-radius`, `--sheetwrite-menu-padding` | the overlay corner, 4 px |
| `--sheetwrite-tooltip-bg`, `--sheetwrite-tooltip-fg`, `--sheetwrite-tooltip-radius` | the surface, the text, the overlay corner |
| `--sheetwrite-ribbon-caption-size` | the caption step (11 px at a 13 px body): the ribbon's group names, and the panel's height with them |
| `--sheetwrite-list-radius`, `--sheetwrite-list-row-height`, `--sheetwrite-list-selected-bg` | the frame corner, the row tier (a whole target on a phone), the selection tint: the lists of the panels and dialogs |

```css partial="host-scoped visual override" title="Square, taller buttons only"
.my-app .sheetwrite {
  --sheetwrite-button-radius: 0;
  --sheetwrite-button-height: 36px;
}
```

`@sheetwrite/core/styles/primitives.css` defines the shared controls the built-in widgets use: `.sheetwrite-button`, `.sheetwrite-icon-button`, `.sheetwrite-input`, `.sheetwrite-select`, `.sheetwrite-check`, `.sheetwrite-chip`, `.sheetwrite-menu`, `.sheetwrite-row` and the others listed in that file. Your own controls next to the grid can use the same classes to match it. `.sheetwrite-select` is the button of Sheetwrite's dropdown, holding a `.sheetwrite-label` and a `.sheetwrite-chevron`; its list is a `.sheetwrite-dropdown` menu. The built-in dialogs and panels use no native `<select>`, so the list looks the same in every browser and stays inside the window on a phone.

The tokens use the `lh` and `cap` units and `color-mix()`, which the browsers Sheetwrite supports all have.

## Cell styles

A `Style` has the parts of Excel's Format Cells dialog. All fields are optional.

```ts prelude="theming" partial="shows the fields of the exported type" title="The parts of a style"
const style: Style = {
  numberFormat: { code: "#,##0.00" },
  font: { name: "Calibri", size: 11, color: "#1f3a5f", bold: true },
  fill: { solid: "#eef1f5" },
  borders: { bottom: { style: "thin", color: "#111111" } },
  alignment: { horizontal: "right", vertical: "center", wrapText: true },
  protection: { locked: false },
};
```

`font` and `alignment` are on [Fonts and alignment](/docs/features/formatting/fonts-and-alignment/), and `numberFormat` is on [Number formats](/docs/features/formatting/number-formats/).

Styles are in these places:

| Place | Effect |
| --- | --- |
| `style` on a `set` patch | The whole format of that one cell. `null` leaves it without one. |
| `grid.styleRange(range, style)` | Changes the cells of a range: what `style` leaves out stays as it is. `null` takes their formats away. |
| `Column.cellStyle` | How the cells of the column look that have no format of their own. Its number format is `Column.numberFormat`. |
| `Column.headerStyle` | The style of that column's header cell. |
| `workbook.plainStyle` | How cells look when neither they nor their columns have a format. |

### Which style a cell shows

A cell shows its own style. Without one, it shows that of its column, and without that the workbook's `plainStyle`. The three are never mixed, as in Excel: a cell with the style `{ font: { bold: true } }` has no fill, even in a column with one.

`grid.styleRange` and the `grid.actions` commands start from what each cell shows. Making a cell bold in a column with a fill keeps the fill.

```ts prelude="theming" partial="requires surrounding host state" title="Change one property, or set the whole format"
const total = { sheet: "sheet1", row: 0, col: 0 };
// Turns bold on and keeps everything else that A1 shows.
grid.styleRange({ sheet: "sheet1", start: total, end: total }, { font: { bold: true } });
// A1 is bold and centered on a fill, and nothing else.
grid.applyTransaction({
  patches: [
    {
      op: "set",
      addr: total,
      value: { kind: "literal", value: "Total" },
      style: {
        font: { bold: true },
        alignment: { horizontal: "center" },
        fill: { solid: "#eef1f5" },
      },
    },
  ],
});
```

### The workbook's plain style

Text is at the bottom of its cell, as in Excel. To have it in the middle of every cell without a format, say so once for the workbook:

```ts prelude="theming" partial="requires surrounding host state" title="Text in the middle by default"
const centered: Workbook = {
  ...workbook,
  plainStyle: { alignment: { vertical: "center" } },
};
```

A workbook saved by version 0.8 or earlier opens with this style, so it looks as it did. In a snapshot that you write by hand, set `plainStyle`, to `{}` for Excel's defaults: a snapshot without it counts as an old one.

### Colors

A color is `"#rrggbb"`, or one of these:

| Color | Meaning |
| --- | --- |
| `{ theme: "accent1", tint: 0.4 }` | A color of the workbook's theme, here 40 % lighter. It follows the theme. A negative `tint` makes it darker, down to -1. |
| `{ rgb: "#4472c4", tint: -0.25 }` | A fixed color, made lighter or darker. |
| `{ indexed: 10 }` | A color of Excel's old palette, as older files have it. |
| `{ automatic: true }` | Excel's Automatic. |

Colors have no transparency, as in Excel.

### Fills

| Fill | Effect |
| --- | --- |
| `{ solid: "#eef1f5" }` | One color. |
| `{ pattern: { style: "darkVertical", lineColor: "#4472c4", backgroundColor: "#ffffff" } }` | One of Excel's patterns, by its XLSX name: `darkGray`, `mediumGray`, `lightGray`, `gray125` and `gray0625` (75 % to 6.25 % gray), then `darkHorizontal`, `darkVertical`, `darkDown`, `darkUp`, `darkGrid`, `darkTrellis` and their `light` versions. |
| `{ gradient: { shape: { angle: 90 }, stops: [{ position: 0, color: "#ffffff" }, { position: 1, color: "#4472c4" }] } }` | Excel's Fill Effects: along a line (0 runs left to right, 90 top to bottom), with 1 to 256 stops. `shape: { from: { left, right, top, bottom } }` runs from an inner rectangle out to the cell's edges. Its edges are fractions of the cell from its left and top edge: 0.5 for all four is Excel's From center. |
| `{ none: true }` | No fill. It takes one away. |

The grid draws a pattern as Excel's 8-pixel tile over its background, and a gradient over the whole cell; automatic text takes its contrast from a gradient's first color.

### Borders

Each side has its own line: one of Excel's 13 styles and a color. `diagonal` runs from corner to corner, `up`, `down` or both. `{ style: "none" }` takes a line away.

```ts prelude="theming" partial="requires surrounding host state" title="Thin border with a thicker bottom"
const thin = { style: "thin", color: "#cccccc" } as const;
const boxed: Style = {
  borders: {
    left: thin,
    right: thin,
    top: thin,
    bottom: { style: "medium", color: "#111111" },
  },
};
```

## Edge cases and limits

- On a page that imports `styles.css`, the stylesheet's search and highlight colors win over `DEFAULT_THEME`.
- `headerHeight` and `rowHeaderWidth` have no CSS variable.
- A `set` patch replaces the value and the style. Pass the current value back to change only the style.

## See also

- [Fonts and alignment](/docs/features/formatting/fonts-and-alignment/)
- [Number formats](/docs/features/formatting/number-formats/)
- [Conditional formats](/docs/features/formatting/conditional-formats/)
- [Grid options and presentation](/docs/features/grid/options-and-presentation/) for `theme` and `renderers`, and [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/) for the toolbar color controls.
- [Concepts](/docs/concepts/runtime-ownership/#headers-letters-vs-field-names) for the styled row-0 field-header pattern.
- [`Theme`](/docs/api/core/theme/) and [`Style`](/docs/api/core/style/) API reference.
