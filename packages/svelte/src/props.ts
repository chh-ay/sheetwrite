import type { CellScalar, Grid, GridOptions } from "@sheetwrite/core";
import type {
  GridAdapterEventHandlers,
  GridSizeProps,
  RowBridge,
  RowBridgeId,
  RowBridgeInsertContext,
  SheetwriteInitializationProps,
  SimpleColumn,
} from "@sheetwrite/core/adapter";
import type { Snippet } from "svelte";
import type { HTMLAttributes } from "svelte/elements";

/** Props of the Svelte `SheetwriteGrid` component; the row ID type is inferred from your rows. */
export interface SheetwriteGridProps<Id extends RowBridgeId = RowBridgeId>
  extends
    Omit<HTMLAttributes<HTMLDivElement>, keyof GridAdapterEventHandlers<Id> | "children">,
    GridAdapterEventHandlers<Id>,
    SheetwriteInitializationProps {
  /** Live workbook schema adopted by the Grid. */
  workbook: GridOptions["workbook"];
  /** Eager values for the active sheet. */
  data?: GridOptions["data"];
  /** Optional bridge that turns grid edits into changes to your rows. */
  rowBridge?: RowBridge<Id>;
  /** Lazy visible-row provider. */
  datasource?: GridOptions["datasource"];
  /** Allocation and cache policy for datasource storage. */
  datasourceStorage?: GridOptions["datasourceStorage"];
  /** Canvas or worker paint backend. */
  renderer?: GridOptions["renderer"];
  /** Where work shows its progress: the shell's status bar or a pill under the headers. */
  progress?: GridOptions["progress"];
  /** Browser-fetchable worker module URL. */
  workerUrl?: GridOptions["workerUrl"];
  /** Positional spreadsheet or semantic data-grid headers. */
  presentation?: GridOptions["presentation"];
  /** Live resolved-theme overrides. */
  theme?: GridOptions["theme"];
  /** Disables mutations, not navigation. */
  readOnly?: GridOptions["readOnly"];
  /** Client protected-range check. */
  protectionResolver?: GridOptions["protectionResolver"];
  /** Atomic or partial denial policy. */
  mutationPolicy?: GridOptions["mutationPolicy"];
  /** Overrides inclusive operation-count and encoded-byte ceilings for every atomic mutation. */
  transactionResourceLimits?: GridOptions["transactionResourceLimits"];
  /** Controls link activation: emit an event, also navigate internally, or disable it. */
  hyperlinkActivation?: GridOptions["hyperlinkActivation"];
  /** Settings for add-ons installed by `initSheetwrite`, keyed by add-on name; applied when the Grid is created. */
  addons?: GridOptions["addons"];
  /** Named custom cell renderers, registered when the Grid is created. */
  renderers?: GridOptions["renderers"];
  /** Named custom cell editors, registered when the Grid is created. */
  editors?: GridOptions["editors"];
  /** A checkbox column in the row header for picking rows; off by default. */
  rowSelection?: GridOptions["rowSelection"];
  /** Date and time cells' picker: on (default), off, or a custom editor in its place. */
  datePicker?: GridOptions["datePicker"];
  /** Extra rows painted around the viewport. */
  overscan?: GridOptions["overscan"];
  /** Minimum column count with padding. */
  minColumns?: GridOptions["minColumns"];
  /** Built-in toolbar, menu, keyboard, find and tab controls. */
  config?: GridOptions["config"];
  /** The grid's height, as pixels or a CSS length. */
  height?: number | string;
  /** Fills the parent's available size. */
  fill?: true;
  /**
   * Content that covers the grid while WASM loads and until the grid's first
   * frame is painted, then fades out; also shown when initialization fails.
   * Without it the adapter shows the built-in skeleton.
   */
  fallback?: Snippet;
  /** `false` shows nothing instead of the built-in skeleton while the grid loads. */
  skeleton?: boolean;
  /** Bindable live Grid, cleared on reset or unmount. */
  grid?: Grid;
}

/** Simple framework adapter props for columns and default row objects. */
export type SheetwriteProps<
  Row extends Record<string, CellScalar>,
  Id extends RowBridgeId = RowBridgeId,
> = Omit<
  SheetwriteGridProps<Id>,
  "workbook" | "data" | "datasource" | "height" | "fill" | "rowBridge"
> &
  GridSizeProps & {
    /** Ordered schema for the owned sheet. */
    columns: readonly SimpleColumn<Row>[];
    /** Initial rows; missing column keys become `null`. */
    defaultRows: readonly Row[];
    /** Sheet name; defaults to `Sheet 1`. */
    sheetName?: string;
    /** Opt-in stable ID for each of your rows. */
    getRowId?: (row: Row, index: number) => Id;
    /** Creates stable identities for Grid-inserted rows. */
    createRowId?: (context: RowBridgeInsertContext) => Id;
  };
