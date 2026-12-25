import type {
  CellRenderer,
  CellScalar,
  ChangeEvent,
  ColumnarData,
  DataSource,
  DataSourceStorageOptions,
  Grid,
  GridEvents,
  GridOptions,
  Selection,
  Theme,
  Workbook,
} from "@sheetwrite/core";
import { isSheetwriteReady } from "@sheetwrite/core";
import {
  type AdapterGridInput,
  assertGridSize,
  createAdapterGridController,
  createSimpleGridInput,
  createSimpleRowBridge,
  extractGridOptions,
  type GridAdapterEventForwarders,
  type GridAdapterEventName,
  type GridControllerHandlers,
  type GridPublicationAdapter,
  type GridReadyEvent,
  type GridSizeProps,
  gridSizeStyle,
  gridSkeletonStyle,
  type RowBridge,
  type RowBridgeHandler,
  type RowBridgeId,
  SheetwriteError,
  type SheetwriteInitializationProps,
  type SimpleColumn,
  type SimpleGridInput,
} from "@sheetwrite/core/adapter";
import {
  type AllowedComponentProps,
  type ComponentPublicInstance,
  defineComponent,
  getCurrentInstance,
  h,
  nextTick,
  onBeforeUnmount,
  onMounted,
  type PropType,
  ref,
  shallowRef,
  type VNodeProps,
  watch,
} from "vue";

/** The Grid that the Vue `SheetwriteGrid` component exposes through its template ref. */
export interface SheetwriteGridExpose {
  /** The Grid once it is ready, or `null` before it starts and while it is torn down. */
  grid: Grid | null;
}

/** Advanced Vue adapter props for workbook data or datasource ownership. */
export interface SheetwriteGridProps<Id extends RowBridgeId = RowBridgeId> {
  /** Live workbook schema adopted by the Grid. */
  workbook: Workbook;
  /** The first values of the active sheet, one list per column. */
  data?: ColumnarData;
  /** Lazy row provider requested for visible windows. */
  datasource?: DataSource;
  /** Allocation and cache policy for datasource storage. */
  datasourceStorage?: DataSourceStorageOptions;
  /** Optional bridge that turns grid edits into changes to your rows, by row ID. */
  rowBridge?: RowBridge<Id>;
  /** Paint backend; defaults to main-thread canvas. */
  renderer?: GridOptions["renderer"];
  /** Where work shows its progress: the shell's status bar or a pill under the headers. */
  progress?: GridOptions["progress"];
  /** Browser-fetchable worker module URL. */
  workerUrl?: GridOptions["workerUrl"];
  /** Positional spreadsheet or semantic data-grid headers. */
  presentation?: GridOptions["presentation"];
  /** Live overrides merged into the resolved Grid theme. */
  theme?: Partial<Theme>;
  /** Disables mutation while preserving navigation and selection. */
  readOnly?: boolean;
  /** Your check for local edits to protected ranges; it runs in the browser only. */
  protectionResolver?: GridOptions["protectionResolver"];
  /** Atomic or partial handling for denied local operations. */
  mutationPolicy?: GridOptions["mutationPolicy"];
  /** Overrides inclusive operation-count and encoded-byte ceilings for every atomic mutation. */
  transactionResourceLimits?: GridOptions["transactionResourceLimits"];
  /** Controls link activation: emit an event, also navigate internally, or disable it. */
  hyperlinkActivation?: GridOptions["hyperlinkActivation"];
  /** Settings for add-ons installed by `initSheetwrite`, keyed by add-on name; applied when the Grid is created. */
  addons?: GridOptions["addons"];
  /** Named custom renderers registered when the Grid is created. */
  renderers?: Record<string, CellRenderer>;
  /** Named custom editors registered when the Grid is created. */
  editors?: GridOptions["editors"];
  /** A checkbox column in the row header for picking rows; off by default. */
  rowSelection?: GridOptions["rowSelection"];
  /** Date and time cells' picker: on (default), off, or a custom editor in its place. */
  datePicker?: GridOptions["datePicker"];
  /** Extra rows painted above and below the viewport. */
  overscan?: number;
  /** Minimum rendered column count, including empty padding columns. */
  minColumns?: number;
  /** Built-in toolbar, menu, keyboard, find, and tab controls. */
  config?: GridOptions["config"];
  /** Explicit source passed to process-wide WASM initialization. */
  wasmSource?: SheetwriteInitializationProps["wasmSource"];
  /** The grid's height: CSS pixels for a number, or any CSS length string. */
  height?: number | string;
  /** Fills the parent's available width and height. */
  fill?: true;
  /**
   * `false` shows nothing instead of the built-in skeleton while the grid
   * loads. A `#fallback` slot replaces the skeleton; either covers the grid
   * until the grid's first frame is painted, then removed.
   */
  skeleton?: boolean;
}

/** Simple Vue adapter props for columns and default row objects. */
export type SheetwriteProps<
  Row extends Record<string, CellScalar> = Record<string, CellScalar>,
  Id extends RowBridgeId = RowBridgeId,
> = Omit<
  SheetwriteGridProps<Id>,
  "workbook" | "data" | "datasource" | "height" | "fill" | "rowBridge"
> &
  GridSizeProps & {
    /** Ordered schema used to derive the component-owned sheet. */
    columns: readonly SimpleColumn<Row>[];
    /** Rows converted to initial columnar data; missing keys become `null`. */
    defaultRows: readonly Row[];
    /** Generated sheet name; defaults to `Sheet 1`. */
    sheetName?: string;
    /** Opt-in stable ID for each of your rows. */
    getRowId?: (row: Row, index: number) => Id;
    /** Creates stable identities for Grid-inserted rows. */
    createRowId?: Parameters<typeof createSimpleRowBridge<Row, Id>>[0]["createRowId"];
  };

/** Event payloads emitted by the Vue components, keyed by template event name. */
export interface SheetwriteGridEmits<Id extends RowBridgeId = RowBridgeId> {
  /** Changes to your rows, by row ID. */
  "row-delta": Parameters<RowBridgeHandler<Id>>[0];
  /** Committed Grid change, including its applied transaction. */
  "grid-change": ChangeEvent;
  /** Current selection, or `null` after it is cleared. */
  "selection-change": Selection | null;
  /** Visible row bounds and vertical scroll offset after scrolling. */
  "viewport-change": GridEvents["scroll"];
  /** Cell editing began. */
  "edit-begin": GridEvents["edit-begin"];
  /** An edit committed its parsed cell value. */
  "edit-commit": GridEvents["edit-commit"];
  /** Refreshed search matches and active-match index. */
  search: GridEvents["search"];
  /** Command availability or formatting activity changed. */
  "command-state-change": GridEvents["command-state-change"];
  /** The visible sheet changed. */
  "active-sheet-change": GridEvents["active-sheet"];
  /** A Grid mutation was rejected. */
  "mutation-rejected": GridEvents["mutation-rejected"];
  /** Worker rendering fell back to the main-thread canvas renderer. */
  "renderer-fallback": GridEvents["renderer-fallback"];
  /** A datasource request failed. */
  "datasource-error": GridEvents["datasource-error"];
  "data-problem": GridEvents["data-problem"];
  /** The rows the grid shows started or stopped waiting on the datasource. */
  "loading-change": GridEvents["loading-change"];
  /** A built-in XLSX export action failed. */
  "export-error": GridEvents["export-error"];
  /** The user changed keys in the Keyboard shortcuts dialog. */
  "key-bindings-change": GridEvents["key-bindings-change"];
  /** The user changed a list in the Custom Lists dialog. */
  "custom-lists-change": GridEvents["custom-lists-change"];
  /** The rows checked in the row selection column changed. */
  "row-selection-change": GridEvents["row-selection-change"];
  /** The grid is ready, for the first time or after the component replaced it. */
  ready: GridReadyEvent;
  /** WASM initialization failed while the component stayed mounted. */
  "initialization-error": SheetwriteError;
}

/**
 * The Vue constructor type of a Sheetwrite component. It covers the
 * Sheetwrite-owned props, emitted events exposed as `on*` listener props, and
 * the exposed instance surface reachable through a template ref.
 */
export type SheetwriteComponentConstructor<Props, Emits, Expose = object> = new () => Expose &
  ComponentPublicInstance & {
    $props: AllowedComponentProps &
      Props &
      VNodeProps & {
        [EventName in keyof Emits & string as `on${Capitalize<EventName>}`]?: (
          payload: Emits[EventName],
        ) => void;
      };
  };

const grid_props = {
  workbook: { type: Object as PropType<Workbook>, required: true as const },
  data: { type: Object as PropType<ColumnarData>, default: undefined },
  datasource: { type: Object as PropType<DataSource>, default: undefined },
  datasourceStorage: {
    type: Object as PropType<DataSourceStorageOptions>,
    default: undefined,
  },
  rowBridge: { type: Object as PropType<RowBridge>, default: undefined },
  renderer: { type: String as PropType<GridOptions["renderer"]>, default: undefined },
  progress: { type: String as PropType<GridOptions["progress"]>, default: undefined },
  workerUrl: {
    type: [String, URL] as unknown as PropType<GridOptions["workerUrl"]>,
    default: undefined,
  },
  presentation: { type: String as PropType<GridOptions["presentation"]>, default: undefined },
  theme: { type: Object as PropType<Partial<Theme>>, default: undefined },
  readOnly: { type: Boolean, default: undefined },
  protectionResolver: {
    type: Function as PropType<GridOptions["protectionResolver"]>,
    default: undefined,
  },
  mutationPolicy: {
    type: String as PropType<GridOptions["mutationPolicy"]>,
    default: undefined,
  },
  transactionResourceLimits: {
    type: Object as PropType<GridOptions["transactionResourceLimits"]>,
    default: undefined,
  },
  hyperlinkActivation: {
    type: String as PropType<GridOptions["hyperlinkActivation"]>,
    default: undefined,
  },
  addons: { type: Object as PropType<GridOptions["addons"]>, default: undefined },
  renderers: { type: Object as PropType<Record<string, CellRenderer>>, default: undefined },
  editors: { type: Object as PropType<GridOptions["editors"]>, default: undefined },
  rowSelection: {
    type: [Boolean, Object] as PropType<GridOptions["rowSelection"]>,
    default: undefined,
  },
  datePicker: {
    type: [Boolean, Object] as PropType<GridOptions["datePicker"]>,
    default: undefined,
  },
  overscan: { type: Number, default: undefined },
  minColumns: { type: Number, default: undefined },
  config: { type: Object as PropType<GridOptions["config"]>, default: undefined },
  wasmSource: {
    type: [Object, String] as PropType<SheetwriteInitializationProps["wasmSource"]>,
    default: undefined,
  },
  height: { type: [Number, String], default: undefined },
  fill: { type: Boolean, default: undefined },
  skeleton: { type: Boolean, default: true },
};

const grid_emits = {
  "grid-change": (_event: ChangeEvent) => true,
  "row-delta": (_projection: Parameters<RowBridgeHandler>[0]) => true,
  "selection-change": (_selection: Selection | null) => true,
  "viewport-change": (_event: GridEvents["scroll"]) => true,
  "edit-begin": (_event: GridEvents["edit-begin"]) => true,
  "edit-commit": (_event: GridEvents["edit-commit"]) => true,
  search: (_result: GridEvents["search"]) => true,
  "command-state-change": (_event: GridEvents["command-state-change"]) => true,
  "active-sheet-change": (_event: GridEvents["active-sheet"]) => true,
  "mutation-rejected": (_event: GridEvents["mutation-rejected"]) => true,
  "renderer-fallback": (_event: GridEvents["renderer-fallback"]) => true,
  "datasource-error": (_event: GridEvents["datasource-error"]) => true,
  "data-problem": (_problem: GridEvents["data-problem"]) => true,
  "loading-change": (_event: GridEvents["loading-change"]) => true,
  "export-error": (_event: GridEvents["export-error"]) => true,
  "key-bindings-change": (_event: GridEvents["key-bindings-change"]) => true,
  "custom-lists-change": (_event: GridEvents["custom-lists-change"]) => true,
  "row-selection-change": (_event: GridEvents["row-selection-change"]) => true,
  ready: (_event: GridReadyEvent) => true,
  "initialization-error": (_error: SheetwriteError) => true,
} satisfies Record<GridAdapterEventName, (payload: never) => boolean>;

const SheetwriteGridComponent = defineComponent({
  name: "SheetwriteGrid",
  inheritAttrs: false,
  props: grid_props,
  emits: grid_emits,
  setup(props, { attrs, emit, expose, slots }) {
    const host = ref<HTMLDivElement | null>(null);
    const exposed_grid = shallowRef<Grid | null>(null);
    const initialization_state = ref<"loading" | "ready" | "error">("loading");
    // On a page whose WASM is already initialized there is nothing to wait for:
    // the grid paints in the same task, so the cover never shows.
    const is_ready_at_setup = isSheetwriteReady();

    const instance = getCurrentInstance();
    let ready_once_delivered = false;
    const forward_command_state_change: NonNullable<
      GridControllerHandlers["onCommandStateChange"]
    > = (event) => {
      emit("command-state-change", event);
    };
    const handlers: GridAdapterEventForwarders = {
      onGridChange: (event) => emit("grid-change", event),
      onRowDelta: (projection) => emit("row-delta", projection),
      onSelectionChange: (selection) => emit("selection-change", selection),
      onViewportChange: (event) => emit("viewport-change", event),
      onEditBegin: (event) => emit("edit-begin", event),
      onEditCommit: (event) => emit("edit-commit", event),
      onSearch: (result) => emit("search", result),
      // The controller only subscribes to command state while this is defined.
      // Vue removes declared emit listeners from `attrs`, so presence is read
      // from the vnode props under the same keys `emit` itself looks up. An
      // unreadable listener table keeps the subscription instead of risking a
      // dropped event.
      get onCommandStateChange() {
        const listener_props = instance?.vnode.props;
        if (!listener_props) return forward_command_state_change;
        return listener_props.onCommandStateChange === undefined &&
          listener_props["onCommand-state-change"] === undefined
          ? undefined
          : forward_command_state_change;
      },
      onActiveSheetChange: (event) => emit("active-sheet-change", event),
      onMutationRejected: (event) => emit("mutation-rejected", event),
      onRendererFallback: (event) => emit("renderer-fallback", event),
      onDatasourceError: (event) => emit("datasource-error", event),
      onDataProblem: (problem) => emit("data-problem", problem),
      onLoadingChange: (event) => emit("loading-change", event),
      onExportError: (event) => emit("export-error", event),
      onKeyBindingsChange: (event) => emit("key-bindings-change", event),
      onCustomListsChange: (event) => emit("custom-lists-change", event),
      onRowSelectionChange: (event) => emit("row-selection-change", event),
      onReady(event) {
        // A ready listener that throws must reach the controller, which then
        // retires the Grid. Vue's `emit` catches listener errors, so this calls
        // the `onReady` and `onReadyOnce` listeners from the vnode props itself.
        const listeners = instance?.vnode.props;
        const ready_listeners: unknown = listeners?.onReady;

        for (const listener of Array.isArray(ready_listeners)
          ? ready_listeners
          : [ready_listeners]) {
          if (typeof listener === "function") listener(event);
        }

        if (!ready_once_delivered) {
          ready_once_delivered = true;
          const once_listeners: unknown = listeners?.onReadyOnce;

          for (const listener of Array.isArray(once_listeners)
            ? once_listeners
            : [once_listeners]) {
            if (typeof listener === "function") listener(event);
          }
        }
      },
      onInitializationError: (error) => emit("initialization-error", error),
    };

    const lifetime = createAdapterGridController(handlers, {
      publish(grid) {
        exposed_grid.value = grid;
        if (grid) return nextTick();
      },
      setInitializationState(state) {
        initialization_state.value = state;
      },
      reportConsumerFailure(thrown) {
        reportError(thrown);
      },
    } satisfies GridPublicationAdapter);
    onMounted(() => {
      if (host.value) {
        lifetime.mount(host.value, {
          options: extractGridOptions({ ...props }),
          rowBridge: props.rowBridge,
          wasmSource: props.wasmSource,
        });
      }
    });
    onBeforeUnmount(() => lifetime.unmount());
    watch(
      (): AdapterGridInput => ({
        options: extractGridOptions({ ...props }),
        rowBridge: props.rowBridge,
        wasmSource: props.wasmSource,
      }),
      (input) => lifetime.update(input),
    );

    expose({ grid: exposed_grid });

    /**
     * The `#fallback` slot, or the built-in skeleton sized from the grid's
     * options; a failed initialization shows only the slot.
     */
    function render_cover() {
      const cover =
        slots.fallback?.() ??
        (!props.skeleton || initialization_state.value === "error"
          ? undefined
          : h("div", {
              class: "sheetwrite-skeleton",
              "aria-hidden": "true",
              style: gridSkeletonStyle(props),
            }));
      return cover === undefined ? undefined : h("div", { class: "sheetwrite-fallback" }, cover);
    }

    return () => {
      const style = [
        attrs.style,
        gridSizeStyle({ height: props.height, fill: props.fill || undefined }),
      ];
      return h(
        "div",
        { ...attrs, ref: host, class: ["sheetwrite", attrs.class], style },
        initialization_state.value === "ready" || is_ready_at_setup ? undefined : render_cover(),
      );
    };
  },
});

/**
 * Advanced framework component for workbook data or datasource input.
 *
 * @example
 * ```ts
 * import { createApp, h } from "vue";
 * import { SheetwriteGrid } from "@sheetwrite/vue";
 * import type { Workbook } from "@sheetwrite/core";
 *
 * function mountWorkbook(host: HTMLElement, workbook: Workbook) {
 *   const app = createApp({ render: () => h(SheetwriteGrid, { workbook, height: 400 }) });
 *   app.mount(host);
 *   return () => app.unmount();
 * }
 * ```
 * @see Sheetwrite
 * @see /docs/frameworks/vue/
 */
export const SheetwriteGrid = SheetwriteGridComponent as unknown as SheetwriteComponentConstructor<
  SheetwriteGridProps,
  SheetwriteGridEmits,
  SheetwriteGridExpose
>;

const SheetwriteSimpleComponent = defineComponent({
  name: "SheetwriteComponent",
  inheritAttrs: false,
  props: {
    columns: { type: Array as PropType<readonly { key: string; title: string }[]>, required: true },
    defaultRows: { type: Array as PropType<readonly Record<string, CellScalar>[]>, required: true },
    sheetName: { type: String, default: undefined },
    getRowId: {
      type: Function as PropType<(row: Record<string, CellScalar>, index: number) => RowBridgeId>,
      default: undefined,
    },
    createRowId: {
      type: Function as PropType<
        NonNullable<
          Parameters<
            typeof createSimpleRowBridge<Record<string, CellScalar>, RowBridgeId>
          >[0]["createRowId"]
        >
      >,
      default: undefined,
    },
    height: { type: [Number, String], default: undefined },
    fill: { type: Boolean, default: undefined },
  },
  setup(props, { attrs, slots }) {
    let input: SimpleGridInput | null = null;
    let input_columns: typeof props.columns | null = null;
    let input_rows: typeof props.defaultRows | null = null;
    let input_sheet_name: string | undefined;
    let row_bridge: RowBridge | undefined;
    let input_get_row_id: typeof props.getRowId;
    let input_create_row_id: typeof props.createRowId;

    return () => {
      assertGridSize({ height: props.height, fill: props.fill || undefined });
      if (
        input === null ||
        input_columns !== props.columns ||
        input_rows !== props.defaultRows ||
        input_sheet_name !== props.sheetName ||
        input_get_row_id !== props.getRowId ||
        input_create_row_id !== props.createRowId
      ) {
        input = createSimpleGridInput({
          columns: props.columns,
          defaultRows: props.defaultRows,
          sheetName: props.sheetName,
        });
        row_bridge = createSimpleRowBridge({
          columns: props.columns,
          defaultRows: props.defaultRows,
          ...(props.getRowId === undefined ? {} : { getRowId: props.getRowId }),
          ...(props.createRowId === undefined ? {} : { createRowId: props.createRowId }),
        });
        input_columns = props.columns;
        input_rows = props.defaultRows;
        input_sheet_name = props.sheetName;
        input_get_row_id = props.getRowId;
        input_create_row_id = props.createRowId;
      }
      return h(
        SheetwriteGrid,
        {
          ...attrs,
          height: props.height,
          fill: props.fill || undefined,
          ...input,
          rowBridge: row_bridge,
        },
        slots,
      );
    };
  },
});

/**
 * Convenience component for local object rows with live option updates.
 *
 * @example
 * ```ts
 * import { createApp, h } from "vue";
 * import { Sheetwrite } from "@sheetwrite/vue";
 *
 * const app = createApp({ render: () => h(Sheetwrite, {
 *   columns: [{ key: "amount", title: "Amount", type: "number" }],
 *   defaultRows: [{ amount: 12 }, { amount: 18 }],
 *   height: 400,
 * }) });
 * app.mount(document.body);
 * // Call app.unmount() before removing the host view.
 * ```
 * @see SheetwriteGrid
 * @see /docs/frameworks/vue/
 */
export const Sheetwrite = SheetwriteSimpleComponent as unknown as SheetwriteComponentConstructor<
  SheetwriteProps,
  SheetwriteGridEmits
>;

export type {
  CellEditor,
  CellEditorContext,
  CellEditorInstance,
  CellEditorNavigation,
  CellScalar,
  Grid,
  GridCommandName,
  GridCommandState,
} from "@sheetwrite/core";
export type {
  GridReadyEvent,
  RowBridge,
  RowBridgeDelta,
  RowBridgeHandler,
  RowBridgeId,
  RowBridgeProjection,
  SimpleColumn,
} from "@sheetwrite/core/adapter";
