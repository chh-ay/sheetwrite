import { type CellScalar, type Grid, type GridOptions, isSheetwriteReady } from "@sheetwrite/core";
import {
  type AdapterGridController,
  type AdapterGridInput,
  assertGridSize,
  createAdapterGridController,
  createSimpleGridInput,
  createSimpleRowBridge,
  extractGridOptions,
  forwardAdapterEvents,
  type GridAdapterEventHandlerName,
  type GridAdapterEventHandlers,
  type GridPublicationAdapter,
  type GridSizeProps,
  gridSizeStyle,
  gridSkeletonStyle,
  type RowBridge,
  type RowBridgeHandler,
  type RowBridgeId,
  type SheetwriteInitializationProps,
  type SimpleColumn,
  withoutAdapterEventHandlers,
} from "@sheetwrite/core/adapter";
import {
  type CSSProperties,
  type ForwardedRef,
  forwardRef,
  type HTMLAttributes,
  type ReactElement,
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

const use_commit_layout_effect = typeof window === "undefined" ? useEffect : useLayoutEffect;

function publish_grid(ref: ForwardedRef<Grid>, grid: Grid | null): void {
  if (typeof ref === "function") ref(grid);
  else if (ref) ref.current = grid;
}

/** Readiness changes only inside the controller, which reports it through its own state. */
function subscribe_to_readiness(): () => void {
  return () => undefined;
}

type SheetwriteGridHostAttributes = Omit<
  HTMLAttributes<HTMLDivElement>,
  GridAdapterEventHandlerName | "children"
>;

/** Props for `SheetwriteGrid`: a workbook or datasource you own, plus grid options and event handlers. */
export interface SheetwriteGridProps<Id extends RowBridgeId = RowBridgeId>
  extends
    GridOptions,
    GridAdapterEventHandlers<Id>,
    SheetwriteInitializationProps,
    SheetwriteGridHostAttributes {
  /** Turns grid edits into changes to the rows in your own store, by row ID. */
  rowBridge?: RowBridge<Id>;
  /** Receives one accepted or reconciled row projection. */
  onRowDelta?: RowBridgeHandler<Id>;
  /** Receives structured issues when a Grid mutation is rejected. */
  onMutationRejected?: GridAdapterEventHandlers["onMutationRejected"];
  /** Fires when worker rendering falls back to the main-thread canvas renderer. */
  onRendererFallback?: GridAdapterEventHandlers["onRendererFallback"];
  /** Receives failed datasource requests and their errors. */
  onDatasourceError?: GridAdapterEventHandlers["onDatasourceError"];
  onDataProblem?: GridAdapterEventHandlers["onDataProblem"];
  /** Fires when the rows the grid shows start or stop waiting on the datasource. */
  onLoadingChange?: GridAdapterEventHandlers["onLoadingChange"];
  /** Receives failures from built-in XLSX export actions. */
  onExportError?: GridAdapterEventHandlers["onExportError"];
  /** Receives the user's key bindings after each change in the Keyboard shortcuts dialog. */
  onKeyBindingsChange?: GridAdapterEventHandlers["onKeyBindingsChange"];
  /** Receives the user's custom lists after each change in the Custom Lists dialog. */
  onCustomListsChange?: GridAdapterEventHandlers["onCustomListsChange"];
  /** Receives the row selection column's checked rows after each change. */
  onRowSelectionChange?: GridAdapterEventHandlers["onRowSelectionChange"];
  /** Fires when the grid is ready, and again each time the component replaces it. */
  onReady?: GridAdapterEventHandlers["onReady"];
  /** Additional class appended to the element's required `sheetwrite` class. */
  className?: string;
  /** Element styles, merged before the component's sizing styles. */
  style?: CSSProperties;
  /**
   * Content that covers the grid while WASM loads and until the grid's first
   * frame is painted, then removed; also shown when initialization fails.
   * Without it the adapter shows the built-in skeleton.
   */
  fallback?: ReactNode;
  /** `false` shows nothing instead of the built-in skeleton while the grid loads. */
  skeleton?: boolean;
  /** The grid's height: CSS pixels for a number, or any CSS length string. */
  height?: number | string;
  /** Fills the parent's available width and height, taking precedence over `height`. */
  fill?: true;
}

const SheetwriteGridComponent = forwardRef<Grid, SheetwriteGridProps>(
  function SheetwriteGrid(props, ref): ReactElement {
    const {
      className: class_name,
      style,
      fallback,
      skeleton,
      wasmSource: wasm_source,
      rowBridge: row_bridge,
      workbook,
      data,
      datasource,
      datasourceStorage: datasource_storage,
      renderer,
      progress,
      workerUrl: worker_url,
      presentation,
      theme,
      readOnly: read_only,
      protectionResolver: protection_resolver,
      mutationPolicy: mutation_policy,
      transactionResourceLimits: transaction_resource_limits,
      hyperlinkActivation: hyperlink_activation,
      addons,
      renderers,
      editors,
      rowSelection: row_selection,
      datePicker: date_picker,
      overscan,
      minColumns: min_columns,
      config,
      height,
      fill,
      ...rest
    } = props;
    const host_attributes = withoutAdapterEventHandlers(rest);

    const host_ref = useRef<HTMLDivElement | null>(null);
    const controller_ref = useRef<AdapterGridController | null>(null);
    const current_grid = useRef<Grid | null>(null);
    const published_ref = useRef<ForwardedRef<Grid> | null>(null);
    const [initialization_state, set_initialization_state] = useState<
      "loading" | "ready" | "error"
    >("loading");
    // On a page whose WASM was already initialized when this grid mounted there
    // is nothing to wait for: the grid paints in the same task, so the cover
    // never shows. The server has no WASM, so hydration starts from the
    // server's cover, and the grid's first frame removes it.
    const is_ready_now = useSyncExternalStore(
      subscribe_to_readiness,
      isSheetwriteReady,
      () => false,
    );
    const [is_ready_at_mount] = useState(isSheetwriteReady);
    const covered = initialization_state !== "ready" && !(is_ready_at_mount && is_ready_now);

    // The committed props hold the committed event handlers.
    const handlers = useRef<GridAdapterEventHandlers | null>(null);
    use_commit_layout_effect(() => {
      handlers.current = props;
      return () => {
        if (handlers.current === props) handlers.current = null;
      };
    });

    use_commit_layout_effect(() => {
      const previous = published_ref.current;
      if (previous && previous !== ref) publish_grid(previous, null);
      published_ref.current = ref;
      publish_grid(ref, current_grid.current);
      return () => {
        if (published_ref.current !== ref) return;
        publish_grid(ref, null);
        published_ref.current = null;
      };
    }, [ref]);

    if (!controller_ref.current) {
      controller_ref.current = createAdapterGridController(
        forwardAdapterEvents(() => handlers.current),
        {
          publish(grid) {
            current_grid.current = grid;
            publish_grid(published_ref.current, grid);
          },
          setInitializationState: set_initialization_state,
          reportConsumerFailure(thrown) {
            reportError(thrown);
          },
        } satisfies GridPublicationAdapter,
      );
    }
    const committed_input = useRef<AdapterGridInput>({
      options: extractGridOptions({ ...props }),
      rowBridge: row_bridge,
      wasmSource: wasm_source,
    });
    use_commit_layout_effect(() => {
      committed_input.current = {
        options: extractGridOptions({ ...props }),
        rowBridge: row_bridge,
        wasmSource: wasm_source,
      };
    });
    useEffect(() => {
      const controller = controller_ref.current;
      const host = host_ref.current;
      if (!controller || !host) return;
      controller.mount(host, committed_input.current);
      return () => controller.unmount();
    }, []);
    useEffect(() => {
      controller_ref.current?.update(committed_input.current);
    });

    const host_class_name = class_name ? `sheetwrite ${class_name}` : "sheetwrite";
    const sizing = gridSizeStyle({ height, fill });
    const host_style = { ...style, ...sizing };
    // The cover is the host's fallback, or the built-in skeleton sized from the
    // grid's options; a failed initialization shows only a host's fallback.
    const cover = !covered
      ? null
      : (fallback ??
        (skeleton === false || initialization_state === "error" ? null : (
          <div
            className="sheetwrite-skeleton"
            aria-hidden="true"
            style={gridSkeletonStyle({ workbook, theme, config, presentation }) as CSSProperties}
          />
        )));
    return (
      <div {...host_attributes} ref={host_ref} className={host_class_name} style={host_style}>
        {cover === null ? null : <div className="sheetwrite-fallback">{cover}</div>}
      </div>
    );
  },
);

/**
 * Renders a workbook or datasource you own; use `Sheetwrite` for plain row objects.
 *
 * @example
 * ```tsx
 * import "@sheetwrite/react/styles.css";
 * import { SheetwriteGrid } from "@sheetwrite/react";
 * import type { Workbook } from "@sheetwrite/core";
 *
 * export function WorkbookView({ workbook }: { workbook: Workbook }) {
 *   return <SheetwriteGrid workbook={workbook} height={400} />;
 * }
 * ```
 * @see Sheetwrite
 * @see /docs/frameworks/react/
 */
export const SheetwriteGrid = SheetwriteGridComponent as <Id extends RowBridgeId = RowBridgeId>(
  props: SheetwriteGridProps<Id> & { ref?: ForwardedRef<Grid> },
) => ReactElement;

/** Simple framework adapter props for columns and default row objects. */
export type SheetwriteProps<
  Row extends Record<string, CellScalar>,
  Id extends RowBridgeId = RowBridgeId,
> = Omit<
  SheetwriteGridProps<Id>,
  "workbook" | "data" | "datasource" | "height" | "fill" | "rowBridge"
> &
  GridSizeProps & {
    /** Ordered schema used to derive the component-owned sheet. */
    columns: readonly SimpleColumn<Row>[];
    /** Rows converted to initial columnar data; missing column keys become `null`. */
    defaultRows: readonly Row[];
    /** Name of the generated sheet; defaults to `Sheet 1`. */
    sheetName?: string;
    /** Opt-in stable ID for each of your rows. */
    getRowId?: (row: Row, index: number) => Id;
    /** Creates stable identities for Grid-inserted rows. */
    createRowId?: Parameters<typeof createSimpleRowBridge<Row, Id>>[0]["createRowId"];
  };

const SheetwriteComponent = forwardRef<
  Grid,
  SheetwriteProps<Record<string, CellScalar>, RowBridgeId>
>(function Sheetwrite(
  {
    columns,
    defaultRows: default_rows,
    sheetName: sheet_name,
    getRowId: get_row_id,
    createRowId: create_row_id,
    ...props
  },
  ref,
): ReactElement {
  assertGridSize({ height: props.height, fill: props.fill });
  const input = useMemo(
    () => createSimpleGridInput({ columns, defaultRows: default_rows, sheetName: sheet_name }),
    [columns, default_rows, sheet_name],
  );
  const row_bridge = useMemo(
    () =>
      createSimpleRowBridge({
        columns,
        defaultRows: default_rows,
        ...(get_row_id === undefined ? {} : { getRowId: get_row_id }),
        ...(create_row_id === undefined ? {} : { createRowId: create_row_id }),
      }),
    [columns, default_rows, get_row_id, create_row_id],
  );
  return <SheetwriteGrid {...props} {...input} rowBridge={row_bridge} ref={ref} />;
});

/**
 * Convenience component for local object rows. It derives a single-sheet workbook from
 * `columns`, `defaultRows`, and `sheetName`, initializes Sheetwrite, and owns the `Grid`
 * through prop-driven resets and unmount cleanup. Pass a `ref` to access the live `Grid`;
 * use `SheetwriteGrid` when your app already owns a workbook or datasource.
 *
 * @example
 * ```tsx
 * import "@sheetwrite/react/styles.css";
 * import { Sheetwrite } from "@sheetwrite/react";
 *
 * export function Sales() {
 *   return <Sheetwrite
 *     columns={[{ key: "amount", title: "Amount", type: "number" }]}
 *     defaultRows={[{ amount: 12 }, { amount: 18 }]}
 *     height={400}
 *   />;
 * }
 * ```
 * @see SheetwriteGrid
 * @see /docs/frameworks/react/
 */
export const Sheetwrite = SheetwriteComponent as <
  Row extends Record<string, CellScalar>,
  Id extends RowBridgeId = RowBridgeId,
>(
  props: SheetwriteProps<Row, Id> & {
    /** Receives the Grid once it is ready, and `null` on reset or unmount. */
    ref?: ForwardedRef<Grid>;
  },
) => ReactElement;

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
