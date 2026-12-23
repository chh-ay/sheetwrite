// The shape of the command model: one registry of commands, grouped into
// tabs, that the full ribbon, the compact ribbon and the toolbar all render.
// The registry itself is in ribbon-model.ts; the DOM is in ribbon-controls.ts.

import type { IconName } from "../icons/icon-names.js";
import type { PivotDestination } from "../panels/panel-controller.js";
import type { PivotSourceChoice } from "../panels/pivot-source.js";
import type { CellAddress } from "../types/coordinates.js";
import type { CommandFlags, Grid, GridCommandName } from "../types/grid.js";
import type { PaintedStyle } from "../types/painted-style.js";

/**
 * Where a control's disabled state comes from. `edit` borrows the state of a
 * selection-scoped edit command, which is disabled exactly when the grid is
 * read-only or nothing is selected; `view` controls never disable.
 */
export type RibbonAvailability = GridCommandName | "edit" | "view";

/** The command whose state stands in for every selection-scoped edit. */
export const EDIT_STATE_COMMAND: GridCommandName = "clearFormat";

interface RibbonMenuEntry {
  readonly label: string;
  readonly icon?: IconName;
  /**
   * A picture shown in place of the icon, such as a Data Bars or Color
   * Scales preset, as Excel's galleries show them.
   */
  readonly thumbnail?: () => HTMLElement;
  /** Tooltip with more than the label says, such as a function's description. */
  readonly description?: string;
  /** Excel's KeyTip for the item while its menu is open (key-tips.ts). */
  readonly keyTip?: string;
}

/** A menu row that runs a command and closes the menu. */
export interface RibbonCommandItem extends RibbonMenuEntry {
  readonly run: (grid: Grid) => unknown;
  readonly items?: never;
}

/**
 * A menu row that opens a submenu, as Excel's Conditional Formatting ›
 * Highlight Cells Rules does: beside the row on a desktop, in the menu's
 * place with Back on a phone or touch screen.
 */
export interface RibbonSubmenuItem extends RibbonMenuEntry {
  readonly items: readonly RibbonMenuItem[];
  readonly run?: never;
}

export type RibbonMenuItem = RibbonCommandItem | RibbonSubmenuItem;

/**
 * What every command in the registry has, whatever renders it. `id` is stable
 * across the full ribbon, the compact ribbon and the toolbar; it is also the
 * `data-command` hook and the `ToolbarItem.action` a custom toolbar names.
 */
interface CommandIdentity {
  readonly id: string;
  /** `GridConfig` switches that show the command; any one enabled shows it. */
  readonly flags?: readonly (keyof CommandFlags)[];
  /**
   * Whether the grid has what the command needs (for example host functions).
   * Renderers leave the command out while this is false, and read it again on
   * every command state change, because the answer can change at run time.
   */
  readonly available?: (grid: Grid) => boolean;
  /**
   * Excel's KeyTip: the letters that run the command, or open its menu,
   * after its tab's KeyTip (key-tips.ts). Commands Excel has no KeyTip for
   * have none.
   */
  readonly keyTip?: string;
}

/** A command button; `toggle` buttons reflect their command's activity. */
export interface RibbonButtonSpec extends CommandIdentity {
  readonly kind: "button";
  readonly label: string;
  readonly icon: IconName;
  /** Tooltip text when it says more than the label, such as Excel's longer command name. */
  readonly description?: string;
  readonly run: (grid: Grid) => unknown;
  readonly availability: RibbonAvailability;
  readonly toggle?: boolean;
  /**
   * Whether a toggle that no grid command backs is on, as Analyze › Field
   * List; read on every command state change.
   */
  readonly pressed?: (grid: Grid) => boolean;
  readonly large?: boolean;
}

/**
 * A dropdown. With `run`, it is a split button: the face runs the default
 * command and the arrow opens the menu, as Excel's Paste and Borders do.
 */
export interface RibbonMenuSpec extends CommandIdentity {
  readonly kind: "menu";
  readonly label: string;
  readonly icon: IconName;
  readonly availability: RibbonAvailability;
  /** Read each time the menu opens, for lists that change at run time. */
  readonly items: readonly RibbonMenuItem[] | ((grid: Grid) => readonly RibbonMenuItem[]);
  readonly run?: (grid: Grid) => unknown;
  readonly large?: boolean;
}

/**
 * What the value boxes show, read once per refresh instead of once per box:
 * the focus cell's effective style and the font unstyled cells use: the
 * workbook default font, else the theme font.
 */
export interface RibbonFocus {
  readonly style: PaintedStyle;
  readonly defaultFontFamily: string | undefined;
  readonly defaultFontPx: number | undefined;
}

/** An editable dropdown (font, size, number format). */
export interface RibbonComboSpec extends CommandIdentity {
  readonly kind: "combo";
  readonly label: string;
  /** Width of the text in characters; Excel sizes each box to its longest common value. */
  readonly chars: number;
  readonly availability: RibbonAvailability;
  readonly options: readonly string[];
  /** Render each option in its own typeface, as Excel's font list does. */
  readonly previewFont?: boolean;
  readonly read: (focus: RibbonFocus) => string;
  /** Apply typed or picked text; returns false when the text is not valid. */
  readonly apply: (grid: Grid, value: string) => boolean;
}

/** Excel's font-color and fill-color split buttons with a palette menu. */
export interface RibbonColorSpec extends CommandIdentity {
  readonly kind: "color";
  readonly label: string;
  readonly icon: IconName;
  /** Palette entry that removes the color ("Automatic" / "No Fill"). */
  readonly clearLabel: string;
  /** Color the face applies before the user picks one, as in Excel. */
  readonly initial: string;
  readonly apply: (grid: Grid, color: string | null) => void;
}

/** A button that opens a one-field form at the focus cell (link, note). */
export interface RibbonFormSpec extends CommandIdentity {
  readonly kind: "form";
  readonly label: string;
  readonly icon: IconName;
  readonly field: string;
  readonly multiline: boolean;
  readonly read: (grid: Grid, cell: CellAddress) => string;
  /** Save the value; returns an error message to show, or null on success. */
  readonly submit: (grid: Grid, cell: CellAddress, value: string) => string | null;
}

/**
 * A button that opens Excel's Create PivotTable dialog: the data to analyze,
 * then where to place it, a new sheet or a cell typed as A1 (Insert › Pivot table).
 */
export interface RibbonPlacementSpec extends CommandIdentity {
  readonly kind: "placement";
  readonly label: string;
  readonly icon: IconName;
  /** Why the command cannot run at all here, shown as the tooltip; null when it can. */
  readonly unavailable: (grid: Grid) => string | null;
  /**
   * Run the command on the data `source` names, by default the selection's;
   * returns an error message to show, or null on success.
   */
  readonly submit: (
    grid: Grid,
    destination: PivotDestination,
    source?: PivotSourceChoice,
  ) => Promise<string | null>;
}

/** Zoom out / current percent / zoom in, as in Excel's View > Zoom group. */
interface RibbonZoomSpec extends CommandIdentity {
  readonly kind: "zoom";
}

/**
 * A gallery of styles under a large button (Format as Table): headed
 * sections of thumbnails, the selected one marked. A pick runs `apply`.
 */
export interface RibbonGallerySpec extends CommandIdentity {
  readonly kind: "gallery";
  readonly label: string;
  readonly icon: IconName;
  readonly availability: RibbonAvailability;
  readonly sections: readonly {
    readonly label: string;
    readonly items: readonly { readonly value: string; readonly label: string }[];
  }[];
  /** A picture of `value` in the grid's theme. */
  readonly thumbnail: (grid: Grid, value: string) => HTMLElement;
  /** The value to mark as chosen now, if any. */
  readonly selected?: (grid: Grid) => string | null;
  readonly apply: (grid: Grid, value: string) => unknown;
}

/** A checkbox with its label, as Excel's Table Style Options. */
export interface RibbonCheckSpec extends CommandIdentity {
  readonly kind: "check";
  readonly label: string;
  readonly availability: RibbonAvailability;
  readonly read: (grid: Grid) => boolean;
  readonly apply: (grid: Grid, checked: boolean) => unknown;
}

/** A labelled text box that applies on Enter or when it loses focus, as Excel's Table Name. */
export interface RibbonFieldSpec extends CommandIdentity {
  readonly kind: "field";
  readonly label: string;
  /** Width of the box in characters. */
  readonly chars: number;
  readonly availability: RibbonAvailability;
  /** The box's text; a number field's, without its unit. */
  readonly read: (grid: Grid) => string;
  /** Apply `value`; returns Excel's message when it refuses it, or null. */
  readonly apply: (grid: Grid, value: string) => string | null;
  /**
   * A number field: Excel's spin buttons, which Up and Down also press, move
   * the value by `step`, and `unit` (inches' `"`) shows after the box.
   */
  readonly spin?: { readonly step: number; readonly unit?: string };
}

export type RibbonControlSpec =
  | RibbonButtonSpec
  | RibbonMenuSpec
  | RibbonComboSpec
  | RibbonColorSpec
  | RibbonFormSpec
  | RibbonPlacementSpec
  | RibbonGallerySpec
  | RibbonCheckSpec
  | RibbonFieldSpec
  | RibbonZoomSpec;

/**
 * One ribbon group. `flow` groups hold buttons that can shrink from large to
 * small before collapsing. `rows` groups are Excel's dense Font, Alignment and
 * Number layouts: their rows only ever collapse whole.
 */
export type RibbonGroupSpec =
  | {
      readonly id: string;
      readonly label: string;
      readonly icon: IconName;
      readonly layout: "flow";
      readonly controls: readonly RibbonControlSpec[];
    }
  | {
      readonly id: string;
      readonly label: string;
      readonly icon: IconName;
      readonly layout: "rows";
      readonly rows: readonly (readonly RibbonControlSpec[])[];
    };

export interface RibbonTabSpec {
  readonly label: string;
  /** Excel's KeyTip for the tab, such as H for Home (key-tips.ts). */
  readonly keyTip: string;
  /**
   * The name a tab row too narrow for `label` shows while the tab is
   * selected, as Excel's phone apps name Table Design "Table".
   */
  readonly shortLabel?: string;
  /**
   * Makes the tab one of Excel's contextual tabs (`contextual-tabs.ts`): it
   * shows only while this holds, such as while the active cell is in a table.
   */
  readonly contextual?: (grid: Grid) => boolean;
  /** The tab the ribbon opens on while it shows, as Excel opens on Home; else the first tab shown. */
  readonly opensFirst?: true;
  readonly groups: readonly RibbonGroupSpec[];
  /**
   * Group ids in the order they give up space as the ribbon narrows. Excel
   * shrinks the right-hand, less-used groups first.
   */
  readonly reduceOrder: readonly string[];
}

/**
 * Commands an add-on adds to the registry (command-sets.ts): each group goes
 * into the built-in tab named `tab`, right after the group `after`.
 */
export interface CommandSet {
  readonly groups: readonly {
    readonly tab: string;
    readonly after: string;
    readonly group: RibbonGroupSpec;
  }[];
}

/**
 * `tabs` with the groups of `sets` in place. An added group gives up space
 * just before the group it follows, as Excel shrinks right-hand groups first.
 */
export function withCommandSets(
  tabs: readonly RibbonTabSpec[],
  sets: readonly CommandSet[],
): readonly RibbonTabSpec[] {
  if (sets.length === 0) return tabs;

  return tabs.map((tab) => {
    let { groups, reduceOrder: reduce_order } = tab;
    for (const set of sets) {
      for (const { tab: label, after, group } of set.groups) {
        if (label !== tab.label) continue;
        const at = groups.findIndex((candidate) => candidate.id === after);
        const reduce_at = reduce_order.indexOf(after);
        if (at < 0 || reduce_at < 0)
          throw new Error(`Sheetwrite: the ${label} tab has no group "${after}" for "${group.id}"`);
        groups = [...groups.slice(0, at + 1), group, ...groups.slice(at + 1)];
        reduce_order = [
          ...reduce_order.slice(0, reduce_at),
          group.id,
          ...reduce_order.slice(reduce_at),
        ];
      }
    }
    return groups === tab.groups ? tab : { ...tab, groups, reduceOrder: reduce_order };
  });
}

/** Whether `flags` show a command. `export` and `keyboardSettings` are opt-in; every other switch is opt-out. */
function command_shown(spec: RibbonControlSpec, flags: CommandFlags): boolean {
  if (spec.flags === undefined) return true;

  return spec.flags.some((flag) =>
    flag === "export" || flag === "keyboardSettings"
      ? flags[flag] !== undefined && flags[flag] !== false
      : flags[flag] !== false,
  );
}

function shown_group(group: RibbonGroupSpec, flags: CommandFlags): RibbonGroupSpec[] {
  if (group.layout === "flow") {
    const controls = group.controls.filter((control) => command_shown(control, flags));
    return controls.length === 0 ? [] : [{ ...group, controls }];
  }

  const rows = group.rows
    .map((row) => row.filter((control) => command_shown(control, flags)))
    .filter((row) => row.length > 0);
  return rows.length === 0 ? [] : [{ ...group, rows }];
}

/** The tabs without the commands `flags` hide; a group left empty is dropped. */
export function shownTabs(tabs: readonly RibbonTabSpec[], flags: CommandFlags): RibbonTabSpec[] {
  return tabs.map((tab) => ({
    ...tab,
    groups: tab.groups.flatMap((group) => shown_group(group, flags)),
  }));
}

/** Whether the grid can show `spec` now; see `available`. */
export function commandAvailable(spec: RibbonControlSpec, grid: Grid): boolean {
  return spec.available?.(grid) ?? true;
}

/** Whether `tab` shows now: a contextual tab while it applies, and while any of its commands can show. */
export function tabAvailable(tab: RibbonTabSpec, grid: Grid): boolean {
  if (tab.contextual !== undefined && !tab.contextual(grid)) return false;
  return tab.groups.some((group) =>
    (group.layout === "flow" ? group.controls : group.rows.flat()).some((control) =>
      commandAvailable(control, grid),
    ),
  );
}

/**
 * Every command once, in tab and group order, grouped as the toolbar shows
 * them. A command that two tabs share (Insert, Delete) keeps its first place.
 * Contextual tabs stay out: their commands act on the object they belong to.
 */
export function commandGroups(tabs: readonly RibbonTabSpec[]): RibbonControlSpec[][] {
  const seen = new Set<string>();
  const groups: RibbonControlSpec[][] = [];
  for (const tab of tabs) {
    if (tab.contextual !== undefined) continue;
    for (const group of tab.groups) {
      const controls = (group.layout === "flow" ? group.controls : group.rows.flat()).filter(
        (control) => !seen.has(control.id),
      );
      for (const control of controls) seen.add(control.id);
      if (controls.length > 0) groups.push(controls);
    }
  }

  return groups;
}
