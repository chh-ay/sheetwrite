<script lang="ts">
import { type GridOptions, isSheetwriteReady } from "@sheetwrite/core";
import {
  type AdapterGridInput,
  createAdapterGridController,
  forwardAdapterEvents,
  type GridPublicationAdapter,
  gridSizeStyle,
  gridSkeletonStyle,
  withoutAdapterEventHandlers,
} from "@sheetwrite/core/adapter";
import { untrack } from "svelte";
import type { SheetwriteGridProps as Props } from "./props.js";

let {
  workbook,
  data,
  datasource,
  datasourceStorage: datasource_storage,
  renderer = "canvas",
  progress,
  workerUrl: worker_url,
  theme,
  presentation,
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
  wasmSource: wasm_source,
  height,
  fill,
  rowBridge: row_bridge,
  fallback,
  skeleton = true,
  grid = $bindable(),
  ...rest
}: Props = $props();
// The event handlers stay in `rest`, which Svelte keeps current, so the
// controller reads each handler when its event fires.
const host_attributes = $derived(withoutAdapterEventHandlers(rest));

let host: HTMLDivElement;
// On a page whose WASM is already initialized there is nothing to wait for:
// the grid paints in the same task, so the cover never shows.
let initialization_state = $state<"loading" | "ready" | "error">(
  isSheetwriteReady() ? "ready" : "loading",
);

const lifetime = createAdapterGridController(forwardAdapterEvents(() => rest), {
  publish(next_grid) {
    grid = next_grid ?? undefined;
  },
  setInitializationState(state) {
    initialization_state = state;
  },
  reportConsumerFailure(thrown) {
    reportError(thrown);
  },
} satisfies GridPublicationAdapter);
let attached = false;
$effect(() => {
  // The props are destructured (with `renderer`'s default) for Svelte's reactivity,
  // so the options are listed here rather than read by `extractGridOptions`;
  // `satisfies` fails the typecheck when a GridOptions key is missing.
  const input: AdapterGridInput = {
    options: {
      workbook, data, datasource, datasourceStorage: datasource_storage, renderer, progress,
      workerUrl: worker_url, presentation, protectionResolver: protection_resolver,
      mutationPolicy: mutation_policy, transactionResourceLimits: transaction_resource_limits,
      hyperlinkActivation: hyperlink_activation, addons, renderers, editors,
      rowSelection: row_selection, datePicker: date_picker, theme,
      readOnly: read_only, overscan, minColumns: min_columns, config,
    } satisfies Record<keyof GridOptions, unknown>,
    rowBridge: row_bridge,
    wasmSource: wasm_source,
  };
  untrack(() => {
    if (attached) lifetime.update(input);
    else {
      attached = true;
      lifetime.mount(host, input);
    }
  });
});
$effect(() => () => untrack(() => lifetime.unmount()));

let sizing = $derived(gridSizeStyle({ height, fill }));
// The built-in skeleton, sized from the grid's options, when no fallback replaces it.
let skeleton_style = $derived(
  fallback || !skeleton || initialization_state === "error"
    ? null
    : Object.entries(gridSkeletonStyle({ workbook, theme, config, presentation }))
        .map(([name, value]) => `${name}:${value}`)
        .join(";"),
);
</script>

<div
  {...host_attributes}
  bind:this={host}
  class={["sheetwrite", host_attributes.class]}
  style:width={sizing.width}
  style:height={sizing.height}
  style:min-height={sizing.minHeight}
>
  {#if initialization_state !== "ready" && (fallback || skeleton_style !== null)}
    <div class="sheetwrite-fallback">
      {#if fallback}{@render fallback()}{:else}<div
          class="sheetwrite-skeleton"
          aria-hidden="true"
          style={skeleton_style}
        ></div>{/if}
    </div>
  {/if}
</div>
