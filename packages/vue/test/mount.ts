import type { Grid } from "@sheetwrite/core";
import { createApp, defineComponent, h, nextTick, ref, shallowRef } from "vue";

import type {
  MountAdapter,
  RenderSimpleAdapter,
} from "../../../test/adapter-lifecycle-contract.js";
import {
  Sheetwrite,
  SheetwriteGrid,
  type SheetwriteGridExpose,
  type SheetwriteProps,
} from "../src/index.js";

// Without a devtools hook, Vue's development build waits 3 s for one to appear in any
// window-like environment but jsdom, and that timer keeps the process alive after the
// last test: the initialization probe's process then takes 3 s to exit, longer under
// load. A hook that drops Vue's devtools events lets the renderer skip the wait.
interface VueDevtoolsHook {
  enabled?: boolean;
  emit(event: string, ...args: unknown[]): void;
}
const devtools_target = globalThis as { __VUE_DEVTOOLS_GLOBAL_HOOK__?: VueDevtoolsHook };
devtools_target.__VUE_DEVTOOLS_GLOBAL_HOOK__ ??= { emit: () => undefined };

async function settle(): Promise<void> {
  await nextTick();
  await nextTick();
}

export const mountVue: MountAdapter = async (props) => {
  const host = document.body.appendChild(document.createElement("div"));
  const component = ref<SheetwriteGridExpose | null>(null);
  const currentProps = shallowRef(props);
  const publishedAtReady: Array<Grid | null | undefined> = [];
  const Parent = defineComponent({
    setup() {
      return () => {
        const { fallbackLabel, ...gridProps } = currentProps.value;
        return h(
          SheetwriteGrid,
          {
            ...gridProps,
            ref: component,
            onReady: (event) => {
              publishedAtReady.push(component.value?.grid);
              gridProps.onReady?.(event);
            },
          },
          fallbackLabel === undefined
            ? {}
            : { fallback: () => h("span", { "data-lifecycle-fallback": "" }, fallbackLabel) },
        );
      };
    },
  });
  const app = createApp(Parent);
  app.mount(host);
  await settle();

  return {
    host,
    publishedAtReady,
    getPublishedGrid: () => component.value?.grid,
    render: async (nextProps) => {
      currentProps.value = nextProps;
      await settle();
    },
    unmount: async () => {
      app.unmount();
      await nextTick();
    },
  };
};

export const renderVueSimple: RenderSimpleAdapter = async (host, props) => {
  const errors: unknown[] = [];
  const app = createApp({ render: () => h(Sheetwrite, props as SheetwriteProps) });
  app.config.errorHandler = (error) => {
    errors.push(error);
  };
  try {
    app.mount(host);
    await settle();
  } catch (error) {
    errors.push(error);
  }
  return {
    error: errors[0],
    unmount: async () => {
      app.unmount();
      await nextTick();
    },
  };
};
